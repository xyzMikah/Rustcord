//! The subset of `discord-packaging.json` Rustcord needs.

use std::path::Path;

use serde::Deserialize;

use crate::error::{Error, Result};

fn default_runtime() -> String {
    "Discord.exe".to_owned()
}

#[derive(Debug, Clone, Deserialize)]
pub struct Packaging {
    #[serde(default)]
    pub channel: Option<String>,
    #[serde(default = "default_runtime")]
    pub runtime_executable: String,
    #[serde(default)]
    pub platform: Option<String>,
}

impl Packaging {
    pub fn read(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).map_err(|source| Error::Io {
            path: path.to_owned(),
            source,
        })?;
        serde_json::from_str(&text).map_err(|source| Error::Json {
            path: path.to_owned(),
            source,
        })
    }
}
