//! The settings file `config/config.json` of the C# version.

use std::{
    net::{IpAddr, Ipv4Addr},
    path::{Path, PathBuf},
};

use anyhow::{Context, bail};
use serde::Deserialize;
use serde_json::Value;

/// The current version uses 4545, so both can run side by side.
const DEFAULT_PORT: u16 = 4546;

#[derive(Debug)]
pub struct Options {
    /// The folder that holds `config`.
    pub root: PathBuf,
    pub port: u16,
}

impl Options {
    pub fn from_args(mut args: impl Iterator<Item = String>) -> anyhow::Result<Self> {
        let mut root = std::env::var_os("LISTENARR_CONTENT_ROOT").map(PathBuf::from);
        let mut port = DEFAULT_PORT;
        while let Some(argument) = args.next() {
            let value = args
                .next()
                .with_context(|| format!("{argument} needs a value"));
            match argument.as_str() {
                "--data" => root = Some(value?.into()),
                "--port" => port = value?.parse().context("--port needs a number")?,
                _ => bail!("Unknown option {argument}. Use --data <folder> and --port <number>."),
            }
        }
        let root = match root {
            Some(root) => root,
            None => std::env::current_exe()?
                .parent()
                .context("The program has no folder")?
                .to_path_buf(),
        };
        Ok(Self { root, port })
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct File {
    api_key: Option<String>,
    authentication_required: Option<Value>,
    allow_network_access_without_login: Option<bool>,
    api_version: Option<String>,
}

#[derive(Debug)]
pub struct Config {
    root: PathBuf,
    file: File,
}

impl Config {
    pub fn load(options: &Options) -> anyhow::Result<Self> {
        let path = options.root.join("config").join("config.json");
        let text = std::fs::read_to_string(&path).with_context(|| {
            format!(
                "There are no Listenarr settings at {}. Say where they are with --data <folder>.",
                path.display()
            )
        })?;
        let file = serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .with_context(|| format!("{} could not be read", path.display()))?;
        Ok(Self {
            root: options.root.clone(),
            file,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn database(&self) -> PathBuf {
        std::env::var_os("LISTENARR_SQLITE_PATH").map_or_else(
            || {
                self.root
                    .join("config")
                    .join("database")
                    .join("listenarr.db")
            },
            PathBuf::from,
        )
    }

    pub fn api_key(&self) -> Option<&str> {
        self.file
            .api_key
            .as_deref()
            .filter(|key| !key.trim().is_empty())
    }

    pub fn api_version(&self) -> &str {
        self.file.api_version.as_deref().unwrap_or("1")
    }

    /// A word that is not understood must not open the app up, so only the known ones mean no.
    pub fn requires_sign_in(&self) -> bool {
        match &self.file.authentication_required {
            None | Some(Value::Null) => false,
            Some(Value::Bool(required)) => *required,
            Some(Value::Number(number)) => number.as_i64().is_some_and(|number| number != 0),
            Some(Value::String(word)) => !matches!(
                word.trim().to_ascii_lowercase().as_str(),
                "" | "disabled" | "disable" | "false" | "no" | "none" | "off" | "0"
            ),
            Some(_) => true,
        }
    }

    /// Without a sign-in, other devices only get in when the settings say so.
    pub fn listen_on(&self) -> IpAddr {
        if !self.requires_sign_in() && self.file.allow_network_access_without_login == Some(false) {
            Ipv4Addr::LOCALHOST.into()
        } else {
            Ipv4Addr::UNSPECIFIED.into()
        }
    }

    #[cfg(test)]
    pub fn for_test(root: PathBuf, file: Value) -> Self {
        Self {
            root,
            file: serde_json::from_value(file).unwrap(),
        }
    }
}
