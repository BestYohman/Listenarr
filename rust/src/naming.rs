//! What folders and files of books are called. As in `FileNamingService.cs`, so that both versions agree.

use std::{path::PathBuf, sync::LazyLock};

use regex::Regex;

use crate::settings::Settings;

/// Stands where a word of the pattern had no value, until the signs around it are gone too.
const NOTHING: char = '\u{1}';

const WORDS: [&str; 14] = [
    "Author",
    "Title",
    "Subtitle",
    "Edition",
    "Series",
    "SeriesNumber",
    "Narrator",
    "Publisher",
    "Language",
    "Asin",
    "Year",
    "Quality",
    "DiskNumber",
    "ChapterNumber",
];

/// What is put in the place of the words.
#[derive(Clone, Debug, Default)]
pub struct Names {
    pub author: String,
    pub title: String,
    pub subtitle: String,
    pub edition: String,
    pub series: String,
    pub series_number: String,
    pub narrator: String,
    pub publisher: String,
    pub language: String,
    pub asin: String,
    pub year: String,
    pub quality: String,
    pub disk: Option<u32>,
    pub chapter: Option<u32>,
}

impl Names {
    fn of(&self, word: &str) -> Option<String> {
        let or = |text: &str, other: &str| {
            if text.trim().is_empty() {
                other.to_owned()
            } else {
                text.to_owned()
            }
        };
        let number = |number: Option<u32>| {
            number
                .filter(|number| *number > 0)
                .map(|number| number.to_string())
        };
        Some(match word.to_ascii_lowercase().as_str() {
            "author" => or(&self.author, "Unknown Author"),
            "title" => or(&self.title, "Unknown Title"),
            "subtitle" => self.subtitle.clone(),
            "edition" => self.edition.clone(),
            "series" => self.series.clone(),
            "seriesnumber" => self.series_number.clone(),
            "narrator" => self.narrator.clone(),
            "publisher" => self.publisher.clone(),
            "language" => self.language.clone(),
            "asin" => self.asin.clone(),
            "year" => self.year.clone(),
            "quality" => self.quality.clone(),
            "disknumber" => number(self.disk)?,
            "chapternumber" => number(self.chapter)?,
            _ => return None,
        })
        .filter(|value| !value.trim().is_empty())
    }
}

static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{(\w+)(?::([^}]+))?\}").unwrap());

/// Why a pattern cannot be used.
pub fn problem(pattern: &str) -> Option<String> {
    for word in WORD.captures_iter(pattern) {
        if !WORDS
            .iter()
            .any(|known| known.eq_ignore_ascii_case(&word[1]))
        {
            return Some(format!(
                "{{{}}} is not known. There are {}.",
                &word[1],
                WORDS.join(", ")
            ));
        }
    }
    let rest = WORD.replace_all(pattern, "");
    rest.contains(['{', '}'])
        .then(|| "A { or } has no other half.".to_owned())
}

/// `00` makes 7 into 07.
fn with_format(value: &str, format: &str) -> String {
    let zeros = format.chars().filter(|letter| *letter == '0').count();
    match value.parse::<i64>() {
        Ok(number) if zeros > 0 => format!("{number:0zeros$}"),
        _ => value.to_owned(),
    }
}

/// Names that Windows keeps for devices.
fn is_device(name: &str) -> bool {
    let name = name.to_uppercase();
    let numbered = |start: &str| {
        name.strip_prefix(start).is_some_and(|number| {
            let mut letters = number.chars();
            letters
                .next()
                .is_some_and(|letter| "123456789\u{b9}\u{b2}\u{b3}".contains(letter))
                && letters.next().is_none()
        })
    };
    matches!(name.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT")
}

/// One part of a path that every system can have, so that a library can move to another computer.
pub fn safe(text: &str) -> String {
    static DASHES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:\s*-\s*){2,}").unwrap());
    static LINES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"_+").unwrap());
    static START: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*[-_]+\s*").unwrap());
    static END: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*[-_]+\s*$").unwrap());
    let mut name = String::with_capacity(text.len());
    for letter in text.chars() {
        match letter {
            letter if letter.is_control() => {}
            ':' | '/' | '\\' => name.push_str(" - "),
            '<' | '>' | '"' | '|' | '?' | '*' => name.push('_'),
            letter => name.push(letter),
        }
    }
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = DASHES.replace_all(&name, " - ");
    let name = LINES.replace_all(&name, "_");
    let name = name.trim().trim_end_matches(['.', ' ']);
    let name = START.replace(name, "");
    let name = END.replace(&name, "");
    if name.trim().is_empty() {
        return "Unknown".to_owned();
    }
    let (stem, rest) = name
        .find('.')
        .map_or((&*name, ""), |dot| name.split_at(dot));
    if is_device(stem) {
        format!("{stem}_{rest}")
    } else {
        name.into_owned()
    }
}

const SIGNS: [char; 5] = ['-', '\u{2013}', '\u{2014}', ':', '_'];

/// Takes away brackets that are left with nothing in them.
fn without_empty_brackets(part: &str) -> String {
    let mut kept: Vec<char> = Vec::with_capacity(part.len());
    for letter in part.chars() {
        let opening = match letter {
            ')' => '(',
            ']' => '[',
            '}' => '{',
            _ => {
                kept.push(letter);
                continue;
            }
        };
        let is_filler =
            |letter: &char| *letter == NOTHING || letter.is_whitespace() || SIGNS.contains(letter);
        let start = kept.iter().rposition(|letter| !is_filler(letter));
        match start {
            Some(start) if kept[start] == opening && kept[start..].contains(&NOTHING) => {
                kept.truncate(start);
                kept.push(NOTHING);
            }
            _ => kept.push(letter),
        }
    }
    kept.into_iter().collect()
}

/// Takes away what stood between a word without a value and its neighbour.
fn clean(part: &str) -> String {
    static RUN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new("[\\s\\-\u{2013}\u{2014}:_\u{1}]+").unwrap());
    let mut part = part.to_owned();
    if part.contains(NOTHING) {
        part = without_empty_brackets(&part);
        part = RUN
            .replace_all(&part, |run: &regex::Captures| {
                let run = run.get(0).unwrap();
                let text = run.as_str();
                let (Some(first), Some(last)) = (text.find(NOTHING), text.rfind(NOTHING)) else {
                    return text.to_owned();
                };
                let before = part[..run.start()].chars().next_back();
                let after = part[run.end()..].chars().next();
                if before.is_none_or(|letter| "([{".contains(letter))
                    || after.is_none_or(|letter| ")]}".contains(letter))
                {
                    return String::new();
                }
                let (left, right) = (&text[..first], &text[last + NOTHING.len_utf8()..]);
                let is_blank = |text: &str| text.trim().is_empty();
                let right_wins = !is_blank(right) || is_blank(left) && !right.is_empty();
                if right_wins { right } else { left }.to_owned()
            })
            .into_owned();
    }
    part.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The parts of a path, one under the other.
pub fn render(pattern: &str, names: &Names) -> Vec<String> {
    let text = WORD.replace_all(pattern, |word: &regex::Captures| {
        names.of(&word[1]).map_or_else(
            || NOTHING.to_string(),
            |value| {
                safe(&word.get(2).map_or_else(
                    || value.clone(),
                    |format| with_format(&value, format.as_str()),
                ))
            },
        )
    });
    let mut parts: Vec<String> = text
        .split(['/', '\\'])
        .map(clean)
        .filter(|part| !part.is_empty())
        .collect();
    // A series with the name of its book would make the same folder twice.
    parts.dedup_by(|part, before| part.to_lowercase() == before.to_lowercase());
    parts.iter().map(|part| safe(part)).collect()
}

fn has_numbers(pattern: &str) -> bool {
    let pattern = pattern.to_ascii_lowercase();
    pattern.contains("disknumber") || pattern.contains("chapternumber")
}

fn or<'a>(pattern: &'a str, other: &'a str) -> &'a str {
    if pattern.trim().is_empty() {
        other
    } else {
        pattern
    }
}

/// Without a pattern for folders, the one for files names both.
fn split_pattern(settings: &Settings) -> (String, String) {
    let pattern = or(&settings.file_naming_pattern, "{Author}/{Title}/{Title}");
    pattern.rsplit_once(['/', '\\']).map_or_else(
        || (String::new(), pattern.to_owned()),
        |(folder, file)| (folder.to_owned(), file.to_owned()),
    )
}

/// The folder of a book in its library folder.
pub fn folder(settings: &Settings, names: &Names) -> PathBuf {
    let pattern = if settings.folder_naming_pattern.trim().is_empty() {
        split_pattern(settings).0
    } else {
        settings.folder_naming_pattern.clone()
    };
    render(&pattern, names).iter().collect()
}

/// The name of one file of a book, which can be in a folder of its own. `place` is its number among `of` files.
pub fn file(settings: &Settings, names: &Names, kind: &str, place: usize, of: usize) -> PathBuf {
    let is_many = of > 1;
    let has_folders = !settings.folder_naming_pattern.trim().is_empty();
    let single = if has_folders {
        settings.file_naming_pattern.clone()
    } else {
        split_pattern(settings).1
    };
    let pattern = if is_many {
        or(&settings.multi_file_naming_pattern, &single)
    } else {
        &single
    };
    let pattern = or(pattern, "{Title}");
    let mut parts = render(pattern, names);
    let mut name = parts.pop().unwrap_or_else(|| "Unknown".to_owned());
    if is_many && !has_numbers(pattern) {
        name = format!("{name} ({place})");
    }
    parts.push(format!("{name}.{}", kind.trim_start_matches('.')));
    parts.iter().collect()
}

/// Windows cannot have longer paths everywhere, so the longest parts are made shorter.
pub fn within_limits(path: PathBuf) -> PathBuf {
    if cfg!(windows) {
        shorten(&path, 259)
    } else {
        path
    }
}

fn shorten(path: &std::path::Path, most: usize) -> PathBuf {
    let mut parts: Vec<String> = path
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect();
    let kind = path
        .extension()
        .map(|kind| format!(".{}", kind.to_string_lossy()))
        .unwrap_or_default();
    let length = |text: &str| text.encode_utf16().count();
    let fixed = parts.len().min(2);
    for _ in 0..50 {
        let whole: PathBuf = parts.iter().collect();
        let excess = length(&whole.to_string_lossy()).saturating_sub(most);
        let last = parts.len() - 1;
        let own = |place: usize, part: &String| {
            length(part) - if place == last { length(&kind) } else { 0 }
        };
        let longest = parts
            .iter()
            .enumerate()
            .skip(fixed)
            .max_by_key(|(place, part)| own(*place, part));
        let Some((place, size)) = longest.map(|(place, part)| (place, own(place, part))) else {
            break;
        };
        let too_long = length(&parts[place]).saturating_sub(255);
        if excess == 0 && too_long == 0 || size <= 1 {
            break;
        }
        let stem = if place == last {
            parts[place].strip_suffix(&kind).unwrap_or(&parts[place])
        } else {
            &parts[place]
        };
        let keep = size.saturating_sub(excess.max(too_long)).max(1);
        let mut short = String::new();
        for letter in stem.chars() {
            if length(&short) + letter.len_utf16() > keep {
                break;
            }
            short.push(letter);
        }
        let short = short.trim_end();
        parts[place] = if place == last {
            format!("{short}{kind}")
        } else {
            short.to_owned()
        };
    }
    parts.iter().collect()
}

mod credits {
    use super::{LazyLock, Regex};

    const AGENTS: &str = "(?:translator|traducteur|traductrice|traduttore|tradutor|tradutora|traductor|traductora|\
        ubersetzer|übersetzer|editor|editora|editeur|éditeur|illustrator|adapter|adaptateur|annotator|compiler|\
        contributor)s?";
    const WORKS: &str = "translated|translation|traducao|tradução|traduccion|traducción|edited|adapted|adaptado|\
        adaptation|illustrated|annotated|annotation|introduction|introductions|introduccion|introducción|foreword|\
        afterword|preface|préface|prefacio|postface|avant-propos|prologue|prologo|prólogo|essay|notes";
    const FILLERS: &str = r"by|and|or|jr\.?|sr\.?|ph\.?d\.?|m\.?d\.?|series";

    fn regex(start: &str, role: &str, end: &str) -> Regex {
        let body =
            format!(r"(?:(?:{FILLERS})\s+)*(?:{role})(?:\s+(?:{AGENTS}|{WORKS}|{FILLERS}))*");
        Regex::new(&format!("(?i){start}{body}{end}")).unwrap()
    }

    static DASH: LazyLock<Regex> = LazyLock::new(|| {
        regex(
            "\\s[-\u{2013}\u{2014}]\\s*",
            &format!("{AGENTS}|{WORKS}"),
            "$",
        )
    });
    static BRACKET: LazyLock<Regex> = LazyLock::new(|| {
        regex(
            r"\s*\(\s*",
            &format!(r"{AGENTS}|(?:{WORKS})\s+by"),
            r"\s*\)\s*$",
        )
    });
    static LOOSE: LazyLock<Regex> =
        LazyLock::new(|| regex(r"\s*\(\s*", &format!("{AGENTS}|{WORKS}"), r"\s*\)\s*$"));

    /// "Constance Garnett - translator" did not write the book.
    pub fn is_role(name: &str) -> bool {
        let name = name.trim();
        BRACKET.is_match(name) || DASH.is_match(name)
    }

    pub fn without_role(name: &str) -> String {
        let name = name.trim();
        let mut left = name.to_owned();
        for _ in 0..4 {
            let next = LOOSE.replace(&left, "").trim_end().to_owned();
            let next = DASH.replace(&next, "").trim_end().to_owned();
            if next == left {
                break;
            }
            left = next;
        }
        let left = left
            .trim()
            .trim_end_matches([',', '-', '\u{2013}', '\u{2014}', '(', ' ']);
        if left.is_empty() {
            name.to_owned()
        } else {
            left.to_owned()
        }
    }
}

/// The author that a book is filed under: the first who wrote it, not who translated or edited it.
pub fn first_author(authors: &[String]) -> String {
    let named = || authors.iter().filter(|name| !name.trim().is_empty());
    named()
        .find(|name| !credits::is_role(name))
        .or_else(|| named().next())
        .map_or_else(String::new, |name| credits::without_role(name))
}

/// The writers first, then the others, each without what they did and only once.
pub fn plain_authors(authors: &[String]) -> Vec<String> {
    let (others, writers): (Vec<&String>, Vec<&String>) =
        authors.iter().partition(|name| credits::is_role(name));
    let mut plain: Vec<String> = Vec::new();
    for name in writers.into_iter().chain(others) {
        let name = credits::without_role(name);
        if !name.is_empty()
            && !plain
                .iter()
                .any(|known| known.to_lowercase() == name.to_lowercase())
        {
            plain.push(name);
        }
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> Names {
        Names {
            author: "John Scalzi".into(),
            title: "Book 1: 2".into(),
            series: "The Dispatcher".into(),
            ..Names::default()
        }
    }

    #[test]
    fn makes_folders() {
        assert_eq!(
            render("{Author}/{Series}/{Title}", &names()),
            ["John Scalzi", "The Dispatcher", "Book 1 - 2"]
        );
        let alone = Names {
            series: String::new(),
            ..names()
        };
        assert_eq!(
            render("{Author}/{Series}/{Title}", &alone),
            ["John Scalzi", "Book 1 - 2"]
        );
        let same = Names {
            series: "BOOK 1: 2".into(),
            ..names()
        };
        assert_eq!(
            render("{Author}/{Series}/{Title}", &same),
            ["John Scalzi", "BOOK 1 - 2"]
        );
    }

    #[test]
    fn leaves_nothing_around_a_missing_word() {
        let names = Names {
            title: "Dune".into(),
            ..Names::default()
        };
        for (pattern, expected) in [
            ("{Series} {SeriesNumber} - {Title}", "Dune"),
            ("{Title} ({Year})", "Dune"),
            ("{Title} [{Series} - {SeriesNumber}]", "Dune"),
            ("{Title} - {Narrator} - {Title}", "Dune - Dune"),
            ("{Title}-{DiskNumber:00}-{ChapterNumber:00}", "Dune"),
        ] {
            assert_eq!(render(pattern, &names), [expected], "{pattern}");
        }
    }

    #[test]
    fn numbers_the_files() {
        let settings = Settings::default();
        let chapter = Names {
            disk: Some(1),
            chapter: Some(7),
            ..names()
        };
        assert_eq!(
            file(&settings, &chapter, ".mp3", 7, 9),
            PathBuf::from("Book 1 - 2-01-07.mp3")
        );
        assert_eq!(
            file(&settings, &names(), "m4b", 1, 1),
            PathBuf::from("Book 1 - 2.m4b")
        );
        let plain = Settings {
            multi_file_naming_pattern: "{Title}".into(),
            ..Settings::default()
        };
        assert_eq!(
            file(&plain, &names(), "mp3", 3, 9),
            PathBuf::from("Book 1 - 2 (3).mp3")
        );
        let one = Settings {
            folder_naming_pattern: String::new(),
            file_naming_pattern: "{Author}/{Title}/x".into(),
            ..Settings::default()
        };
        assert_eq!(
            folder(&one, &names()),
            PathBuf::from("John Scalzi/Book 1 - 2")
        );
        assert_eq!(file(&one, &names(), "mp3", 1, 1), PathBuf::from("x.mp3"));
    }

    #[test]
    fn makes_names_safe() {
        for (text, expected) in [
            ("Dune: Messiah", "Dune - Messiah"),
            ("Who? Me*", "Who_ Me"),
            ("ends with dots...", "ends with dots"),
            ("NUL.m4b", "NUL_.m4b"),
            ("com1", "com1_"),
            ("???", "Unknown"),
            ("Éclair", "Éclair"),
        ] {
            assert_eq!(safe(text), expected, "{text}");
        }
    }

    #[test]
    fn finds_who_wrote_it() {
        for (authors, expected) in [
            (&["Homer", "Samuel Butler - translator"][..], "Homer"),
            (
                &["Constance Garnett - translator", "Fyodor Dostoevsky"],
                "Fyodor Dostoevsky",
            ),
            (
                &["Edgar Rice Burroughs - editor", "Mark Twain - editor"],
                "Edgar Rice Burroughs",
            ),
            (&["O. Henry"], "O. Henry"),
            (&["Jane Doe (translated by)"], "Jane Doe"),
            (&[], ""),
        ] {
            let authors: Vec<String> = authors.iter().map(|name| (*name).to_owned()).collect();
            assert_eq!(first_author(&authors), expected);
        }
    }

    #[test]
    fn says_what_is_wrong_with_a_pattern() {
        assert_eq!(problem("{Author}/{Title} {Year}"), None);
        assert!(problem("{Writer}").is_some());
        assert!(problem("{Title").is_some());
    }

    #[test]
    fn makes_long_paths_shorter() {
        let path = PathBuf::from(format!(
            "/books/{}/{}.mp3",
            "a".repeat(200),
            "b".repeat(200)
        ));
        let short = shorten(&path, 259);
        assert!(short.to_string_lossy().len() <= 259);
        assert!(short.to_string_lossy().ends_with(".mp3"));
    }
}
