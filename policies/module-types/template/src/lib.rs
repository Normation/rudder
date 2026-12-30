// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2021 Normation SAS

mod cli;
mod engine;
use crate::cli::Cli;
pub use engine::render_sandboxed_minijinja;
use engine::{Engine, Mode};
use rudder_module_type::ProtocolResult;
use rudder_module_type::diff::diff;

use anyhow::{Context, Result, anyhow, bail};
use rudder_module_type::cfengine::called_from_agent;
use rudder_module_type::encoding::unicode_file_to_string;
use rudder_module_type::{
    CheckApplyResult, ModuleType0, ModuleTypeMetadata, Outcome, PolicyMode, ValidateResult,
    atomic_file_write::atomic_write, backup::Backup, parameters::Parameters, rudder_debug,
    run_module,
};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::fmt::Display;
use std::{
    fs,
    fs::read_to_string,
    path::{Path, PathBuf},
};

pub const MODULE_NAME: &str = env!("CARGO_PKG_NAME");
pub const MODULE_FEATURES: [&str; 1] = ["sandboxing"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct TemplateParameters {
    /// Output file path
    path: PathBuf,
    /// Source template path
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_option_pathbuf"
    )]
    template_path: Option<PathBuf>,
    /// Inlined source template
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_option_string"
    )]
    template_string: Option<String>,
    /// Templating engine
    #[serde(default)]
    engine: Engine,
    /// Data to use for templating
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_data",
        default
    )]
    data: Option<Value>,
    /// Datastate file path
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_option_pathbuf"
    )]
    datastate_path: Option<PathBuf>,
    /// Controls output of diffs in the report
    #[serde(default = "default_as_true")]
    show_content: bool,
    /// Trust level for the template content.
    #[serde(default)]
    mode: Mode,
    #[serde(default)]
    report_file: Option<PathBuf>,
}

fn default_as_true() -> bool {
    true
}

fn deserialize_data<'de, D>(deserializer: D) -> Result<Option<Value>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Value::deserialize(deserializer)?;
    match value {
        Value::Null => Ok(None),
        Value::String(s) if s.is_empty() => Ok(None),
        Value::String(s) => serde_json::from_str(&s).map_err(serde::de::Error::custom),
        _ => Ok(Some(value)),
    }
}

fn deserialize_option_string<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let value: Option<String> = Option::deserialize(deserializer)?;
    Ok(value.filter(|s| !s.is_empty()))
}

fn deserialize_option_pathbuf<'de, D>(deserializer: D) -> Result<Option<PathBuf>, D::Error>
where
    D: Deserializer<'de>,
{
    let value: Option<PathBuf> = Option::deserialize(deserializer)?;
    Ok(value.filter(|p| !p.as_path().to_str().is_none_or(|s| s.is_empty())))
}

/// Success cases for reporting
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum TemplateOutcome {
    Success,
    Repaired,
    NonCompliant,
}

/// For now, until we have structured reporting.
struct TemplateReport {
    outcome: TemplateOutcome,
    message: String,
    diff: Option<String>,
}

impl TemplateReport {
    fn new(outcome: TemplateOutcome, message: String, diff: Option<String>) -> Self {
        TemplateReport {
            outcome,
            message,
            diff,
        }
    }
}

impl Display for TemplateReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)?;
        if let Some(diff) = &self.diff {
            write!(f, "\nFile diff:\n{}", diff)?;
        }
        Ok(())
    }
}

impl From<TemplateReport> for CheckApplyResult {
    fn from(t: TemplateReport) -> Self {
        match t.outcome {
            TemplateOutcome::Success => Ok(Outcome::success()),
            TemplateOutcome::Repaired => Ok(Outcome::repaired(t.to_string())),
            TemplateOutcome::NonCompliant => Err(anyhow!(t.to_string())),
        }
    }
}

// Module

struct Template {}

impl Template {
    fn new() -> Self {
        Template {}
    }

    fn check_apply_inner(
        policy_mode: PolicyMode,
        p: &TemplateParameters,
        backup_dir: &Path,
    ) -> Result<TemplateReport> {
        let output_file = &p.path;
        let output_file_d = output_file.display();

        let template_data = if let Some(ref v) = p.data {
            v
        } else if let Some(ref datastate_path) = p.datastate_path {
            let data = read_to_string(datastate_path).with_context(|| {
                format!(
                    "Failed to read datastate file: '{}'",
                    datastate_path.to_string_lossy()
                )
            })?;
            &serde_json::from_str(&data)?
        } else {
            bail!("Could not get datastate file")
        };

        let renderer = p.engine.renderer(None)?;
        let output = renderer.render(
            p.template_path.as_deref(),
            p.template_string.as_deref(),
            template_data,
            p.mode,
        )?;

        let already_present = output_file.exists();

        // Check if already correct
        let mut content = String::new();
        let already_correct = if already_present {
            // The managed file is user-facing: accept a BOM or UTF-16LE so we can
            // still compare (and repair) files not written by us.
            content = unicode_file_to_string(output_file)
                .with_context(|| format!("Failed to read file {output_file_d}"))?;
            if content == output {
                true
            } else {
                rudder_debug!(
                    "Output file {} exists but has outdated content",
                    output_file_d
                );
                false
            }
        } else {
            rudder_debug!("Output file {output_file_d} does not exist");
            false
        };

        let reported_diff = compute_diff_or_warning(
            &content,
            &output,
            &output_file_d.to_string(),
            p.show_content,
        );

        let outcome = match (already_correct, policy_mode) {
            (true, _) => {
                let report = format!("File '{output_file_d}' was already correct");
                TemplateReport::new(TemplateOutcome::Success, report, None)
            }
            (false, PolicyMode::Audit) => {
                let report = if already_present {
                    format!("File '{output_file_d}' is present but content is not up to date.")
                } else {
                    format!("Output file {output_file_d} does not exist")
                };
                TemplateReport::new(TemplateOutcome::NonCompliant, report, Some(reported_diff))
            }
            (false, PolicyMode::Enforce) => {
                // Backup current file
                if already_present {
                    backup_file(output_file, backup_dir)?;
                }

                // Write the file
                // Only the outer message is reported, and the cause does not contain any content
                atomic_write(output_file, output.as_bytes())
                    .map_err(|e| anyhow!("Failed to write file {output_file_d}: {e:#}"))?;

                let source_desc = if let Some(p) = &p.template_path {
                    &format!("template '{}'", p.display())
                } else {
                    "inline template"
                };

                let report = if already_present {
                    format!("Replaced '{output_file_d}' content from {source_desc}")
                } else {
                    format!("Written new '{output_file_d}' from {source_desc}")
                };
                TemplateReport::new(TemplateOutcome::Repaired, report, Some(reported_diff))
            }
        };
        Ok(outcome)
    }
}

impl ModuleType0 for Template {
    fn metadata(&self) -> ModuleTypeMetadata {
        ModuleTypeMetadata::new(MODULE_NAME, Vec::from(MODULE_FEATURES))
    }

    fn init(&mut self) -> rudder_module_type::ProtocolResult {
        ProtocolResult::Success
    }

    fn validate(&self, parameters: &Parameters) -> ValidateResult {
        // Parse as parameters type
        let parameters: TemplateParameters =
            serde_json::from_value(Value::Object(parameters.data.clone()))?;

        match (
            parameters.template_path.is_some(),
            parameters.template_string.is_some(),
        ) {
            (true, true) => bail!(
                "Only one of 'template_path' and 'template_string' can be provided, but both were given",
            ),
            (false, false) => {
                bail!("Need one of 'template_path' and 'template_string'")
            }
            _ => (),
        }

        Ok(())
    }

    fn check_apply(
        &mut self,
        policy_mode: PolicyMode,
        parameters: &Parameters,
    ) -> CheckApplyResult {
        self.validate(parameters)?;
        let p: TemplateParameters = serde_json::from_value(Value::Object(parameters.data.clone()))
            .context("Could not deserialize the module parameters")?;

        let res = Self::check_apply_inner(policy_mode, &p, &parameters.backup_dir);
        if let Some(r) = p.report_file {
            fs::write(
                &r,
                match &res {
                    Ok(report) => report.to_string(),
                    // Not the causes, as they can contain parts of the template
                    Err(e) => e.to_string(),
                },
            )
            .context(format!(
                "Could not write the module report file to '{}'",
                r.display()
            ))?;
        }
        res.and_then(|r| r.into())
    }
}
fn compute_diff_or_warning(
    content: &str,
    output: &str,
    output_file_d: &str,
    show_content: bool,
) -> String {
    if show_content {
        let reported_diff = diff(content, output);
        let max_reported_diff = 10_000;

        if reported_diff.len() > max_reported_diff {
            format!(
                "Changes to {output_file_d} could not be reported. The diff output exceeds the maximum size limit."
            )
        } else {
            reported_diff
        }
    } else {
        format!("The diff output is disabled. Changes to {output_file_d} are not being reported.")
    }
}

fn backup_file(output_file: &Path, backup_dir: &Path) -> Result<(), anyhow::Error> {
    let backup_file = backup_dir.join(Backup::BeforeEdit.backup_file(output_file));
    fs::copy(output_file, &backup_file)
        .with_context(|| format!("Failed to write file {}", backup_file.display()))?;

    Ok(())
}

pub fn entry() -> Result<(), anyhow::Error> {
    let promise_type = Template::new();

    if called_from_agent() {
        run_module(promise_type)
    } else {
        Cli::run()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Run the module, and give the content of its report file.
    fn report(path: &Path, template: &str, show_content: bool) -> String {
        let dir = tempfile::tempdir().unwrap();
        let report_file = dir.path().join("report.log");
        let data = serde_json::json!({
            "path": path,
            "engine": "mustache",
            "template_path": "",
            "template_string": template,
            "datastate_path": "",
            "data": {},
            "show_content": show_content,
            "report_file": report_file,
        });
        let Value::Object(data) = data else {
            unreachable!()
        };
        let parameters = Parameters::new("root".to_string(), data, dir.path().to_path_buf());
        Template::new()
            .check_apply(PolicyMode::Enforce, &parameters)
            .unwrap_err();
        std::fs::read_to_string(report_file).unwrap()
    }

    #[test]
    fn it_does_not_report_parts_of_the_template() {
        let dir = tempfile::tempdir().unwrap();
        let report = report(&dir.path().join("out"), "{{#secret_name}}", false);
        assert!(!report.contains("secret_name"), "{report}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn it_reports_why_a_file_was_not_written() {
        let report = report(Path::new("/proc/self/cwd/out"), "content", false);
        assert!(report.contains("symbolic link in procfs"), "{report}");
    }

    #[test]
    fn test_deserialize_data_from_json() {
        #[derive(Deserialize)]
        struct DataTest {
            #[serde(deserialize_with = "deserialize_data", default)]
            data: Option<Value>,
        }

        // Using raw data
        let json = r#"
{
    "data": {
        "name": "Bob",
        "age": 30
    }
}
"#;
        let r: DataTest = serde_json::from_str(json).unwrap();
        let data = r.data.unwrap();
        assert_eq!(data["name"], "Bob");
        assert_eq!(data["age"], 30);

        // Using inline JSON
        let json2 = r#"
{
    "data": "{\"name\": \"Bob\", \"age\": 30}"
}
"#;
        let r2: DataTest = serde_json::from_str(json2).unwrap();
        let data2 = r2.data.unwrap();
        assert_eq!(data2["name"], "Bob");
        assert_eq!(data2["age"], 30);

        // With empty data
        let json3 = r#"
{
    "data": ""
}
"#;
        let r3: DataTest = serde_json::from_str(json3).unwrap();
        assert_eq!(r3.data, None);
    }
}
