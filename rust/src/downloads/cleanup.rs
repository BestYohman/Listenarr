//! Once a book is in the library, its download is taken out of the client, where that is wanted.

use std::path::{Path, PathBuf};

use super::{Download, forget, status, with_status, write};
use crate::{
    Shared,
    clients::{self, Client, is_named_after, work},
    error::Result,
    folders, import,
    library::{self, File},
    paths,
};

pub async fn run(app: &Shared) -> Result<()> {
    let clients = clients::all(&app.db).await?;
    let mut is_changed = false;
    for download in with_status(&app.db, &[status::MOVED]).await? {
        let result = if download.is_direct() {
            own(app, &download).await
        } else {
            match clients.iter().find(|client| client.id == download.client) {
                Some(client)
                    if client.is_enabled && client.remove_completed_downloads != "none" =>
                {
                    in_client(app, client, &download).await
                }
                _ => Ok(false),
            }
        };
        match result {
            Ok(is_gone) => is_changed |= is_gone,
            Err(error) => tracing::warn!(
                "\"{}\" could not be cleaned up yet: {}",
                download.title,
                error.message()
            ),
        }
    }
    if is_changed {
        app.changed();
    }
    Ok(())
}

async fn book_files(app: &Shared, download: &Download) -> Result<Vec<File>> {
    let Some(book) = download.book else {
        return Ok(Vec::new());
    };
    Ok(library::details(&app.db, book)
        .await?
        .map(|book| book.files)
        .unwrap_or_default())
}

/// The library has all files of the book, and none of them is in the folder of the download.
fn library_has_it(files: &[File], source: &Path) -> bool {
    !files.is_empty()
        && files.iter().all(|file| {
            file.path.as_deref().map(Path::new).is_some_and(|path| {
                path.is_file()
                    && !paths::is_really_in(path, source)
                    && !paths::is_same(path, source)
            })
        })
}

fn source(download: &Download) -> Option<PathBuf> {
    download
        .fact("ClientContentPath")
        .or_else(|| Some(download.path.clone()))
        .filter(|path| !path.trim().is_empty())
        .map(PathBuf::from)
}

/// What Listenarr downloaded itself is only in the way now.
async fn own(app: &Shared, download: &Download) -> Result<bool> {
    let folder = app.config.in_config("downloads").join(&download.id);
    if download.path != folder.to_string_lossy() {
        // A folder that somebody filled. Those are cleaned up where they are watched.
        return Ok(false);
    }
    if folder.exists() {
        if !library_has_it(&book_files(app, download).await?, &folder) {
            return Ok(false);
        }
        tokio::fs::remove_dir_all(&folder).await?;
    }
    forget(&app.db, &download.id).await?;
    Ok(true)
}

async fn in_client(app: &Shared, client: &Client, download: &Download) -> Result<bool> {
    let Some(id) = download.in_client() else {
        return Ok(false);
    };
    let files = book_files(app, download).await?;
    let source = source(download);
    let has_it = source
        .as_deref()
        .is_some_and(|source| library_has_it(&files, source));
    let item = work::one(client, &id).await?;
    if !has_it && !item.as_ref().is_some_and(|item| item.may_move) {
        // The files of the download may be the only ones.
        return Ok(false);
    }
    let with_files = client.remove_completed_downloads == "remove_and_delete" && has_it;
    if item.is_some() {
        work::remove(client, &id, with_files).await?;
    }
    if let (true, Some(source), false) = (with_files, source, client.is_torrent()) {
        // Usenet clients forget finished downloads, but leave their files.
        if let Some(reason) = remove_source(app, download, &source, &files).await? {
            tracing::info!("The files of \"{}\" stay, because {reason}", download.title);
        }
    }
    write(
        app,
        download,
        "CleanupSucceeded",
        "Succeeded",
        Some(&format!("Removed from {} after the import.", client.name)),
        None,
    )
    .await?;
    forget(&app.db, &download.id).await?;
    tracing::info!("\"{}\" was taken out of {}", download.title, client.name);
    Ok(true)
}

/// Says why the files were left where they are, when they were.
async fn remove_source(
    app: &Shared,
    download: &Download,
    source: &Path,
    files: &[File],
) -> Result<Option<String>> {
    if !source.exists() {
        return Ok(None);
    }
    if let Some(reason) = reason_to_keep(app, Some(&download.id), source, files).await? {
        return Ok(Some(reason));
    }
    if !is_named_after(&source.to_string_lossy(), &download.title) {
        return Ok(Some(
            "its folder is not named after it, so others may share it".into(),
        ));
    }
    let sizes: Vec<u64> = files
        .iter()
        .filter_map(|file| std::fs::metadata(file.path.as_deref()?).ok())
        .map(|file| file.len())
        .collect();
    let other = import::walk(source)?.into_iter().find(|file| {
        !import::is_leftover(file)
            && !std::fs::metadata(file)
                .is_ok_and(|known| import::is_audio(file) && sizes.contains(&known.len()))
    });
    if let Some(other) = other {
        return Ok(Some(format!(
            "\"{}\" was not imported",
            other.file_name().unwrap_or_default().to_string_lossy()
        )));
    }
    if source.is_dir() {
        tokio::fs::remove_dir_all(source).await?;
    } else {
        tokio::fs::remove_file(source).await?;
    }
    Ok(None)
}

/// Every reason why a folder outside of the library may not be deleted.
pub async fn reason_to_keep(
    app: &Shared,
    own: Option<&str>,
    path: &Path,
    files: &[File],
) -> Result<Option<String>> {
    if !path.is_absolute() || path.parent().and_then(Path::parent).is_none() {
        return Ok(Some(
            "it is too close to the top of the drive to be one download".into(),
        ));
    }
    if std::fs::symlink_metadata(path).is_ok_and(|known| known.file_type().is_symlink()) {
        return Ok(Some("it is a link to somewhere else".into()));
    }
    if folders::all(&app.db)
        .await?
        .iter()
        .any(|root| paths::overlap(root.folder(), path))
    {
        return Ok(Some("it overlaps a library folder".into()));
    }
    let others = sqlx::query("SELECT * FROM Downloads WHERE Id <> ? AND Status NOT IN (4, 10)")
        .bind(own.unwrap_or_default())
        .fetch_all(&app.db)
        .await?;
    let is_shared = others
        .iter()
        .map(Download::read)
        .filter_map(|other| {
            other
                .fact("ClientContentPath")
                .or_else(|| (other.client == super::DIRECT).then_some(other.path))
        })
        .filter(|other| !other.trim().is_empty())
        .any(|other| paths::overlap(Path::new(&other), path));
    if is_shared {
        return Ok(Some("another download uses the same folder".into()));
    }
    if !library_has_it(files, path) {
        return Ok(Some(
            "the imported book could not be found in the library".into(),
        ));
    }
    Ok(None)
}
