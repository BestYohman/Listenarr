//! A book that is looked for, with everything that decides which release is taken.

use sqlx::{Row, SqlitePool, sqlite::SqliteRow};

use super::release;
use crate::{
    dates,
    db::get,
    error::{Error, Result},
    library::{self, Details, File},
    matching::{self, Facts, Reference},
    profiles,
    quality::{self, Audio, Profile},
};

/// An earlier download of the same book.
#[derive(Clone, Debug)]
pub struct Earlier {
    pub status: i64,
    pub identity: Option<String>,
    pub started: String,
    /// It waits for somebody to say whether it may take the place of what is there.
    pub is_question: bool,
}

pub mod status {
    //! How far a download is, by its number in the database.
    pub const QUEUED: i64 = 0;
    pub const DOWNLOADING: i64 = 1;
    pub const PAUSED: i64 = 2;
    pub const COMPLETED: i64 = 3;
    pub const FAILED: i64 = 4;
    pub const PROCESSING: i64 = 5;
    pub const READY: i64 = 6;
    pub const MOVED: i64 = 7;
    pub const IMPORT_BLOCKED: i64 = 8;
    pub const IMPORT_PENDING: i64 = 9;
    pub const QUALITY_SKIPPED: i64 = 10;
    /// Names as the C# version answers them.
    pub const NAMES: [&str; 11] = [
        "Queued",
        "Downloading",
        "Paused",
        "Completed",
        "Failed",
        "Processing",
        "Ready",
        "Moved",
        "ImportBlocked",
        "ImportPending",
        "QualitySkipped",
    ];
    /// Something still happens with these, so the book is not looked for.
    pub const ACTIVE: [i64; 6] = [
        QUEUED,
        DOWNLOADING,
        PAUSED,
        PROCESSING,
        READY,
        IMPORT_PENDING,
    ];
}

pub struct Wanted {
    pub id: i64,
    pub title: String,
    pub author: Option<String>,
    pub monitored: bool,
    pub reference: Reference,
    pub profile: Option<Profile>,
    /// The length that the book should have.
    pub listed: Option<f64>,
    pub files: Vec<File>,
    pub earlier: Vec<Earlier>,
    numbers: Vec<String>,
}

pub fn audio(file: &File) -> Audio {
    Audio {
        codec: file.codec.clone(),
        container: file.container.clone(),
        format: file.format.clone(),
        bitrate: file.bitrate,
        path: file.path.clone(),
    }
}

fn earlier(row: &SqliteRow) -> Earlier {
    let facts: serde_json::Value = serde_json::from_str(get(row, "Metadata")).unwrap_or_default();
    let fact = |name: &str| {
        crate::json::find(&facts, name)
            .and_then(|value| value.as_str())
            .map(str::to_owned)
    };
    let size: Option<i64> = get(row, "ExpectedFileSize");
    let size = size.or_else(|| Some(get::<i64>(row, "TotalSize")).filter(|size| *size > 0));
    Earlier {
        status: get(row, "Status"),
        identity: fact("ReleaseIdentity").or_else(|| {
            let url: String = get(row, "OriginalUrl");
            release::identity(
                fact("TorrentHash").as_deref(),
                Some(&url).filter(|url| !url.is_empty()).map(String::as_str),
                row.get("Title"),
                size,
            )
        }),
        started: get(row, "StartedAt"),
        is_question: fact("ReplacementReview").is_some(),
    }
}

/// What the matching compares a release with.
pub fn reference(book: &Details, profile: Option<&Profile>) -> Reference {
    let words = |column| book.words(column).unwrap_or_default();
    let mut series: Vec<(String, String)> = book
        .series
        .iter()
        .map(|series| {
            (
                series.name.clone().unwrap_or_default(),
                series.number.clone().unwrap_or_default(),
            )
        })
        .collect();
    series.push((
        book.text("Series").unwrap_or_default(),
        book.text("SeriesNumber").unwrap_or_default(),
    ));
    Reference::new(&Facts {
        title: book.text("Title").unwrap_or_default().as_str(),
        subtitle: book.text("Subtitle").as_deref(),
        authors: &words("Authors"),
        narrators: &words("Narrators"),
        series,
        asin: book.text("Asin").as_deref(),
        isbns: &words("Isbn"),
        language: book.text("Language").as_deref(),
        preferred_languages: profile.map_or(&[], |profile| &profile.languages),
    })
}

pub async fn load(db: &SqlitePool, id: i64) -> Result<Wanted> {
    let book = library::details(db, id)
        .await?
        .ok_or_else(|| Error::not_found("Audiobook not found"))?;
    let profile = match get::<Option<i64>>(&book.row, "QualityProfileId") {
        Some(id) => profiles::all(db).await?.remove(&id),
        None => None,
    };
    let rows = sqlx::query("SELECT * FROM Downloads WHERE AudiobookId = ?")
        .bind(id)
        .fetch_all(db)
        .await?;
    let numbers = book
        .series
        .iter()
        .filter_map(|series| series.number.clone())
        .chain(book.text("SeriesNumber"))
        .collect();
    Ok(Wanted {
        id,
        title: book.text("Title").unwrap_or_default(),
        author: book
            .words("Authors")
            .unwrap_or_default()
            .into_iter()
            .find(|author| !author.trim().is_empty()),
        monitored: get(&book.row, "Monitored"),
        reference: reference(&book, profile.as_ref()),
        profile,
        #[allow(clippy::cast_precision_loss)]
        listed: get::<Option<i64>>(&book.row, "Runtime")
            .filter(|minutes| *minutes > 0)
            .map(|minutes| minutes as f64 * 60.0),
        files: book.files,
        earlier: rows.iter().map(earlier).collect(),
        numbers,
    })
}

impl Wanted {
    pub fn query(&self) -> String {
        matching::query(
            &self.title,
            self.author.as_deref(),
            self.numbers.iter().map(String::as_str),
        )
    }

    pub fn query_title_only(&self) -> String {
        matching::query_title_only(&self.title, self.numbers.iter().map(String::as_str))
    }

    pub fn is_busy(&self) -> bool {
        self.earlier
            .iter()
            .any(|download| status::ACTIVE.contains(&download.status))
    }

    /// The length of what is there, when all of it was measured.
    pub fn measured(&self) -> Option<f64> {
        let seconds: Option<Vec<f64>> = self
            .files
            .iter()
            .map(|file| file.seconds.filter(|seconds| *seconds > 0.0))
            .collect();
        seconds
            .filter(|seconds| !seconds.is_empty())
            .map(|seconds| seconds.iter().sum())
    }

    pub fn is_good_enough(&self) -> bool {
        self.profile.as_ref().is_some_and(|profile| {
            !self.files.is_empty()
                && (!profile.upgrades
                    || self
                        .files
                        .iter()
                        .any(|file| profile.is_enough(&audio(file))))
        })
    }

    /// Why a better copy is not looked for.
    pub fn reason_not_to_upgrade(&self) -> Option<&'static str> {
        if self.files.is_empty() {
            return None;
        }
        let Some(profile) = self.profile.as_ref().filter(|profile| profile.upgrades) else {
            return Some("Upgrades are switched off in its quality profile.");
        };
        let arrived = self
            .files
            .iter()
            .filter_map(|file| dates::read(&file.created))
            .max();
        let waits = |download: &Earlier| {
            download.status == status::IMPORT_BLOCKED
                && (download.is_question || dates::read(&download.started) > arrived)
        };
        if self.earlier.iter().any(waits) {
            return Some("A downloaded copy is waiting for a decision in Activity.");
        }
        let files: Vec<Audio> = self.files.iter().map(audio).collect();
        let ranks: Vec<_> = files
            .iter()
            .map(|file| quality::rank(file, profile))
            .collect();
        if ranks.iter().any(|rank| rank.kbps.is_none()) {
            return Some("Its files have not been measured yet.");
        }
        if !profile.steps.is_empty() && ranks.iter().any(|rank| rank.step.is_none()) {
            return Some("Its quality profile does not list the format of the copy that is there.");
        }
        match (self.listed, self.measured()) {
            (Some(listed), Some(measured)) if (measured - listed).abs() > listed * 0.10 => Some(
                "The length of the copy that is there does not fit the book, so it may be incomplete or there twice.",
            ),
            _ => None,
        }
    }
}

#[cfg(test)]
impl Wanted {
    pub fn for_test(title: &str, author: &str, profile: Profile, files: Vec<File>) -> Self {
        let authors = [author.to_owned()];
        Self {
            id: 1,
            title: title.to_owned(),
            author: Some(author.to_owned()),
            monitored: true,
            reference: Reference::new(&Facts {
                title,
                authors: &authors,
                ..Facts::default()
            }),
            profile: Some(profile),
            listed: None,
            files,
            earlier: Vec::new(),
            numbers: Vec::new(),
        }
    }
}
