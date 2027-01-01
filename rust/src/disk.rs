//! Changes on the disk. Everything here stays inside the folders that are set for it.

use std::path::{Path, PathBuf};

use crate::{
    App,
    edit::Removed,
    error::{Error, Result},
    folders,
    library::{self, Details},
    paths,
};

/// Folders that are left behind empty, up to but not including `stop`.
pub async fn remove_empty(folder: &Path, stop: &Path) {
    let mut folder = folder.to_path_buf();
    while paths::is_in(&folder, stop) && !paths::is_same(&folder, stop) {
        // Fails when something is in it, which is the point.
        if tokio::fs::remove_dir(&folder).await.is_err() {
            return;
        }
        let Some(parent) = folder.parent() else {
            return;
        };
        folder = parent.to_path_buf();
    }
}

/// Removes the files of a book, and with `whole_folder` everything else in its folder.
pub async fn delete_book(app: &App, book: &Details, whole_folder: bool) -> Result<Removed> {
    let roots = folders::all(&app.db).await?;
    let mut removed = Removed::default();
    let base = book
        .text("BasePath")
        .filter(|base| !base.trim().is_empty())
        .map(PathBuf::from);
    let mut files: Vec<PathBuf> = book
        .files
        .iter()
        .filter_map(|file| file.path.as_deref())
        .map(PathBuf::from)
        .collect();
    if let Some(file) = book.text("FilePath").map(PathBuf::from)
        && !files.contains(&file)
        && !paths::extension(&file).is_empty()
    {
        files.push(file);
    }
    for path in files.iter().chain(&base) {
        let Some(root) = folders::of(&roots, path) else {
            return Err(Error::conflict(format!(
                "\"{}\" is not in one of your library folders, so nothing was removed.",
                path.display()
            )));
        };
        if !root.is_there() {
            return Err(Error::conflict(format!(
                "The library folder \"{}\" cannot be reached right now.",
                root.name
            )));
        }
        // A link in the library could lead anywhere.
        if !paths::is_in(&paths::real(path), &paths::real(root.folder())) {
            return Err(Error::conflict(format!(
                "\"{}\" leads out of your library through a link.",
                path.display()
            )));
        }
    }
    for file in &files {
        match tokio::fs::remove_file(file).await {
            Ok(()) => removed.files += 1,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(Error::conflict(format!(
                    "\"{}\" could not be removed: {error}",
                    file.display()
                )));
            }
        }
    }
    let Some(base) = base else { return Ok(removed) };
    let Some(root) = folders::of(&roots, &base) else {
        return Ok(removed);
    };
    if paths::is_same(root.folder(), &base) {
        return Ok(removed);
    }
    if whole_folder && tokio::fs::try_exists(&base).await? {
        let id: i64 = crate::db::get(&book.row, "Id");
        let others = library::all(&app.db).await?;
        let shared = others.iter().filter(|other| other.id != id).find(|other| {
            other
                .base_path
                .as_deref()
                .is_some_and(|other| paths::overlap(Path::new(other), &base))
        });
        if let Some(other) = shared {
            return Err(Error::conflict(format!(
                "\"{}\" has files in the same folder, so the folder stays.",
                other.title()
            )));
        }
        tokio::fs::remove_dir_all(&base).await.map_err(|error| {
            Error::conflict(format!("The folder could not be removed: {error}"))
        })?;
        removed.folder = Some(base.clone());
    }
    remove_empty(
        base.parent()
            .filter(|_| removed.folder.is_some())
            .unwrap_or(&base),
        root.folder(),
    )
    .await;
    Ok(removed)
}

/// Free and whole size of the drive of a folder, in bytes.
#[cfg(windows)]
pub fn room(folder: &Path) -> Option<(u64, u64)> {
    use std::os::windows::ffi::OsStrExt;
    let name: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let (mut free, mut total) = (0, 0);
    // SAFETY: the name ends with a zero, and both numbers are ours.
    let worked = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            name.as_ptr(),
            &raw mut free,
            &raw mut total,
            std::ptr::null_mut(),
        )
    };
    (worked != 0).then_some((free, total))
}

#[cfg(not(windows))]
pub fn room(folder: &Path) -> Option<(u64, u64)> {
    let room = rustix::fs::statvfs(folder).ok()?;
    Some((room.f_bavail * room.f_frsize, room.f_blocks * room.f_frsize))
}
