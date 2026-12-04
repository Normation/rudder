// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2025 Normation SAS
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fmt::Display;
use std::fs;
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Debug)]
pub enum DisableAgent {
    Disabled(Option<DateTime<Utc>>),
    Enabled,
}

impl Display for DisableAgent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DisableAgent::Disabled(d) => {
                if let Some(d) = d {
                    write!(f, "disabled since {}", d.to_rfc3339())
                } else {
                    write!(f, "disabled")
                }
            }
            DisableAgent::Enabled => write!(f, "enabled"),
        }
    }
}
impl DisableAgent {
    pub fn load_from_file(path: &PathBuf) -> DisableAgent {
        if !path.exists() {
            return DisableAgent::Enabled;
        }
        let modified = fs::metadata(path)
            .ok()
            .and_then(|m| m.modified().ok())
            .map(DateTime::<Utc>::from);
        DisableAgent::Disabled(modified)
    }

    pub fn save_to_file(&self, path: &PathBuf) -> Result<(), anyhow::Error> {
        match self {
            DisableAgent::Disabled(_) => {
                fs::File::create(path)?;
            }
            DisableAgent::Enabled => {
                fs::remove_file(path)?;
            }
        }
        Ok(())
    }
}
