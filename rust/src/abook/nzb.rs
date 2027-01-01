//! Lists of the parts of a post on Usenet.

use std::{io::Read, sync::LazyLock};

use regex::Regex;
use roxmltree::Node;

use crate::search::torznab;

macro_rules! regex {
    ($pattern:expr) => {{
        static REGEX: LazyLock<Regex> = LazyLock::new(|| Regex::new($pattern).unwrap());
        &*REGEX
    }};
}

pub struct Nzb {
    pub text: String,
    subjects: Vec<String>,
    parts: u64,
    expected_parts: u64,
    size: i64,
    has_content: bool,
    /// How much of it is still there, from 0 to 1.
    pub completeness: f64,
}

pub fn letters(text: &str) -> String {
    text.chars()
        .filter(|letter| letter.is_alphanumeric())
        .flat_map(char::to_uppercase)
        .collect()
}

fn named<'a>(node: Node<'a, 'a>, name: &'static str) -> impl Iterator<Item = Node<'a, 'a>> {
    node.descendants()
        .filter(move |node| node.tag_name().name() == name)
}

fn number(text: Option<&str>) -> u64 {
    text.and_then(|text| text.trim().parse().ok()).unwrap_or(0)
}

impl Nzb {
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_wrap)]
    pub fn read(bytes: &[u8]) -> Option<Self> {
        let text = if bytes.starts_with(&[0x1F, 0x8B]) {
            let mut text = String::new();
            flate2::read::GzDecoder::new(bytes)
                .take(256 << 20)
                .read_to_string(&mut text)
                .ok()?;
            text
        } else {
            String::from_utf8_lossy(bytes).into_owned()
        };
        let text = text.trim_start_matches('\u{FEFF}').trim_start().to_owned();
        let document = torznab::open(&text)?;
        let root = document.root_element();
        if root.tag_name().name() != "nzb" {
            return None;
        }
        let (mut parts, mut expected, mut size, mut has_content) = (0, 0, 0, false);
        let mut subjects = Vec::new();
        for file in root
            .children()
            .filter(|node| node.tag_name().name() == "file")
        {
            let subject = file.attribute("subject").unwrap_or_default().to_owned();
            let own = named(file, "segment").count() as u64;
            size += named(file, "segment")
                .map(|segment| number(segment.attribute("bytes")))
                .sum::<u64>();
            parts += own;
            let said = regex!(r"\([0-9]+/([0-9]{1,7})\)")
                .captures_iter(&subject)
                .last()
                .map_or(0, |found| number(Some(&found[1])));
            expected += own.max(said);
            has_content |= !regex!(r"(?i)\.(?:par2|nfo|sfv|nzb|srr|srs|jpe?g|png|txt|url)\b")
                .is_match(&subject);
            subjects.push(subject);
        }
        let mut numbers: Vec<(u64, u64)> = subjects
            .iter()
            .filter_map(|subject| regex!(r"\[([0-9]{1,5})/([0-9]{1,5})\]").captures(subject))
            .map(|found| (number(Some(&found[1])), number(Some(&found[2]))))
            .collect();
        let most = numbers.iter().map(|(_, count)| *count).max().unwrap_or(0);
        numbers.sort_unstable();
        numbers.dedup_by_key(|(number, _)| *number);
        let files = if most > 0 {
            (numbers.len() as f64 / most as f64).min(1.0)
        } else {
            1.0
        };
        let completeness = if expected > 0 {
            files * parts as f64 / expected as f64
        } else {
            0.0
        };
        Some(Self {
            text,
            subjects,
            parts,
            expected_parts: expected,
            size: size as i64,
            has_content,
            completeness,
        })
    }

    /// Why these are not the files that were looked for.
    #[allow(clippy::cast_precision_loss)]
    pub fn problem(&self, words: &str, expected_size: i64) -> Option<String> {
        let wanted = letters(words);
        if wanted.is_empty()
            || !self
                .subjects
                .iter()
                .any(|subject| letters(subject).contains(&wanted))
        {
            return Some("other files".to_owned());
        }
        if self.parts == 0 || !self.has_content {
            return Some("no book files".to_owned());
        }
        if (self.parts as f64) < self.expected_parts as f64 * 0.9 {
            return Some(format!(
                "only {}% of the parts are left",
                100 * self.parts / self.expected_parts
            ));
        }
        ((self.size as f64) < expected_size as f64 * 0.7).then(|| {
            format!(
                "{} MB, where {} MB was expected",
                self.size >> 20,
                expected_size >> 20
            )
        })
    }

    /// Download programs read the password from the list itself.
    pub fn with_password(&self, password: &str) -> String {
        let meta = format!(
            "<meta type=\"password\">{}</meta>",
            html_escape::encode_text(password)
        );
        let head = regex!(r"(?i)<head(\s[^>]*)?>");
        if let Some(found) = head
            .find(&self.text)
            .filter(|found| !found.as_str().ends_with("/>"))
        {
            return format!(
                "{}{meta}{}",
                &self.text[..found.end()],
                &self.text[found.end()..]
            );
        }
        let root = regex!(r"(?i)<nzb(\s[^>]*)?>");
        match root.find(&self.text) {
            Some(found) => format!(
                "{}<head>{meta}</head>{}",
                &self.text[..found.end()],
                &self.text[found.end()..]
            ),
            None => self.text.clone(),
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A list with `parts` of the 100 parts that its file has.
    pub fn nzb(subject: &str, parts: usize, mb: usize) -> String {
        let segment = format!(
            "<segment bytes=\"{}\" number=\"1\">x@y</segment>",
            (mb << 20).div_ceil(parts)
        );
        format!(
            r#"<?xml version="1.0"?><!DOCTYPE nzb PUBLIC "-//newzBin//DTD NZB 1.1//EN" "http://www.newzbin.com/DTD/nzb/nzb-1.1.dtd">
            <nzb xmlns="http://www.newzbin.com/DTD/2003/nzb"><file subject="[1/1] - &quot;{subject}.rar&quot; yEnc (1/100)">
            <groups><group>a.b</group></groups><segments>{}</segments></file></nzb>"#,
            segment.repeat(parts)
        )
    }

    #[test]
    fn checks_the_files() {
        let good = Nzb::read(nzb("Made-Up Name 42", 100, 300).as_bytes()).unwrap();
        assert_eq!(good.problem("made up name 42", 310 << 20), None);
        assert_eq!(good.problem("another", 0).as_deref(), Some("other files"));
        assert_eq!(
            good.problem("made up name 42", 900 << 20).as_deref(),
            Some("300 MB, where 900 MB was expected")
        );
        let half = Nzb::read(nzb("Name", 50, 300).as_bytes()).unwrap();
        assert_eq!(
            half.problem("Name", 0).as_deref(),
            Some("only 50% of the parts are left")
        );
        assert!(Nzb::read(b"<html/>").is_none());
        let locked = good.with_password("a<b&c");
        assert!(
            locked.contains("<head><meta type=\"password\">a&lt;b&amp;c</meta></head><file"),
            "{locked}"
        );
        assert!(
            Nzb::read(locked.as_bytes())
                .unwrap()
                .problem("Made-Up Name 42", 0)
                .is_none()
        );
    }
}
