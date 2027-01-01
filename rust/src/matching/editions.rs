//! Abridged, full cast and the like. As in `EditionCompatibilityPolicy.cs`.

use std::sync::LazyLock;

use regex::Regex;

use super::{release::is_technical, text::presentation};

static MARK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:unabridged|unabr|abridged|adapted|adaptation|dramatized|dramatised|retold|retelling|modernized|modernised|simplified|full[ -]cast)\b",
    )
    .unwrap()
});

/// From what is in brackets in a title.
pub fn in_title(title: &str) -> Vec<String> {
    static BRACKET: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[\[(]([^\[\]()]{1,256})[\])]").unwrap());
    BRACKET
        .captures_iter(title)
        .flat_map(|found| in_text(&found[1], false))
        .collect()
}

pub fn in_text(text: &str, technical: bool) -> Vec<String> {
    static CAST: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^full cast(?: audio)?(?: edition)?$").unwrap());
    let plain = presentation(text.trim().trim_matches(['(', ')', '[', ']']).trim());
    let plain = plain.trim_end_matches(['.', ':']).to_lowercase();
    let plain = ["a ", "an ", "the "]
        .iter()
        .find_map(|article| plain.strip_prefix(article))
        .unwrap_or(&plain);
    if matches!(plain, "graphicaudio" | "graphic audio") {
        return vec!["dramatized adaptation".to_owned()];
    }
    if CAST.is_match(plain) {
        return vec!["full cast".to_owned()];
    }
    let marks: Vec<&str> = MARK.find_iter(plain).map(|mark| mark.as_str()).collect();
    let is_length = marks
        .iter()
        .all(|mark| matches!(*mark, "unabridged" | "unabr" | "abridged"));
    let Some(first) = MARK.find(plain) else {
        return Vec::new();
    };
    if is_length && !is_technical(plain) || !technical && first.start() > 0 {
        return Vec::new();
    }
    if is_length {
        let mut all: Vec<String> = marks
            .iter()
            .map(|mark| if *mark == "unabr" { "unabridged" } else { mark }.to_owned())
            .collect();
        all.sort();
        all.dedup();
        return all;
    }
    vec![
        plain
            .replace("dramatised", "dramatized")
            .replace("modernised", "modernized"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_editions() {
        assert_eq!(in_text("Unabridged", false), ["unabridged"]);
        assert_eq!(
            in_text("A Dramatised Adaptation", false),
            ["dramatized adaptation"]
        );
        assert_eq!(
            in_text("The story of an abridged life", false),
            Vec::<String>::new()
        );
        assert_eq!(in_title("Dune (Full-Cast Edition)"), ["full cast"]);
    }
}
