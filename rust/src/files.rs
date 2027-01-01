//! The files of the books, as the database knows them.

use std::path::Path;

use sqlx::{SqliteConnection, SqlitePool};

use crate::{dates, error::Result};

/// The C# version also keeps what it worked out about a path. That is left empty here, and it works it out again.
const FORGET: &str = "CanonicalPath = NULL, PathCaseSensitivity = 'Unknown', PathIdentityBoundary = NULL,
    PathIdentityLookupKey = NULL, PathIdentityReason = NULL, PathIdentityState = 'Unavailable', PathOwnershipKey = NULL,
    PathSyntax = NULL, PhysicalIdentityObservedAtUtc = NULL, PhysicalObjectIdentity = NULL";

pub async fn set_path(db: &mut SqliteConnection, id: i64, path: &Path) -> Result<()> {
    sqlx::query(&format!("UPDATE AudiobookFiles SET Path = ?, {FORGET} WHERE Id = ?"))
        .bind(path.to_string_lossy())
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

/// What `ffprobe` or the file itself says about the sound.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sound {
    pub seconds: Option<f64>,
    pub format: Option<String>,
    pub container: Option<String>,
    pub codec: Option<String>,
    pub bitrate: Option<i64>,
    pub sample_rate: Option<i64>,
    pub channels: Option<i64>,
}

pub async fn add(
    db: &mut SqliteConnection,
    book: i64,
    path: &Path,
    size: u64,
    sound: &Sound,
    source: &str,
) -> Result<i64> {
    let id = sqlx::query(
        "INSERT INTO AudiobookFiles (AudiobookId, Path, Size, DurationSeconds, Format, Container, Codec, Bitrate,
            SampleRate, Channels, CreatedAt, Source) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(book)
    .bind(path.to_string_lossy())
    .bind(i64::try_from(size)?)
    .bind(sound.seconds)
    .bind(&sound.format)
    .bind(&sound.container)
    .bind(&sound.codec)
    .bind(sound.bitrate)
    .bind(sound.sample_rate)
    .bind(sound.channels)
    .bind(dates::now())
    .bind(source)
    .execute(db)
    .await?
    .last_insert_rowid();
    Ok(id)
}

pub async fn set_sound(db: &SqlitePool, id: i64, size: u64, sound: &Sound) -> Result<()> {
    sqlx::query(
        "UPDATE AudiobookFiles SET Size = ?, DurationSeconds = ?, Format = ?, Container = ?, Codec = ?, Bitrate = ?,
            SampleRate = ?, Channels = ? WHERE Id = ?",
    )
    .bind(i64::try_from(size)?)
    .bind(sound.seconds)
    .bind(&sound.format)
    .bind(&sound.container)
    .bind(&sound.codec)
    .bind(sound.bitrate)
    .bind(sound.sample_rate)
    .bind(sound.channels)
    .bind(id)
    .execute(db)
    .await?;
    Ok(())
}
