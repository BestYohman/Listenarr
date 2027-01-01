//! What the name of a folder says about the book in it. As in `WatchedFolderName.cs`.

use std::{path::Path, sync::LazyLock};

use regex::Regex;

macro_rules! regex {
    ($pattern:expr) => {{
        static REGEX: LazyLock<Regex> = LazyLock::new(|| Regex::new($pattern).unwrap());
        &*REGEX
    }};
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    pub author: String,
    pub title: String,
    pub series: Option<String>,
}

/// What is known of a book that a name is compared with.
pub struct Known<'a> {
    pub title: &'a str,
    pub subtitle: Option<&'a str>,
    pub authors: &'a [String],
    pub number: Option<&'a str>,
}

pub fn letters(text: &str) -> String {
    text.chars()
        .filter(|letter| letter.is_alphanumeric())
        .flat_map(char::to_uppercase)
        .collect()
}

/// Every way to read "Author - Series 2 - Title (2020)" and the like, the likeliest first.
pub fn readings(name: &str) -> Vec<Reading> {
    let mark = regex!(
        r"(?i)\s*(?:[(\[](?:(?:19|20)\d{2}|unabridged|audiobook|mp3|m4b|\d+\s*kbps|[^()\[\]]*~[^()\[\]]*)[)\]]|\bunabridged)\s*$"
    );
    let mut text = name.replace(" ~ ", " - ");
    loop {
        let shorter = mark.replace(&text, "").into_owned();
        if shorter == text {
            break;
        }
        text = shorter;
    }
    let parts: Vec<&str> = text
        .split(" - ")
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    let last = parts
        .last()
        .map(|last| {
            regex!(r"^[A-Z]{1,4}\d{1,3}\s+")
                .replace(last, "")
                .into_owned()
        })
        .unwrap_or_default();
    let reading = |author: &str, title: String, series: Option<String>| Reading {
        author: author.to_owned(),
        title,
        series,
    };
    match parts[..] {
        [only] => regex!(r"(?i)^(.+)\s+by\s+(\S.*)$")
            .captures(only)
            .map(|found| reading(&found[2], found[1].to_owned(), None))
            .into_iter()
            .collect(),
        [first, second] => vec![
            reading(first, last, None),
            reading(second, first.to_owned(), None),
        ],
        [first, second, third] => vec![
            reading(first, last, Some(second.to_owned())),
            reading(first, format!("{second} {third}"), None),
        ],
        [first, second, third, _] => vec![reading(first, last, Some(format!("{second} {third}")))],
        _ => Vec::new(),
    }
}

/// First and last name, for "J. R. Writer" and "J.R. Writer Jr".
fn first_and_last(name: &str) -> Option<(String, String)> {
    let words: Vec<String> = name
        .split([' ', '.', ','])
        .map(letters)
        .filter(|word| !word.is_empty() && !matches!(word.as_str(), "JR" | "SR" | "PHD" | "MD"))
        .collect();
    (words.len() > 1 && words[0].chars().count() > 1)
        .then(|| (words[0].clone(), words[words.len() - 1].clone()))
}

fn is_author(name: &str, authors: &[String]) -> bool {
    let between = regex!(r"(?i)\s*[,;&]\s*|\s+and\s+");
    std::iter::once(name)
        .chain(between.split(name))
        .any(|written| {
            authors.iter().any(|author| {
                let known = letters(written);
                !known.is_empty() && known == letters(author)
                    || first_and_last(written)
                        .is_some_and(|person| Some(person) == first_and_last(author))
            })
        })
}

fn is_another_place(series: &str, expected: Option<&str>) -> bool {
    let found = regex!(r"(\d+(?:\.\d+)?)\D*$")
        .captures(series)
        .and_then(|found| found[1].parse::<f64>().ok());
    let expected = expected.and_then(|expected| expected.trim().parse::<f64>().ok());
    matches!((found, expected), (Some(found), Some(expected)) if (found - expected).abs() > f64::EPSILON)
}

/// The name says this author and exactly this title, and no other place in a series.
pub fn is_exactly(name: &str, book: &Known) -> bool {
    let mut titles = vec![
        letters(book.title),
        letters(&format!(
            "{} {}",
            book.title,
            book.subtitle.unwrap_or_default()
        )),
    ];
    if let Some((title, rest)) = book
        .title
        .split_once(':')
        .filter(|(title, _)| !title.is_empty())
        && regex!(r"(?i)\bbook\s+\d").is_match(rest)
    {
        titles.push(letters(title));
    }
    readings(name).iter().any(|reading| {
        let title = letters(&reading.title);
        !title.is_empty()
            && titles.contains(&title)
            && is_author(&reading.author, book.authors)
            && reading
                .series
                .as_deref()
                .is_none_or(|series| !is_another_place(series, book.number))
    })
}

/// What the names of all files start with.
pub fn shared_by(files: &[impl AsRef<Path>]) -> Option<String> {
    let names: Vec<Vec<char>> = files
        .iter()
        .filter_map(|file| {
            Some(
                file.as_ref()
                    .file_stem()?
                    .to_string_lossy()
                    .chars()
                    .collect(),
            )
        })
        .collect();
    let first = names.first().filter(|_| names.len() > 1)?;
    let shared: String = (0..first.len())
        .take_while(|place| {
            names
                .iter()
                .all(|name| name.get(*place) == first.get(*place))
        })
        .map(|place| first[place])
        .collect();
    let number =
        regex!(r"(?i)[\s._,(\[#-]*(?:\b(?:cd|dis[ck]|part|pt|chapter|track)[\s._-]*)?\d*$");
    let text = number.replace(&shared, "").trim().to_owned();
    (text.chars().filter(|letter| letter.is_alphabetic()).count() >= 4).then_some(text)
}

/// "Author (2020) Title" in the form that releases have.
pub fn as_release(name: &str) -> String {
    let text = name.replace('_', " ").trim().to_owned();
    let found =
        regex!(r"^([^()\[\]]{2,120}?)\s*\(((?:19|20)\d{2})\)[\s-]*([^\s-].*)$").captures(&text);
    match found.filter(|found| !found[1].contains(" - ")) {
        Some(found) => format!("{} - {} ({})", found[1].trim(), found[3].trim(), &found[2]),
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_names() {
        let authors = ["Jo Q. Inkwell".to_owned()];
        let book = Known {
            title: "The Lamp Keeper",
            subtitle: None,
            authors: &authors,
            number: Some("2"),
        };
        for (name, expected) in [
            ("Jo Q. Inkwell - The Lamp Keeper", true),
            ("The Lamp Keeper - Jo Inkwell (2020) [MP3]", true),
            ("The Lamp Keeper by Jo Inkwell", true),
            ("Jo Inkwell - Lamps 02 - The Lamp Keeper unabridged", true),
            ("Jo Inkwell - Lamps 03 - The Lamp Keeper", false),
            ("Jo Inkwell - Lamps 2 - AB12 The Lamp Keeper", true),
            ("Ann Other - The Lamp Keeper", false),
            ("Jo Inkwell - The Lamp Keeper Returns", false),
            ("The Lamp Keeper", false),
        ] {
            assert_eq!(is_exactly(name, &book), expected, "{name}");
        }
        assert_eq!(
            shared_by(&["A Book - part 01.mp3", "A Book - part 02.mp3"]).as_deref(),
            Some("A Book")
        );
        assert_eq!(shared_by(&["01.mp3", "02.mp3"]), None);
        assert_eq!(
            as_release("Jo Inkwell (2020) The Lamp Keeper"),
            "Jo Inkwell - The Lamp Keeper (2020)"
        );
        assert_eq!(as_release("the_lamp_keeper"), "the lamp keeper");
    }
}
