//! Folders and files of this computer.

use std::path::{Component, Path, PathBuf};

/// What two ways to write the same path have in common. Windows does not look at the case of letters.
fn key(path: &Path) -> Vec<String> {
    path.components()
        .filter(|part| !matches!(part, Component::CurDir))
        .map(|part| {
            let text = part.as_os_str().to_string_lossy();
            if cfg!(windows) {
                text.replace('/', "\\").to_lowercase()
            } else {
                text.into_owned()
            }
        })
        .collect()
}

pub fn is_same(a: &Path, b: &Path) -> bool {
    key(a) == key(b)
}

/// Whether `path` is `folder` or something in it. Says nothing about links.
pub fn is_in(path: &Path, folder: &Path) -> bool {
    let folder = key(folder);
    !folder.is_empty() && key(path).starts_with(&folder)
}

/// As `is_in`, also when one of them is reached through a link or another drive letter.
pub fn is_really_in(path: &Path, folder: &Path) -> bool {
    is_in(path, folder) || is_in(&real(path), &real(folder))
}

/// Without links. What does not exist yet is added as it is written.
pub fn real(path: &Path) -> PathBuf {
    let mut missing = Vec::new();
    let mut known = path;
    loop {
        if let Ok(real) = dunce::canonicalize(known) {
            return missing
                .iter()
                .rev()
                .fold(real, |path, name| path.join(name));
        }
        let (Some(parent), Some(name)) = (known.parent(), known.file_name()) else {
            return path.to_path_buf();
        };
        missing.push(name.to_owned());
        known = parent;
    }
}

pub fn overlap(a: &Path, b: &Path) -> bool {
    is_really_in(a, b) || is_really_in(b, a)
}

/// A folder as a person typed it: a full path, without `..` and without a slash at the end.
pub fn typed_folder(text: &str) -> Result<PathBuf, String> {
    let text = text.trim().trim_matches('"').trim();
    if text.is_empty() {
        return Err("Choose a folder.".to_owned());
    }
    let text = if cfg!(windows) {
        text.replace('/', "\\")
    } else {
        text.to_owned()
    };
    let path = Path::new(&text);
    if !path.is_absolute() {
        return Err(format!("\"{text}\" is not a full folder path."));
    }
    if path.components().any(|part| part == Component::ParentDir) {
        return Err(format!(
            "\"{text}\" goes back up with \"..\". Write the folder out."
        ));
    }
    // Puts the parts together again, which drops doubled and last slashes.
    Ok(path.components().collect())
}

pub fn is_whole_drive(path: &Path) -> bool {
    path.parent().is_none()
}

/// Under the folder of Listenarr in a recycle bin, which the clean-up empties.
pub const BIN: &str = "Listenarr";

pub fn bin_overlaps(bin: &Path, library: &Path) -> bool {
    is_really_in(bin, library) || is_really_in(library, &bin.join(BIN))
}

pub fn extension(path: &Path) -> String {
    path.extension()
        .map(|kind| kind.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_what_is_inside() {
        let books = Path::new("/books");
        assert!(is_in(Path::new("/books/a/b.mp3"), books));
        assert!(is_in(books, books));
        assert!(!is_in(Path::new("/books 2/a"), books));
        assert!(!is_in(Path::new("/"), books));
        assert!(bin_overlaps(Path::new("/books/bin"), books));
        assert!(!bin_overlaps(Path::new("/"), Path::new("/books")));
    }

    #[test]
    fn reads_a_typed_folder() {
        let (typed, expected) = if cfg!(windows) {
            (" C:/books//new\\ ", "C:\\books\\new")
        } else {
            (" /books//new/ ", "/books/new")
        };
        assert_eq!(typed_folder(typed).unwrap(), Path::new(expected));
        if cfg!(windows) {
            let shared = typed_folder(r"\\nas\books\new").unwrap();
            assert_eq!(shared, Path::new(r"\\nas\books\new"));
        }
        assert!(typed_folder("books").is_err());
        assert!(typed_folder("/books/../etc").is_err());
        assert!(typed_folder(r"C:\books\..\other").is_err());
        assert!(typed_folder("").is_err());
    }
}
