// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

use rmcp::{handler::server::wrapper::Parameters, schemars, tool, tool_router};
use rudder_module_template::render_sandboxed_minijinja;
use serde::Deserialize;
use serde_json::{Map, Value};

use super::{Rudder, tool_error};

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct RenderTemplate {
    /// Inline MiniJinja template source
    template: String,
    /// Template variables as a JSON object, none by default
    #[serde(default)]
    data: Map<String, Value>,
}

#[tool_router(router = render_template_router, vis = "pub(super)")]
impl Rudder {
    #[tool(
        description = "Preview an inline MiniJinja template with the Rudder template module's filters and whitespace settings. Returns the rendered text or a template error. Variables come from the optional `data` JSON object. Rendered in the module's sandboxed mode for untrusted templates: no filesystem access, so `include`, `import`, `extends` and `lookup` are unavailable.",
        annotations(read_only_hint = true)
    )]
    async fn render_template(
        &self,
        Parameters(RenderTemplate { template, data }): Parameters<RenderTemplate>,
    ) -> Result<String, String> {
        let span = tracing::Span::current();
        tokio::task::spawn_blocking(move || {
            span.in_scope(|| render_sandboxed_minijinja(&template, &Value::Object(data)))
        })
        .await
        .map_err(|e| format!("rendering was aborted: {e}"))?
        .map_err(tool_error)
    }
}
