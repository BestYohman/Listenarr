//! In which order the files of a book belong. As in `MultiFileImportPlanner.cs`, so that both versions name them alike.

use std::{
    path::{Path, PathBuf},
    sync::LazyLock,
};

use regex::Regex;

macro_rules! regex {
    ($pattern:expr) => {{
        static REGEX: LazyLock<Regex> = LazyLock::new(|| Regex::new($pattern).unwrap());
        &*REGEX
    }};
}

/// Sorts "2" before "10".
pub fn natural_key(text: &str) -> String {
    regex!(r"[0-9]+|[^0-9]+")
        .find_iter(text)
        .map(|part| {
            part.as_str().parse::<u32>().map_or_else(
                |_| part.as_str().to_uppercase(),
                |number| format!("{number:012}"),
            )
        })
        .collect()
}

/// A file with the numbers of its disc and chapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    pub path: PathBuf,
    pub disc: u32,
    pub chapter: u32,
}

fn hints(path: &Path) -> (Option<u32>, Option<u32>) {
    let text =
        |part: Option<&std::ffi::OsStr>| part.unwrap_or_default().to_string_lossy().into_owned();
    let stem = text(path.file_stem());
    let folder = text(path.parent().and_then(Path::file_name));
    let both = if regex!(r"(?i)\b(?:disc|disk|cd|part|pt|volume|vol|chapter|ch|track)\b")
        .is_match(&folder)
    {
        format!("{folder} {stem}")
    } else {
        stem.clone()
    };
    let number =
        |regex: &Regex, text: &str| regex.captures(text).and_then(|found| found[1].parse().ok());
    let disc = number(
        regex!(r"(?i)\b(?:disc|disk|cd|part|pt|volume|vol)\s*[-_. ]*0*([0-9]+)\b"),
        &both,
    );
    let chapter = regex!(r"(?i)\b(?:chapter|ch|track)\s*[-_. ]*0*([0-9]+)\b");
    let chapter = number(chapter, &stem)
        .or_else(|| number(regex!(r"(?i)^(?:track\s*)?0*([0-9]+)(?:[\s._-]|$)"), &stem))
        .or_else(|| {
            number(
                regex!(r"(?i)(?:^|[\s._\-(\[])\s*0*([0-9]+)\s*(?:[)\]]|$)"),
                &stem,
            )
        })
        .or_else(|| number(chapter, &both));
    (disc, chapter)
}

/// Sorts the files. The numbers in their names are kept when they really count up, and made new otherwise.
pub fn place(mut paths: Vec<PathBuf>) -> Vec<Placed> {
    paths.sort_by_cached_key(|path| natural_key(&path.to_string_lossy()));
    paths.dedup();
    let count = paths.len();
    let found: Vec<(Option<u32>, Option<u32>)> = paths
        .iter()
        .zip(1..)
        .map(|(path, place)| {
            let (disc, chapter) = hints(path);
            if count < 2 {
                return (disc, chapter);
            }
            (
                disc.or(chapter).or(Some(place)),
                chapter.or(disc).or(Some(place)),
            )
        })
        .collect();
    let numbers = |numbers: Vec<Option<u32>>| -> Vec<u32> {
        let counts_up =
            numbers.iter().all(Option::is_some) && numbers.windows(2).all(|pair| pair[0] < pair[1]);
        if counts_up {
            numbers.into_iter().flatten().collect()
        } else {
            (1..).take(count).collect()
        }
    };
    let discs = numbers(found.iter().map(|(disc, _)| *disc).collect());
    let chapters = numbers(found.iter().map(|(_, chapter)| *chapter).collect());
    paths
        .into_iter()
        .zip(discs)
        .zip(chapters)
        .map(|((path, disc), chapter)| Placed {
            path,
            disc,
            chapter,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chapters(names: &[&str]) -> Vec<(String, u32)> {
        place(names.iter().map(PathBuf::from).collect())
            .into_iter()
            .map(|placed| (placed.path.to_string_lossy().into_owned(), placed.chapter))
            .collect()
    }

    #[test]
    fn orders_files() {
        let found = chapters(&["b/Chapter 10.mp3", "b/Chapter 2.mp3", "b/Chapter 1.mp3"]);
        assert_eq!(
            found
                .iter()
                .map(|(_, chapter)| *chapter)
                .collect::<Vec<_>>(),
            [1, 2, 10]
        );
        // The chapters of both discs start at 1, so they are counted through.
        let found = chapters(&["CD 1/01.mp3", "CD 1/02.mp3", "CD 2/01.mp3", "CD 2/02.mp3"]);
        assert_eq!(
            found
                .iter()
                .map(|(_, chapter)| *chapter)
                .collect::<Vec<_>>(),
            [1, 2, 3, 4]
        );
        assert_eq!(found[2].0, "CD 2/01.mp3");
        let found = chapters(&["Start.mp3", "End.mp3"]);
        assert_eq!(
            found,
            [("End.mp3".to_owned(), 1), ("Start.mp3".to_owned(), 2)]
        );
    }
}
