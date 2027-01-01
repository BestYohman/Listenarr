//! The settings file `config/config.json` of the C# version.

use std::{
    net::{IpAddr, Ipv4Addr},
    path::{Path, PathBuf},
    sync::{PoisonError, RwLock},
};

use anyhow::{Context, bail};
use serde_json::{Map, Value, json};

/// What stands in for a secret in every answer. Sent back, it means "as it was".
pub const HIDDEN: &str = "REDACTED";

/// The current version has this port too, so the two can never work at the same time.
const PORT: u16 = 4545;
/// For looking at the library next to the current version.
const LOOK_PORT: u16 = 4546;

#[derive(Debug)]
pub struct Options {
    /// The folder that holds `config`.
    pub root: PathBuf,
    pub port: u16,
    /// Show everything and change nothing, next to a version that does the work.
    pub look: bool,
    /// Start with an empty library.
    pub new: bool,
}

impl Options {
    pub fn from_args(mut args: impl Iterator<Item = String>) -> anyhow::Result<Self> {
        let mut root = std::env::var_os("LISTENARR_CONTENT_ROOT").map(PathBuf::from);
        let mut port = None;
        let mut look = false;
        let mut new = false;
        while let Some(argument) = args.next() {
            let mut value = || {
                args.next()
                    .with_context(|| format!("{argument} needs a value"))
            };
            match argument.as_str() {
                "--data" => root = Some(value()?.into()),
                "--port" => port = Some(value()?.parse().context("--port needs a number")?),
                "--look" => look = true,
                "--new" => new = true,
                _ => bail!(
                    "Unknown option {argument}. Use --data <folder>, --port <number>, --look and --new."
                ),
            }
        }
        let root = match root {
            Some(root) => root,
            None => std::env::current_exe()?
                .parent()
                .context("The program has no folder")?
                .to_path_buf(),
        };
        let port = port.unwrap_or(if look { LOOK_PORT } else { PORT });
        Ok(Self {
            root,
            port,
            look,
            new,
        })
    }
}

#[derive(Debug)]
pub struct Config {
    root: PathBuf,
    /// As it is in the file, so that nothing of it is lost when it is written again.
    file: RwLock<Map<String, Value>>,
}

fn place<'a>(file: &'a Map<String, Value>, name: &str) -> Option<(&'a String, &'a Value)> {
    file.iter()
        .find(|(known, _)| known.eq_ignore_ascii_case(name))
}

/// A word that is not understood must not open the app up, so only the known ones mean no.
fn is_yes(value: Option<&Value>) -> bool {
    match value {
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

pub fn new_key() -> String {
    use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};
    STANDARD_NO_PAD.encode(rand::random::<[u8; 32]>())
}

impl Config {
    pub fn load(options: &Options) -> anyhow::Result<Self> {
        let path = options.root.join("config").join("config.json");
        let config = Self {
            root: options.root.clone(),
            file: RwLock::default(),
        };
        let read = |path: &Path| -> anyhow::Result<Map<String, Value>> {
            let text = std::fs::read_to_string(path)?;
            serde_json::from_str(text.trim_start_matches('\u{feff}'))
                .with_context(|| format!("{} could not be read", path.display()))
        };
        if !path.exists() {
            bail!(
                "There are no Listenarr settings at {}. Say where they are with --data <folder>, or start with a new library with --new.",
                path.display()
            );
        }
        let file = match read(&path) {
            Ok(file) => file,
            Err(error) => {
                // A broken file must not open the app up to the network.
                tracing::error!("{error:#}. The copy next to it is used.");
                let mut file = read(&path.with_extension("json.bak")).unwrap_or_else(|_| {
                    json!({ "AuthenticationRequired": "true" })
                        .as_object()
                        .cloned()
                        .unwrap_or_default()
                });
                file.insert("AllowNetworkAccessWithoutLogin".to_owned(), false.into());
                file
            }
        };
        *config.write() = file;
        if !options.look && config.api_key().is_none() {
            config.change(&json!({ "ApiKey": new_key() }))?;
        }
        Ok(config)
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, Map<String, Value>> {
        self.file.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self) -> std::sync::RwLockWriteGuard<'_, Map<String, Value>> {
        self.file.write().unwrap_or_else(PoisonError::into_inner)
    }

    fn word(&self, name: &str) -> Option<String> {
        let file = self.read();
        let word = place(&file, name)?.1.as_str()?.trim();
        (!word.is_empty()).then(|| word.to_owned())
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// A file or folder in `config`.
    pub fn in_config(&self, name: &str) -> PathBuf {
        self.root.join("config").join(name)
    }

    pub fn database(&self) -> PathBuf {
        std::env::var_os("LISTENARR_SQLITE_PATH").map_or_else(
            || self.in_config("database").join("listenarr.db"),
            PathBuf::from,
        )
    }

    pub fn api_key(&self) -> Option<String> {
        self.word("ApiKey")
    }

    pub fn api_version(&self) -> String {
        self.word("ApiVersion").unwrap_or_else(|| "1".to_owned())
    }

    pub fn requires_sign_in(&self) -> bool {
        is_yes(place(&self.read(), "AuthenticationRequired").map(|(_, value)| value))
    }

    pub fn is_open_to_network(&self) -> bool {
        place(&self.read(), "AllowNetworkAccessWithoutLogin")
            .is_none_or(|(_, value)| value != &Value::Bool(false))
    }

    /// Without a sign-in, other devices only get in when the settings say so.
    pub fn listen_on(&self) -> IpAddr {
        if !self.requires_sign_in() && !self.is_open_to_network() {
            Ipv4Addr::LOCALHOST.into()
        } else {
            Ipv4Addr::UNSPECIFIED.into()
        }
    }

    /// Everything for the API, without the secrets.
    pub fn answer(&self) -> Value {
        let mut answer = Map::new();
        for (name, value) in &*self.read() {
            let is_secret =
                name.eq_ignore_ascii_case("ApiKey") || name.eq_ignore_ascii_case("SslCertPassword");
            let value = match value {
                Value::Null => continue,
                Value::String(word) if is_secret && !word.trim().is_empty() => HIDDEN.into(),
                value => crate::json::camel_case(value.clone()),
            };
            // The one name that the C# version writes as it is in the file.
            let name = if name.eq_ignore_ascii_case("AuthenticationRequired") {
                "AuthenticationRequired".to_owned()
            } else {
                crate::json::camel(name)
            };
            answer.insert(name, value);
        }
        Value::Object(answer)
    }

    /// Changes only what is named, and keeps the rest.
    pub fn change(&self, changes: &Value) -> anyhow::Result<()> {
        let changes = changes
            .as_object()
            .context("The settings must be an object")?;
        let mut file = self.read().clone();
        for (name, value) in changes {
            if value.as_str() == Some(HIDDEN) {
                continue;
            }
            let name = place(&file, name).map_or_else(|| name.clone(), |(known, _)| known.clone());
            match (file.get_mut(&name), value) {
                (Some(Value::Object(known)), Value::Object(new)) => {
                    for (name, value) in new {
                        let name = place(known, name)
                            .map_or_else(|| name.clone(), |(known, _)| known.clone());
                        known.insert(name, value.clone());
                    }
                }
                _ => {
                    file.insert(name, value.clone());
                }
            }
        }
        let path = self.in_config("config.json");
        let text = serde_json::to_string_pretty(&file)?;
        write_whole(&path, &text)?;
        // To fall back on when the file is ever broken.
        std::fs::write(path.with_extension("json.bak"), &text)?;
        *self.write() = file;
        Ok(())
    }

    pub fn change_api_key(&self) -> anyhow::Result<String> {
        let key = new_key();
        self.change(&json!({ "ApiKey": key }))?;
        Ok(key)
    }

    #[cfg(test)]
    pub fn for_test(root: PathBuf, file: Value) -> Self {
        let Value::Object(file) = file else {
            panic!("The settings are an object")
        };
        Self {
            root,
            file: RwLock::new(file),
        }
    }
}

/// Writes a file so that a power cut leaves the old one or the new one, never half of it.
pub fn write_whole(path: &Path, text: &str) -> anyhow::Result<()> {
    use std::io::Write;
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut name = path.as_os_str().to_owned();
    name.push(".new");
    let temporary = PathBuf::from(name);
    let mut file = std::fs::File::create(&temporary)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&temporary, path)
        .with_context(|| format!("{} could not be written", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_words_mean_no() {
        for (value, expected) in [
            (json!("false"), false),
            (json!("Disabled"), false),
            (json!(null), false),
            (json!(true), true),
            (json!("yes please"), true),
        ] {
            assert_eq!(is_yes(Some(&value)), expected, "{value}");
        }
    }

    #[test]
    fn changes_only_what_is_named() {
        let root =
            std::env::temp_dir().join(format!("listenarr-config-{:x}", rand::random::<u64>()));
        let config = Config::for_test(
            root.clone(),
            json!({ "ApiKey": "secret", "Port": 5000, "Ffmpeg": { "Provider": "gyan", "Arch": null }, "New": [1] }),
        );
        config
            .change(&json!({ "apiKey": HIDDEN, "port": 4545, "ffmpeg": { "arch": "x64" } }))
            .unwrap();
        let saved: Value = serde_json::from_str(
            &std::fs::read_to_string(root.join("config/config.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            saved,
            json!({ "ApiKey": "secret", "Port": 4545, "Ffmpeg": { "Provider": "gyan", "Arch": "x64" }, "New": [1] })
        );
        assert_eq!(config.answer()["apiKey"], HIDDEN);
        assert_eq!(config.answer()["ffmpeg"]["arch"], "x64");
        std::fs::remove_dir_all(root).unwrap();
    }
}
