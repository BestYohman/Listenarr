//! Copies that were replaced go to the recycle bin. They wait beside their book until then.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::Row;

use super::journal::{copy, digest};
use crate::{
    Shared, dates,
    db::get,
    error::{Error, Result},
    folders, library,
    naming::safe,
    paths,
    settings::Upgrades,
};

/// The folder of Listenarr in each bin, as in the C# version. Nothing else in a bin is ever touched.
const FOLDER: &str = "Listenarr";
const MARKER: &str = "replaced-copy.json";

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct OldFile {
    path: PathBuf,
    temporary: String,
    #[serde(default)]
    length: u64,
    #[serde(default)]
    digest: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Upgrade {
    book: i64,
    root: PathBuf,
    old: Vec<OldFile>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Marker {
    audiobook_id: i64,
    title: Option<String>,
    recycled_at_utc: String,
    files: Vec<MarkerFile>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct MarkerFile {
    original_path: PathBuf,
    stored_as: PathBuf,
}

/// Bins that are there and have nothing to do with the library.
async fn bins(app: &Shared, settings: &Upgrades) -> Result<Vec<PathBuf>> {
    let roots = folders::all(&app.db).await?;
    Ok(settings
        .bins()
        .filter(|bin| {
            bin.is_dir()
                && !roots
                    .iter()
                    .any(|root| paths::bin_overlaps(bin, root.folder()))
        })
        .map(Path::to_path_buf)
        .collect())
}

fn drive(path: &Path) -> Option<String> {
    path.components()
        .next()
        .map(|part| part.as_os_str().to_string_lossy().to_lowercase())
}

pub async fn run(app: &Shared) -> Result<()> {
    let settings = Upgrades::load(app);
    let bins = bins(app, &settings).await?;
    if bins.is_empty() {
        return Ok(());
    }
    let waiting = sqlx::query(
        "SELECT Id, AudiobookTitle, Timestamp, Data FROM History
         WHERE EventType = 'ReleaseUpgraded' AND Data IS NOT NULL AND Data NOT LIKE '%\"RecycledTo\"%' ORDER BY Id",
    )
    .fetch_all(&app.db)
    .await?;
    for row in waiting {
        let _turn = app.files_turn.lock().await;
        let id: i64 = get(&row, "Id");
        if let Err(error) = store(
            app,
            id,
            row.get("AudiobookTitle"),
            get(&row, "Timestamp"),
            get(&row, "Data"),
            &bins,
        )
        .await
        {
            tracing::warn!(
                "A replaced copy stays beside its book for now: {}",
                error.message()
            );
        }
    }
    if settings.recycle_bin_cleanup_days > 0 {
        let age = Duration::from_secs(
            u64::try_from(settings.recycle_bin_cleanup_days).unwrap_or(0) * 24 * 3600,
        );
        for bin in &bins {
            clean(&bin.join(FOLDER), age).await;
        }
    }
    Ok(())
}

async fn store(
    app: &Shared,
    id: i64,
    title: Option<String>,
    at: String,
    data: String,
    bins: &[PathBuf],
) -> Result<()> {
    let upgrade: Upgrade =
        serde_json::from_str(&data).map_err(|_| Error::bad("Its history entry cannot be read."))?;
    let mut data: Value = serde_json::from_str(&data)?;
    let started = data["RecyclingTo"]
        .as_str()
        .map(PathBuf::from)
        .filter(|path| bins.iter().any(|bin| paths::is_in(path, &bin.join(FOLDER))));
    let bin = bins
        .iter()
        .find(|bin| drive(bin) == drive(&upgrade.root))
        .unwrap_or(&bins[0]);
    let name = safe(title.as_deref().unwrap_or("Unknown"))
        .chars()
        .take(80)
        .collect::<String>();
    let target = started.unwrap_or_else(|| {
        bin.join(FOLDER).join(format!(
            "{} {} ({id})",
            at.get(..16)
                .unwrap_or(&at)
                .replace(':', "")
                .replace('T', " "),
            name.trim_matches([' ', '.'])
        ))
    });
    // The book may have moved to another folder meanwhile.
    let now = library::details(&app.db, upgrade.book)
        .await?
        .and_then(|book| book.text("BasePath"))
        .map(PathBuf::from);
    let roots: Vec<&PathBuf> = std::iter::once(&upgrade.root).chain(now.as_ref()).collect();
    let mut moves = Vec::new();
    let mut marker = Marker {
        audiobook_id: upgrade.book,
        title,
        recycled_at_utc: crate::json::utc_date(&dates::now()),
        files: Vec::new(),
    };
    for old in &upgrade.old {
        let inside = old
            .path
            .strip_prefix(&upgrade.root)
            .map_err(|_| Error::bad("Its history entry names an unexpected file."))?;
        let is_ours = old.temporary.starts_with(".listenarr-upgrade-")
            && Path::new(&old.temporary)
                .extension()
                .is_some_and(|kind| kind == "bak");
        if !is_ours || Path::new(&old.temporary).components().count() != 1 {
            return Err(Error::bad("Its history entry names an unexpected file."));
        }
        let folder = inside.parent().unwrap_or(Path::new(""));
        if let Some(there) = roots
            .iter()
            .map(|root| root.join(folder).join(&old.temporary))
            .find(|path| path.is_file())
        {
            moves.push((there, target.join(inside), old));
        }
        marker.files.push(MarkerFile {
            original_path: old.path.clone(),
            stored_as: inside.to_path_buf(),
        });
    }
    let remember = |data: &Value, message: Option<String>| {
        sqlx::query("UPDATE History SET Data = ?, Message = COALESCE(?, Message) WHERE Id = ?")
            .bind(data.to_string())
            .bind(message)
            .bind(id)
            .execute(&app.db)
    };
    if moves.is_empty() && !target.is_dir() {
        // Only when the drive of the book is really there.
        if upgrade.root.is_dir() {
            data["RecycledTo"] = "missing".into();
            remember(
                &data,
                Some("The previous copy is no longer beside the book.".into()),
            )
            .await?;
        }
        return Ok(());
    }
    data["RecyclingTo"] = target.to_string_lossy().into();
    remember(&data, None).await?;
    tokio::fs::create_dir_all(&target).await?;
    crate::config::write_whole(&target.join(MARKER), &serde_json::to_string(&marker)?)?;
    for (from, to, old) in &moves {
        put_away(from, to, old).await?;
    }
    if let Some(data) = data.as_object_mut() {
        data.remove("RecyclingTo");
    }
    data["RecycledTo"] = target.to_string_lossy().into();
    remember(
        &data,
        Some(format!("The previous copy is in {}.", target.display())),
    )
    .await?;
    tracing::info!(
        "A replaced copy is in the recycle bin: {}",
        target.display()
    );
    Ok(())
}

async fn put_away(from: &Path, to: &Path, old: &OldFile) -> Result<()> {
    if let Some(folder) = to.parent() {
        tokio::fs::create_dir_all(folder).await?;
    }
    if to.exists() {
        // Half a copy of an earlier try, or a whole one.
        tokio::fs::remove_file(to).await?;
    }
    if tokio::fs::rename(from, to).await.is_ok() {
        return Ok(());
    }
    let partial = to.with_file_name(format!(
        "{}.partial",
        to.file_name().unwrap_or_default().to_string_lossy()
    ));
    let _ = tokio::fs::remove_file(&partial).await;
    copy(from, &partial, false).await?;
    let is_same = match &old.digest {
        Some(known) if !known.is_empty() => digest(&partial).await?.eq_ignore_ascii_case(known),
        _ => tokio::fs::metadata(&partial).await?.len() == old.length,
    };
    if !is_same {
        tokio::fs::remove_file(&partial).await?;
        return Err(Error::conflict(
            "The copy in the recycle bin is not like the original, so the original stays.",
        ));
    }
    tokio::fs::rename(&partial, to).await?;
    tokio::fs::remove_file(from).await?;
    Ok(())
}

/// Only folders that Listenarr filled itself, which its list in them shows.
async fn clean(folder: &Path, age: Duration) {
    let Ok(mut all) = tokio::fs::read_dir(folder).await else {
        return;
    };
    while let Ok(Some(entry)) = all.next_entry().await {
        let path = entry.path();
        let Ok(text) = tokio::fs::read_to_string(path.join(MARKER)).await else {
            continue;
        };
        let Ok(marker) = serde_json::from_str::<Marker>(&text) else {
            continue;
        };
        if dates::since(&marker.recycled_at_utc).is_some_and(|since| since > age) {
            match tokio::fs::remove_dir_all(&path).await {
                Ok(()) => tracing::info!("Emptied the recycle bin: {}", path.display()),
                Err(error) => {
                    tracing::warn!("\"{}\" could not be removed: {error}", path.display())
                }
            }
        }
    }
}
