//! Finding the books in a folder: each folder with sound in it is one. As in `WatchedBookFolder.cs`.

use std::{
    path::{Path, PathBuf},
    sync::LazyLock,
    time::SystemTime,
};

use regex::Regex;

use super::names::{as_release, shared_by};
use crate::import::is_audio;

/// Other programs start their folders like this while they work on them.
const UNFINISHED: [&str; 4] = ["_UNPACK_", "_FAILED_", "__ADMIN__", "."];

#[derive(Clone, Debug)]
pub struct BookFolder {
    /// A folder, or a file that lies there alone.
    pub path: PathBuf,
    pub audio: Vec<PathBuf>,
    pub size: u64,
    /// Changes when anything in it does.
    pub signature: String,
    /// What it could be called, the likeliest first.
    pub names: Vec<String>,
}

fn is_disc(name: &str) -> bool {
    static DISC: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^(?:cd|dis[ck]|part|side)[\s._-]*\d{1,3}$").unwrap());
    DISC.is_match(name)
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn stem_of(path: &Path) -> String {
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// Everything in a folder. What cannot be opened, and links, are left out.
fn files_in(folder: &Path, found: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(folder)?.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_file() {
            found.push(entry.path());
        } else if kind.is_dir() {
            let _ = files_in(&entry.path(), found);
        }
    }
    Ok(())
}

/// The folder of the book that a file belongs to: not one for a disc, and not the watched folder itself.
fn book_folder(file: &Path, root: &Path) -> Option<PathBuf> {
    let mut folder = file.parent()?;
    while folder != root && is_disc(&name_of(folder)) {
        folder = folder.parent()?;
    }
    (folder != root && folder.starts_with(root)).then(|| folder.to_path_buf())
}

fn read(path: &Path, root: &Path) -> BookFolder {
    let mut files = Vec::new();
    let is_file = path.is_file();
    if is_file {
        files.push(path.to_path_buf());
    } else {
        let _ = files_in(path, &mut files);
    }
    files.sort_by_cached_key(|file| file.to_string_lossy().to_lowercase());
    let known: Vec<(u64, u128)> = files
        .iter()
        .filter_map(|file| std::fs::metadata(file).ok())
        .map(|file| {
            (
                file.len(),
                file.modified()
                    .ok()
                    .and_then(|at| at.duration_since(SystemTime::UNIX_EPOCH).ok())
                    .map_or(0, |at| at.as_nanos()),
            )
        })
        .collect();
    let size = known.iter().map(|(size, _)| size).sum();
    let newest = known.iter().map(|(_, at)| *at).max().unwrap_or(0);
    let audio: Vec<PathBuf> = files
        .iter()
        .filter(|file| is_audio(file))
        .cloned()
        .collect();
    let mut names = vec![if is_file {
        stem_of(path)
    } else {
        name_of(path)
    }];
    if let [only] = &audio[..] {
        names.push(stem_of(only));
    }
    names.extend(shared_by(&audio));
    if let Some(parent) = path.parent().filter(|parent| *parent != root) {
        names.push(name_of(parent));
        for above in parent.ancestors().take_while(|above| *above != root) {
            names.push(format!("{} - {}", name_of(above), names[0]));
        }
    }
    let mut clean: Vec<String> = Vec::new();
    for name in names
        .iter()
        .flat_map(|name| [as_release(name), name.replace('_', " ").trim().to_owned()])
    {
        if !name.is_empty()
            && !clean
                .iter()
                .any(|known| known.to_lowercase() == name.to_lowercase())
        {
            clean.push(name);
        }
    }
    BookFolder {
        path: path.to_path_buf(),
        audio,
        size,
        signature: format!("{}|{size}|{newest}", files.len()),
        names: clean,
    }
}

/// Every book in a folder. With `loose`, a file that lies in the folder itself is one too.
pub fn find(root: &Path, loose: bool) -> std::io::Result<Vec<BookFolder>> {
    let mut files = Vec::new();
    files_in(root, &mut files)?;
    let mut folders: Vec<PathBuf> = files
        .iter()
        .filter(|file| is_audio(file))
        .filter(|file| {
            let inside = file.strip_prefix(root).unwrap_or(file);
            !inside.components().any(|part| {
                let part = part.as_os_str().to_string_lossy().to_uppercase();
                UNFINISHED.iter().any(|start| part.starts_with(start))
            })
        })
        .filter_map(|file| book_folder(file, root).or_else(|| loose.then(|| file.clone())))
        .collect();
    folders.sort_by_cached_key(|folder| folder.to_string_lossy().to_lowercase());
    folders.dedup();
    let tops: Vec<PathBuf> = folders
        .iter()
        .filter(|folder| {
            !folders
                .iter()
                .any(|other| other != *folder && folder.starts_with(other))
        })
        .cloned()
        .collect();
    Ok(tops.iter().map(|folder| read(folder, root)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_books() {
        let root =
            std::env::temp_dir().join(format!("listenarr-folders-{:x}", rand::random::<u64>()));
        let write = |path: &str| {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "x").unwrap();
        };
        for path in [
            "Jo Inkwell/The Lamp Keeper/CD 1/01.mp3",
            "Jo Inkwell/The Lamp Keeper/CD 2/01.mp3",
            "One File/Jo Inkwell - The Lamp Thief.m4b",
            "_UNPACK_Later/a.mp3",
            "No Sound/readme.txt",
            "loose - one.mp3",
        ] {
            write(path);
        }
        let found = find(&root, false).unwrap();
        let names: Vec<&str> = found
            .iter()
            .map(|folder| folder.names[0].as_str())
            .collect();
        assert_eq!(names, ["The Lamp Keeper", "One File"]);
        assert!(
            found[0]
                .names
                .contains(&"Jo Inkwell - The Lamp Keeper".to_owned()),
            "{:?}",
            found[0].names
        );
        assert!(
            found[1]
                .names
                .contains(&"Jo Inkwell - The Lamp Thief".to_owned())
        );
        assert_eq!(found[0].audio.len(), 2);
        assert_eq!(find(&root, true).unwrap().len(), 3);
        std::fs::remove_dir_all(root).unwrap();
    }
}
