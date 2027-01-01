//! The log: on the screen, in a file for each day, and the last lines in memory for the page.

use std::{
    collections::VecDeque,
    fmt::Write as _,
    fs::File,
    io::Write as _,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
};

use axum::{
    Json,
    extract::{Query, State},
    http::header,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tracing::{
    Event, Level, Subscriber,
    field::{Field, Visit},
};
use tracing_subscriber::{Layer, layer::Context};

use crate::{
    Shared, dates,
    error::{Error, Result},
    http::hide_keys,
};

const MOST_LINES: usize = 2000;
const DAYS: u64 = 14;
const START: &str = "listenarr-rust-";

#[derive(Clone, Debug, Serialize)]
pub struct Line {
    #[serde(rename = "timestamp")]
    pub at: String,
    pub level: &'static str,
    pub source: String,
    pub message: String,
}

#[derive(Default)]
struct Log {
    lines: VecDeque<Line>,
    folder: Option<PathBuf>,
    file: Option<(String, File)>,
}

static LOG: LazyLock<Mutex<Log>> = LazyLock::new(Mutex::default);

/// From now on the lines go into files there too.
pub fn keep_in(folder: PathBuf) {
    if let Err(error) = std::fs::create_dir_all(&folder) {
        tracing::warn!("The log cannot be kept in {}: {error}", folder.display());
        return;
    }
    LOG.lock().unwrap().folder = Some(folder);
}

fn forget_old(folder: &Path) {
    for file in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let is_ours = file.file_name().to_string_lossy().starts_with(START);
        let is_old = file
            .metadata()
            .and_then(|file| file.modified())
            .ok()
            .and_then(|at| at.elapsed().ok())
            .is_some_and(|age| age.as_secs() > DAYS * 86_400);
        if is_ours && is_old {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

impl Log {
    fn add(&mut self, line: Line) {
        if let Some(folder) = &self.folder {
            let day = line.at.get(..10).unwrap_or_default().to_owned();
            if self.file.as_ref().is_none_or(|(known, _)| *known != day) {
                forget_old(folder);
                let file = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(folder.join(format!("{START}{day}.log")));
                self.file = file.ok().map(|file| (day, file));
            }
            if let Some((_, file)) = &mut self.file {
                // A full drive must not stop the program.
                let _ = writeln!(
                    file,
                    "{} [{}] {}: {}",
                    line.at.get(..19).unwrap_or(&line.at),
                    line.level,
                    line.source,
                    line.message
                );
            }
        }
        if self.lines.len() >= MOST_LINES {
            self.lines.pop_front();
        }
        self.lines.push_back(line);
    }
}

#[derive(Default)]
struct Words {
    message: String,
    rest: String,
}

impl Visit for Words {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            let _ = write!(self.message, "{value:?}");
        } else if !field.name().starts_with("log.") {
            let _ = write!(self.rest, " {}={value:?}", field.name());
        }
    }
}

pub struct Keeper;

impl<S: Subscriber> Layer<S> for Keeper {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let mut words = Words::default();
        event.record(&mut words);
        let level = match *event.metadata().level() {
            Level::ERROR => "Error",
            Level::WARN => "Warning",
            Level::INFO => "Info",
            _ => "Debug",
        };
        let source = event
            .metadata()
            .target()
            .trim_start_matches("listenarr::")
            .to_owned();
        let message = hide_keys(&format!("{}{}", words.message, words.rest));
        if let Ok(mut log) = LOG.lock() {
            log.add(Line {
                at: dates::now(),
                level,
                source,
                message,
            });
        }
    }
}

/// The newest first. `level` leaves out what matters less.
pub fn lines(level: &str, words: &str, most: usize) -> Vec<Line> {
    let levels: &[&str] = match level.to_lowercase().as_str() {
        "error" => &["Error"],
        "warning" => &["Error", "Warning"],
        _ => &["Error", "Warning", "Info", "Debug"],
    };
    let words = words.trim().to_lowercase();
    let log = LOG.lock().unwrap();
    log.lines
        .iter()
        .rev()
        .filter(|line| {
            levels.contains(&line.level)
                && (words.is_empty() || line.message.to_lowercase().contains(&words))
        })
        .take(most)
        .cloned()
        .collect()
}

fn folder() -> Option<PathBuf> {
    LOG.lock().unwrap().folder.clone()
}

/// The files of the last days, the newest first.
pub fn files() -> Vec<(String, u64)> {
    let mut files: Vec<(String, u64)> = folder()
        .and_then(|folder| std::fs::read_dir(folder).ok())
        .into_iter()
        .flatten()
        .flatten()
        .map(|file| {
            (
                file.file_name().to_string_lossy().into_owned(),
                file.metadata().map_or(0, |file| file.len()),
            )
        })
        .filter(|(name, _)| name.starts_with(START) && name.ends_with(".log"))
        .collect();
    files.sort_by(|a, b| b.cmp(a));
    files
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Ask {
    level: String,
    search: String,
    limit: Option<usize>,
    file: Option<String>,
}

pub async fn index(Query(ask): Query<Ask>) -> Json<Value> {
    let lines = lines(
        &ask.level,
        &ask.search,
        ask.limit.unwrap_or(500).min(MOST_LINES),
    );
    Json(json!({ "logs": lines, "total": lines.len() }))
}

pub async fn download(State(_): State<Shared>, Query(ask): Query<Ask>) -> Result<Response> {
    let known = files();
    let wanted = ask.file.as_deref();
    let name = known
        .iter()
        .map(|(name, _)| name.as_str())
        .find(|name| wanted.is_none_or(|wanted| wanted == *name))
        .ok_or_else(|| Error::not_found("There is no such log."))?;
    let bytes = tokio::fs::read(folder().unwrap_or_default().join(name)).await?;
    Ok((
        [
            (header::CONTENT_TYPE, "text/plain; charset=utf-8".to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{name}\""),
            ),
        ],
        bytes,
    )
        .into_response())
}
