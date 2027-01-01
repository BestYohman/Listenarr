//! Languages by every name that releases use. As in `SearchResultAttributeParser.cs`.

use std::sync::LazyLock;

use regex::Regex;

/// The first is what it is called. After the bar are codes that are words too, so they only count in brackets.
const NAMES: [&str; 20] = [
    "English ENG EN",
    "Danish DK Dansk | DA DAN",
    "Dutch DUT NLD NL Nederlands",
    "German GER DEU DE Deutsch",
    "French FRE FRA FR Francais Français",
    "Spanish SPA ES Espanol Español Castellano",
    "Italian ITA Italiano | IT",
    "Swedish SWE SV Svenska | SE",
    "Norwegian NB Norsk | NO NOR",
    "Finnish FIN FI Suomi",
    "Portuguese POR Portugues Português | PT",
    "Polish POL PL Polski",
    "Russian RUS RU",
    "Japanese JPN JA JP",
    "Chinese CHI ZHO ZH Mandarin",
    "Czech CES CZE CS CZ",
    "Hungarian HUN HU Magyar",
    "Turkish TUR TR",
    "Greek ELL GRE | EL",
    "Korean KOR KO",
];
const MORE: [&str; 1] = ["Icelandic ISL"];

fn all() -> impl Iterator<Item = (&'static str, &'static str, bool)> {
    NAMES.iter().chain(&MORE).flat_map(|line| {
        let name = line.split(' ').next().unwrap_or_default();
        let mut is_word = false;
        line.split(' ').filter_map(move |code| {
            if code == "|" {
                is_word = true;
                return None;
            }
            Some((code, name, is_word))
        })
    })
}

pub fn from_code(code: &str) -> Option<&'static str> {
    let code = code.trim().to_lowercase();
    all()
        .find(|(known, ..)| known.to_lowercase() == code)
        .map(|(_, name, _)| name)
}

fn pattern(with_words: bool) -> String {
    let mut codes: Vec<&str> = all()
        .filter(|(.., is_word)| with_words || !is_word)
        .map(|(code, ..)| code)
        .collect();
    codes.sort_by_key(|code| std::cmp::Reverse(code.chars().count()));
    codes.join("|")
}

/// The language that a release name says it is in.
pub fn in_text(text: &str) -> Option<&'static str> {
    static BRACKET: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(&format!(r"(?i)[\[\(]\s*({})\b", pattern(true))).unwrap());
    static TAG: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(
            r"(?i)[-._]({})[-._](?:19|20)\d{{2}}(?:\b|[-._ ])",
            pattern(true)
        ))
        .unwrap()
    });
    static WORD: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(&format!(r"(?i)\b({})\b", pattern(false))).unwrap());
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let found = |regex: &Regex| regex.captures(&text).map(|found| found[1].to_owned());
    if let Some(code) = found(&BRACKET).or_else(|| found(&TAG)) {
        return from_code(&code);
    }
    // "de" and "no" are words of other languages, so short codes must be in capitals.
    WORD.captures_iter(&text)
        .map(|found| found[1].to_owned())
        .find(|code| {
            code.chars().count() > 3
                || *code == code.to_uppercase()
                || code.eq_ignore_ascii_case("eng")
        })
        .and_then(|code| from_code(&code))
}

/// "en-US", "eng" and "English" as one word. Nothing when it says nothing.
pub fn normal(language: &str) -> Option<String> {
    let language = language.trim();
    if language.is_empty()
        || ["unknown", "unspecified", "und", "mul", "any", "all"]
            .iter()
            .any(|word| language.eq_ignore_ascii_case(word))
    {
        return None;
    }
    let first = language.split(['-', '_']).next().unwrap_or(language);
    let first = if matches!(first.len(), 2 | 3) {
        first
    } else {
        language
    };
    Some(
        from_code(language)
            .or_else(|| from_code(first))
            .map_or_else(|| language.to_lowercase(), str::to_lowercase),
    )
}

pub fn is_same(one: &str, other: &str) -> bool {
    one.trim().eq_ignore_ascii_case(other.trim())
        || normal(one).is_some_and(|one| normal(other) == Some(one))
}

pub fn several(languages: &str) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for language in languages
        .split([';', ',', '/', '|', '+'])
        .filter_map(normal)
    {
        if !all.contains(&language) {
            all.push(language);
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_languages() {
        for (text, expected) in [
            ("Dune [DE] MP3", Some("German")),
            ("Der Hobbit German Audiobook", Some("German")),
            ("Casa de Papel", None),
            ("Some.Book-WEB-SE-2019-Group", Some("Swedish")),
            ("The English Patient", Some("English")),
            ("No Country", None),
        ] {
            assert_eq!(in_text(text), expected, "{text}");
        }
        assert_eq!(normal("en-US").as_deref(), Some("english"));
        assert_eq!(normal("Klingon").as_deref(), Some("klingon"));
        assert_eq!(normal("unknown"), None);
    }
}
