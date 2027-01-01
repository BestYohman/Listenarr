//! Books that are looked up before all others, and releases whose files were not found.

use std::{path::PathBuf, sync::Mutex, time::Duration};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    config::write_whole,
    dates::Moment,
    secrets::{Purpose, Secrets},
};

/// A book from the list of failed ones, with the release that is asked for again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct First {
    pub audiobook_id: i64,
    pub title: String,
}

/// What was searched for. The words and the password are secrets, so the file is encrypted.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotFound {
    pub id: i64,
    pub title: String,
    pub at: Moment,
    pub search_string: String,
    pub searched_for: String,
    pub password: Option<String>,
    pub report: String,
}

pub struct List<T> {
    file: PathBuf,
    secrets: Option<Secrets>,
    items: Mutex<Option<Vec<T>>>,
}

impl<T: Clone + Serialize + DeserializeOwned> List<T> {
    pub fn new(file: PathBuf, secrets: Option<Secrets>) -> Self {
        Self {
            file,
            secrets,
            items: Mutex::default(),
        }
    }

    fn load(&self) -> Vec<T> {
        let Ok(text) = std::fs::read_to_string(&self.file) else {
            return Vec::new();
        };
        let text = match &self.secrets {
            Some(secrets) => secrets.show(text.trim(), Purpose::Kept),
            None => Ok(text),
        };
        text.and_then(|text| Ok(serde_json::from_str(&text)?))
            .unwrap_or_else(|error| {
                tracing::error!("{} could not be read: {error}", self.file.display());
                Vec::new()
            })
    }

    pub fn items(&self) -> Vec<T> {
        self.items
            .lock()
            .unwrap()
            .get_or_insert_with(|| self.load())
            .clone()
    }

    pub fn change(&self, work: impl FnOnce(&mut Vec<T>)) {
        let mut known = self.items.lock().unwrap();
        let items = known.get_or_insert_with(|| self.load());
        work(items);
        let text = serde_json::to_string(items).map_err(anyhow::Error::from);
        let text = match &self.secrets {
            Some(secrets) => text.and_then(|text| secrets.hide(&text, Purpose::Kept)),
            None => text,
        };
        if let Err(error) = text.and_then(|text| write_whole(&self.file, &text)) {
            tracing::error!("{} could not be saved: {error}", self.file.display());
        }
    }
}

impl List<First> {
    pub fn replace(&self, new: Vec<First>) {
        self.change(|items| {
            items.clear();
            for item in new {
                if item.audiobook_id > 0 && !item.title.is_empty() && !items.contains(&item) {
                    items.push(item);
                }
            }
        });
    }

    pub fn remove(&self, item: &First) {
        self.change(|items| items.retain(|other| other != item));
    }

    pub fn move_to_end(&self, item: &First) {
        self.change(|items| {
            if let Some(place) = items.iter().position(|other| other == item) {
                let item = items.remove(place);
                items.push(item);
            }
        });
    }
}

impl List<NotFound> {
    const MOST: usize = 200;
    const KEPT: Duration = Duration::from_secs(60 * 24 * 3600);

    pub fn current(&self) -> Vec<NotFound> {
        let now = Moment::now();
        self.items()
            .into_iter()
            .filter(|item| item.at.is_within(Self::KEPT, now))
            .collect()
    }

    pub fn add(&self, item: NotFound) {
        let now = Moment::now();
        self.change(|items| {
            items.retain(|other| other.id != item.id && other.at.is_within(Self::KEPT, now));
            items.insert(0, item);
            items.truncate(Self::MOST);
        });
    }

    /// All of them without a number.
    pub fn forget(&self, id: Option<i64>) {
        if self
            .items()
            .iter()
            .any(|item| id.is_none_or(|id| item.id == id))
        {
            self.change(|items| items.retain(|item| id.is_some_and(|id| item.id != id)));
        }
    }
}
