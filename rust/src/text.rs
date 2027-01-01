//! Words for people.

use std::sync::LazyLock;

use regex::Regex;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// For sorting: upper and lower case are the same, and so are letters with and without accents.
pub fn sort_key(text: &str) -> String {
    text.nfd()
        .filter(|letter| !is_combining_mark(*letter))
        .flat_map(char::to_lowercase)
        .collect()
}

/// A title without the article in front, as Sonarr sorts.
pub fn title_key(title: &str) -> String {
    let key = sort_key(title);
    for article in ["the ", "a ", "an "] {
        if let Some(rest) = key.strip_prefix(article) {
            return rest.to_owned();
        }
    }
    key
}

/// Letters without their accents.
pub fn without_marks(text: &str) -> String {
    use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};
    text.nfd()
        .filter(|letter| !is_combining_mark(*letter))
        .nfc()
        .collect()
}

pub fn size(bytes: i64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    #[allow(clippy::cast_precision_loss)]
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        let size = format!("{size:.2}");
        format!(
            "{} {}",
            size.trim_end_matches('0').trim_end_matches('.'),
            UNITS[unit]
        )
    }
}

pub fn minutes(minutes: i64) -> String {
    match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("{minutes}m"),
        (hours, 0) => format!("{hours}h"),
        (hours, minutes) => format!("{hours}h {minutes}m"),
    }
}

pub fn count(number: usize, one: &str, many: &str) -> String {
    format!("{number} {}", if number == 1 { one } else { many })
}

/// `&amp;` and the like as the signs they stand for.
pub fn decode(text: &str) -> String {
    html_escape::decode_html_entities(text).into_owned()
}

/// The descriptions come from Audible with its own markup. Only the words are kept.
pub fn paragraphs(html: &str) -> Vec<String> {
    static BREAK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)</p>|<br\s*/?>|</li>|</div>|\n").unwrap());
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*>").unwrap());
    BREAK
        .split(html)
        .map(|part| {
            decode(&TAG.replace_all(part, ""))
                .replace('\u{A0}', " ")
                .trim()
                .to_owned()
        })
        .filter(|part| !part.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_as_people_do() {
        let mut titles = ["Zed", "éclair", "Ebb", "the Apple", "A Bear", "Empty"];
        titles.sort_by_key(|title| title_key(title));
        assert_eq!(
            titles,
            ["the Apple", "A Bear", "Ebb", "éclair", "Empty", "Zed"]
        );
    }

    #[test]
    fn writes_sizes_and_times() {
        assert_eq!(size(900), "900 B");
        assert_eq!(size(1_572_864), "1.5 MB");
        assert_eq!(size(302_000_000_000), "281.26 GB");
        assert_eq!(minutes(45), "45m");
        assert_eq!(minutes(600), "10h");
        assert_eq!(minutes(601), "10h 1m");
    }

    #[test]
    fn keeps_only_the_words_of_a_description() {
        assert_eq!(
            paragraphs("<p>One <b>bold</b> &amp; two</p><p></p>Three<br/><script>x</script>"),
            ["One bold & two", "Three", "x"]
        );
    }
}
