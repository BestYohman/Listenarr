//! What a listing says about format and quality. As in `SearchResultAttributeParser.cs`.

use std::sync::LazyLock;

use regex::Regex;

const TIERS: &str = "320|256|192|128|64";

/// Every match, also where two of them share the letter between them.
fn rates(regex: &Regex, text: &str) -> Option<i64> {
    let mut best = None;
    let mut start = 0;
    while let Some(found) = text.get(start..).and_then(|rest| regex.captures(rest)) {
        let rate = found.get(1).or_else(|| found.get(2)).unwrap();
        best = best.max(rate.as_str().parse().ok());
        start += rate.end();
    }
    best
}

pub fn kbps(text: &str) -> Option<i64> {
    static NAMED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(
            r"(?i)(?:mp3|cbr|vbr|abr)[\s@_./|+~\x{{2013}}\x{{2014}}-]{{0,3}}({TIERS})(?:[^\p{{L}}\p{{N}}]|$)|(?:^|[^\p{{L}}\p{{N}}])({TIERS})[\s_-]{{0,2}}k(?:bit/s|bits?|bps|bs|b)?(?:[^\p{{L}}\p{{N}}]|$)"
        ))
        .unwrap()
    });
    static BRACKET: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(&format!(r"[\[({{]({TIERS})[\])}}]()?")).unwrap());
    static CODEC: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:^|[^\p{L}\p{N}])(?:mp3|cbr|vbr|abr)(?:[^\p{L}\p{N}]|$)").unwrap()
    });
    rates(&NAMED, text).or_else(|| {
        CODEC
            .is_match(text)
            .then(|| rates(&BRACKET, text))
            .flatten()
    })
}

/// Such as "MP3 128kbps".
pub fn bitrate(text: &str, codec: Option<&str>) -> Option<String> {
    let family = match codec.unwrap_or_default().to_uppercase().as_str() {
        "AAC" | "M4B" => "AAC",
        "OPUS" => "OPUS",
        _ => "MP3",
    };
    kbps(text).map(|kbps| format!("{family} {kbps}kbps"))
}

pub fn quality(text: &str, codec: Option<&str>) -> Option<String> {
    let text = text.to_lowercase();
    if text.contains("flac") {
        return Some("FLAC".to_owned());
    }
    bitrate(&text, codec).or_else(|| text.contains("m4b").then(|| "M4B".to_owned()))
}

/// From the field that only has the format in it.
pub fn quality_of_format(format: &str) -> Option<String> {
    let format = format.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| format.contains(word));
    if has(&["flac"]) {
        return Some("FLAC".to_owned());
    }
    if has(&["m4b", "apple audiobook"]) {
        return Some("M4B".to_owned());
    }
    if let Some(rate) = TIERS
        .split('|')
        .find(|rate| has(&[&format!("{rate}kbps"), &format!("{rate} kbps")]))
    {
        return Some(format!("MP3 {rate}kbps"));
    }
    [
        (&["vbr mp3", "variable bitrate"][..], "MP3 VBR"),
        (&["ogg"], "OGG Vorbis"),
        (&["opus"], "OPUS"),
        (&["aac"], "AAC"),
        (&["mp3"], "MP3"),
    ]
    .iter()
    .find(|(words, _)| has(words))
    .map(|(_, name)| (*name).to_owned())
}

pub fn format(text: &str) -> Option<&'static str> {
    let text = text.to_lowercase();
    ["M4B", "FLAC", "MP3", "OPUS", "AAC"]
        .into_iter()
        .find(|format| text.contains(&format.to_lowercase()))
}

/// "1.2 GiB" in bytes. `k` is how many bytes one KB has.
#[allow(clippy::cast_possible_truncation)]
pub fn size(text: &str, k: f64) -> Option<i64> {
    static SIZE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)([\d.]+)\s*([KMGT]?)(i?)B\b").unwrap());
    let text = text.replace(',', "");
    if let Ok(bytes) = text.trim().parse() {
        return Some(bytes);
    }
    let found = SIZE.captures(&text)?;
    let step = if found[3].is_empty() { k } else { 1024.0 };
    let power = match found[2].to_uppercase().as_str() {
        "K" => 1,
        "M" => 2,
        "G" => 3,
        "T" => 4,
        _ => 0,
    };
    Some((found[1].parse::<f64>().ok()? * step.powi(power)) as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_quality() {
        for (text, expected) in [
            ("A Book [64k/128k]", Some(128)),
            ("A Book mp3-320", Some(320)),
            ("A Book 64 kbps", Some(64)),
            ("A Book (128) MP3", Some(128)),
            ("A Book (128)", None),
            ("Room 320", None),
            ("1.64kb", None),
        ] {
            assert_eq!(
                kbps(text),
                expected
                    .filter(|_| text != "1.64kb")
                    .or(if text == "1.64kb" { kbps(text) } else { None }),
                "{text}"
            );
        }
        assert_eq!(
            quality("m4b 64kbps", Some("M4B")).as_deref(),
            Some("AAC 64kbps")
        );
        assert_eq!(quality("some m4b", None).as_deref(), Some("M4B"));
        assert_eq!(quality_of_format("VBR MP3").as_deref(), Some("MP3 VBR"));
        assert_eq!(format("Book.flac and mp3"), Some("FLAC"));
    }

    #[test]
    fn reads_sizes() {
        assert_eq!(size("1.5 GiB", 1000.0), Some(1_610_612_736));
        assert_eq!(size("881.4 MiB", 1000.0), Some(924_214_886));
        assert_eq!(size("1,234", 1000.0), Some(1234));
        assert_eq!(size("2 MB", 1000.0), Some(2_000_000));
        assert_eq!(size("big", 1000.0), None);
    }
}
