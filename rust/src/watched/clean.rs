//! Deleting the originals in a watched folder, once every one of them is in the library.

use std::path::{Path, PathBuf};

use super::Line;
use crate::{
    Shared,
    downloads::{Download, cleanup, status},
    error::Result,
    import, library, paths,
};

pub struct Imported {
    pub path: PathBuf,
    pub is_deleted: bool,
    pub line: Line,
}

pub async fn run(app: &Shared, root: &Path, source: &str, deletes: bool) -> Result<Vec<Imported>> {
    let rows = sqlx::query("SELECT * FROM Downloads WHERE Status = ? AND AudiobookId IS NOT NULL ORDER BY StartedAt DESC").bind(status::MOVED).fetch_all(&app.db).await?;
    let mut done: Vec<Imported> = Vec::new();
    for download in rows.iter().map(Download::read) {
        let path = PathBuf::from(&download.path);
        let is_ours = download.fact("Source").as_deref() == Some(source)
            && paths::is_in(&path, root)
            && path.exists();
        if !is_ours || done.iter().any(|known| known.path == path) {
            continue;
        }
        let (is_deleted, message) = if deletes {
            match delete(app, root, &path, &download).await {
                Ok(None) => (true, "Imported, and the original was deleted.".to_owned()),
                Ok(Some(reason)) => (
                    false,
                    format!("Imported. The original was kept, because {reason}."),
                ),
                Err(error) => {
                    tracing::warn!(
                        "\"{}\" could not be deleted: {}",
                        path.display(),
                        error.message()
                    );
                    (false, "Imported. The original could not be deleted yet, so Listenarr will try again.".to_owned())
                }
            }
        } else {
            (false, "Imported.".to_owned())
        };
        let line = Line {
            name: download.title.clone(),
            message,
            choose_id: None,
            title: None,
            author: None,
        };
        done.push(Imported {
            path,
            is_deleted,
            line,
        });
    }
    Ok(done)
}

/// Nothing when it is gone, and otherwise why it stays.
async fn delete(
    app: &Shared,
    root: &Path,
    path: &Path,
    download: &Download,
) -> Result<Option<String>> {
    if paths::is_in(root, path) {
        return Ok(Some("it is the watched folder itself".into()));
    }
    let Some(book) = download.book else {
        return Ok(Some("its book is gone".into()));
    };
    let files = library::details(&app.db, book)
        .await?
        .map(|book| book.files)
        .unwrap_or_default();
    if let Some(reason) = cleanup::reason_to_keep(app, Some(&download.id), path, &files).await? {
        return Ok(Some(reason));
    }
    let mut copies: Vec<u64> = files
        .iter()
        .filter_map(|file| std::fs::metadata(file.path.as_deref()?).ok())
        .map(|file| file.len())
        .collect();
    for file in import::walk(path)? {
        if import::is_leftover(&file) {
            continue;
        }
        let name = file
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        if !import::is_audio(&file) {
            return Ok(Some(format!("it also holds {name}")));
        }
        let size = std::fs::metadata(&file)?.len();
        match copies.iter().position(|copy| *copy == size) {
            Some(place) => {
                copies.swap_remove(place);
            }
            None => {
                return Ok(Some(format!(
                    "{name} has no copy of the same size in the library"
                )));
            }
        }
    }
    if path.is_file() {
        std::fs::remove_file(path)?
    } else {
        std::fs::remove_dir_all(path)?
    }
    tracing::info!(
        "Deleted \"{}\", which is in the library now",
        path.display()
    );
    // The folder of the author is of no use without books.
    for parent in path
        .ancestors()
        .skip(1)
        .take_while(|parent| paths::is_in(parent, root) && !paths::is_same(parent, root))
    {
        let is_empty = std::fs::read_dir(parent)?
            .flatten()
            .all(|entry| entry.path().is_file() && import::is_leftover(&entry.path()));
        if !is_empty {
            break;
        }
        std::fs::remove_dir_all(parent)?;
    }
    Ok(None)
}
