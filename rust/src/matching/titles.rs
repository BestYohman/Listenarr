//! The other ways to write a title, and what to search for.

use std::sync::LazyLock;

use regex::Regex;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

const MOST: usize = 48;

macro_rules! regex {
    ($pattern:expr) => {{
        static REGEX: LazyLock<Regex> = LazyLock::new(|| Regex::new($pattern).unwrap());
        &*REGEX
    }};
}

fn add(names: &mut Vec<String>, name: String) {
    if names.len() < MOST
        && !name.is_empty()
        && !names
            .iter()
            .any(|known| known.to_lowercase() == name.to_lowercase())
    {
        names.push(name);
    }
}

/// "A Quiet Harbor, Book 1" without its number, when that is its number in the series.
fn without_number<'a>(title: &'a str, mut numbers: impl Iterator<Item = &'a str>) -> &'a str {
    let Some(found) = regex!(r"(?i)(?:\s*,\s*|\s+\(|\s+)book\s+(\d{1,3})\)?\s*$").captures(title)
    else {
        return title;
    };
    let plain = |number: &str| number.trim().trim_start_matches('0').to_owned();
    if numbers.any(|number| plain(number) == plain(&found[1])) {
        &title[..found.get(0).unwrap().start()]
    } else {
        title
    }
}

fn other_and(title: &str) -> String {
    if title.contains('&') {
        title.replace(" & ", " and ")
    } else {
        regex!(r"(?i)\s+and\s+")
            .replace_all(title, " & ")
            .into_owned()
    }
}

fn without_short_dots(title: &str) -> String {
    regex!(r"(?i)\b(Mr|Mrs|Ms|Dr|St|Jr|Sr|Vol|No)\.")
        .replace_all(title, "$1")
        .into_owned()
}

fn without_accents(title: &str) -> String {
    title
        .nfd()
        .filter(|letter| !is_combining_mark(*letter))
        .nfc()
        .collect()
}

pub fn variants(titles: &[String], series: &[(String, String)]) -> Vec<String> {
    let mut names = titles.to_vec();
    for title in titles {
        let plain = regex!(r"(?i)\s*[\(\[]\s*unabridged(?:\s+edition)?\s*[\)\]]\s*$")
            .replace(title, "")
            .trim()
            .to_owned();
        add(&mut names, plain);
        add(
            &mut names,
            without_number(title, series.iter().map(|(_, number)| number.as_str())).to_owned(),
        );
        for (note, labels) in [
            (
                regex!(r"(?i)\s*[\(\[]\s*full[ -]cast(?:\s+audio)?(?:\s+edition)?\s*[\)\]]\s*$"),
                &[
                    "Full-Cast Edition",
                    "Full-Cast",
                    "Full-Cast Audio Edition",
                    "Full-Cast Audio",
                ][..],
            ),
            (
                regex!(r"(?i)\s*[\(\[]\s*dramati[sz]ed(?:\s+adaptation)?\s*[\)\]]\s*$"),
                &["Dramatized Adaptation", "Dramatised Adaptation"],
            ),
        ] {
            let Some(found) = note.find(title) else {
                continue;
            };
            let start = &title[..found.start()];
            for label in labels {
                add(&mut names, format!("{start} ({label})"));
                add(&mut names, format!("{start} [{label}]"));
            }
        }
    }
    for change in [
        other_and,
        |title: &str| title.replace(',', ""),
        without_short_dots,
        without_accents,
    ] {
        for name in names.clone() {
            add(&mut names, change(&name));
        }
    }
    names
}

const EDITIONS: [&str; 15] = [
    "unabridged",
    "abridged",
    "unabridged edition",
    "abridged edition",
    "dramatized",
    "dramatised",
    "dramatized adaptation",
    "dramatised adaptation",
    "audio drama",
    "full cast",
    "full-cast",
    "full cast edition",
    "full-cast edition",
    "full cast audio edition",
    "full-cast audio edition",
];

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A title without the notes that Audible puts behind it, which releases do not have.
fn query_title(title: &str) -> String {
    let plain =
        regex!(r"\s*[\(\[]([^\(\)\[\]]*)[\)\]]").replace_all(title, |found: &regex::Captures| {
            if EDITIONS.contains(&collapse(&found[1]).to_lowercase().as_str()) {
                " ".to_owned()
            } else {
                found[0].to_owned()
            }
        });
    let plain = collapse(&plain);
    let plain = plain.trim_matches([' ', ',', ';', ':', '-']);
    if plain.is_empty() {
        collapse(title)
    } else {
        plain.to_owned()
    }
}

fn query_title_in_series<'a>(title: &str, numbers: impl Iterator<Item = &'a str>) -> String {
    let title = query_title(title);
    let numbers: Vec<String> = numbers.map(str::to_owned).collect();
    without_number(&title, numbers.iter().map(String::as_str)).to_owned()
}

/// What to search for: the title and the first author.
pub fn query<'a>(
    title: &str,
    author: Option<&str>,
    numbers: impl Iterator<Item = &'a str>,
) -> String {
    let title = query_title_in_series(title, numbers);
    let author = author.map(str::trim).filter(|author| !author.is_empty());
    author
        .map_or_else(|| title.clone(), |author| format!("{title} {author}"))
        .trim()
        .to_owned()
}

/// For a second try: without the author, and without the words that are written in two ways.
pub fn query_title_only<'a>(title: &str, numbers: impl Iterator<Item = &'a str>) -> String {
    let title = query_title_in_series(title, numbers);
    let plain: Vec<&str> = title
        .split(' ')
        .filter(|word| {
            !word.contains(['\'', '\u{2019}']) && *word != "&" && !word.eq_ignore_ascii_case("and")
        })
        .collect();
    if plain.iter().filter(|word| word.chars().count() > 3).count() >= 2 {
        plain.join(" ")
    } else {
        title
    }
}

/// Indexers search for words, and trip over signs.
pub fn clean_query(query: &str) -> String {
    let plain: String = query
        .chars()
        .filter_map(|letter| match letter {
            '/' => Some(' '),
            letter if super::text::is_dash(letter) => Some(' '),
            letter if letter.is_control() || "*\\<>:?|^~`$#%&+={}[]'\"!()\u{2018}\u{2019}\u{201C}\u{201D}\u{200B}\u{200E}\u{200F}\u{FEFF}".contains(letter) => None,
            letter => Some(letter),
        })
        .collect();
    collapse(&plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_queries() {
        let none = std::iter::empty;
        assert_eq!(
            query("Dune (Unabridged)", Some("Frank Herbert"), none()),
            "Dune Frank Herbert"
        );
        assert_eq!(
            query("A Quiet Harbor, Book 2", None, ["2"].into_iter()),
            "A Quiet Harbor"
        );
        assert_eq!(
            query("A Quiet Harbor, Book 2", None, ["3"].into_iter()),
            "A Quiet Harbor, Book 2"
        );
        assert_eq!(
            query_title_only("Winter's Quiet Harbor and Lane", none()),
            "Quiet Harbor Lane"
        );
        assert_eq!(
            clean_query("Who's Afraid? Spider-Man: (2)"),
            "Whos Afraid Spider Man 2"
        );
    }

    #[test]
    fn writes_titles_in_other_ways() {
        let names = variants(
            &[
                "Dr. Jekyll and Mr. Hyde".to_owned(),
                "Dune [Full Cast]".to_owned(),
            ],
            &[],
        );
        for expected in [
            "Dr Jekyll and Mr Hyde",
            "Dr. Jekyll & Mr. Hyde",
            "Dune (Full-Cast Edition)",
        ] {
            assert!(
                names.iter().any(|name| name == expected),
                "{expected} is not in {names:?}"
            );
        }
    }
}
