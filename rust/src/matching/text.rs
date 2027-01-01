//! Names and titles as they are compared. As in `IdentityText.cs` and `ReleaseTextView.cs`.

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// Every kind of dash, which people use for the same thing.
pub const DASHES: &str = "-\u{2010}\u{2011}\u{2012}\u{2013}\u{2014}\u{2015}\u{2212}";

pub fn is_dash(letter: char) -> bool {
    DASHES.contains(letter)
}

pub fn is_separator(letter: char) -> bool {
    "[]{}();:,&/".contains(letter) || is_dash(letter)
}

pub fn is_bracket(letter: char) -> bool {
    "[]{}()".contains(letter)
}

fn plain(letter: char) -> char {
    match letter {
        '\u{2018}' | '\u{2019}' | '\u{02BC}' => '\'',
        '\u{FF1A}' => ':',
        '\u{FF0C}' => ',',
        '\u{FF1B}' => ';',
        '\u{FF08}' => '(',
        '\u{FF09}' => ')',
        '\u{FF3B}' => '[',
        '\u{FF3D}' => ']',
        other => other,
    }
}

/// With one space where there were several, and one kind of quote.
pub fn canonical(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for letter in text.nfc() {
        if letter.is_whitespace() {
            space = !out.is_empty();
            continue;
        }
        if space {
            out.push(' ');
        }
        space = false;
        out.push(plain(letter));
    }
    out
}

/// Without the signs that release names leave out.
pub fn presentation(text: &str) -> String {
    canonical(text).replace('\'', "").replace('-', " ")
}

pub fn same(a: &str, b: &str) -> bool {
    canonical(a).to_lowercase() == canonical(b).to_lowercase()
}

fn is_initial(word: &str) -> bool {
    let mut has_letter = false;
    for letter in word.chars() {
        if letter.is_alphabetic() {
            if has_letter {
                return false;
            }
            has_letter = true;
        } else if letter == '.' && has_letter {
            has_letter = false;
        } else if !has_letter || !is_combining_mark(letter) {
            return false;
        }
    }
    has_letter || word.ends_with('.')
}

/// "J. R. R. Tolkien" and "J.R.R. Tolkien" are the same person.
fn person_key(name: &str, join_initials: bool) -> String {
    let text = canonical(name);
    if !join_initials {
        return canonical(&text.replace('.', ""));
    }
    let mut out = String::new();
    let mut after_initial = false;
    for word in text.split(' ') {
        let letters = word.replace('.', "");
        if letters.is_empty() {
            continue;
        }
        let initial = is_initial(word);
        if !out.is_empty() && !(after_initial && initial) {
            out.push(' ');
        }
        out.push_str(&letters);
        after_initial = initial;
    }
    out
}

pub fn same_person(a: &str, b: &str) -> bool {
    same(&person_key(a, false), &person_key(b, false))
        || same(&person_key(a, true), &person_key(b, true))
}

pub fn is_name(name: &str) -> bool {
    !name.is_empty()
        && !name.eq_ignore_ascii_case("unknown author")
        && !name.eq_ignore_ascii_case("unknown")
}

fn is_word_part(letter: char) -> bool {
    letter.is_alphanumeric() || is_combining_mark(letter)
}

/// A dot that stands for a space, as in `The.Quiet.Harbor`, and not one in a number.
fn is_scene_dot(text: &[char], at: usize) -> bool {
    text[at] == '.'
        && at > 0
        && at + 1 < text.len()
        && (is_word_part(text[at - 1]) || matches!(text[at - 1], ',' | '&'))
        && (is_word_part(text[at + 1]) || text[at + 1] == '&')
        && !(text[at - 1].is_ascii_digit() && text[at + 1].is_ascii_digit())
}

pub fn is_scene(release: &str) -> bool {
    let text: Vec<char> = release.chars().collect();
    (1..text.len().saturating_sub(1))
        .filter(|at| is_scene_dot(&text, *at))
        .nth(1)
        .is_some()
}

pub fn scene_words(text: &str) -> String {
    let text: Vec<char> = presentation(text).chars().collect();
    let spaced: String = text
        .iter()
        .enumerate()
        .map(|(at, letter)| {
            if is_scene_dot(&text, at) {
                ' '
            } else {
                *letter
            }
        })
        .collect();
    canonical(&spaced)
}

/// A release name made comparable, which still knows where each letter was.
pub struct View {
    pub original: Vec<char>,
    pub text: Vec<char>,
    starts: Vec<usize>,
    ends: Vec<usize>,
    pub is_scene: bool,
}

impl View {
    pub fn new(release: &str, presentation: bool, scene: bool) -> Self {
        let original: Vec<char> = release.chars().collect();
        let (mut text, mut starts, mut ends) = (Vec::new(), Vec::new(), Vec::new());
        let mut space: Option<(usize, usize)> = None;
        let mut at = 0;
        while at < original.len() {
            let start = at;
            at += 1;
            while at < original.len() && is_combining_mark(original[at]) {
                at += 1;
            }
            let element: String = original[start..at].iter().collect();
            let mut value = if element.trim().is_empty() {
                " ".to_owned()
            } else {
                canonical(&element)
            };
            if presentation {
                value = value.replace('\'', "").replace('-', " ");
            }
            if scene && value == "." && is_scene_dot(&original, start) {
                value = " ".to_owned();
            }
            for letter in value.chars() {
                if letter.is_whitespace() {
                    space = Some((space.map_or(start, |(start, _)| start), at));
                    continue;
                }
                if let Some((start, end)) = space.take()
                    && !text.is_empty()
                {
                    text.push(' ');
                    starts.push(start);
                    ends.push(end);
                }
                text.push(letter);
                starts.push(start);
                ends.push(at);
            }
        }
        Self {
            original,
            text,
            starts,
            ends,
            is_scene: scene,
        }
    }

    pub fn part(&self, start: usize, end: usize) -> String {
        self.text[start..end].iter().collect()
    }

    /// Where a part is in the original.
    pub fn raw(&self, start: usize, end: usize) -> (usize, usize) {
        (self.starts[start], self.ends[end - 1])
    }

    pub fn raw_text(&self, start: usize, end: usize) -> String {
        let (start, end) = self.raw(start, end);
        self.original[start..end].iter().collect()
    }

    /// The last letter of the original before a part, without the spaces.
    pub fn letter_before(&self, start: usize) -> Option<char> {
        self.original[..self.starts[start]]
            .iter()
            .rev()
            .find(|letter| !letter.is_whitespace())
            .copied()
    }

    pub fn letter_after(&self, end: usize) -> Option<char> {
        self.original[self.ends[end - 1]..]
            .iter()
            .find(|letter| !letter.is_whitespace())
            .copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_people() {
        assert!(same_person("J. R. R. Tolkien", "J.R.R. Tolkien"));
        assert!(same_person("J.R.R. Tolkien", "JRR Tolkien"));
        assert!(same_person("o\u{2019}brien", "O'Brien"));
        assert!(!same_person("John Smith", "Jon Smith"));
    }

    #[test]
    fn sees_dots_as_spaces() {
        assert!(is_scene("The.Quiet.Harbor.2019"));
        assert!(!is_scene("Vol. 1.5 of it"));
        assert_eq!(
            scene_words("The.Quiet-Harbor.v1.5"),
            "The Quiet Harbor v1.5"
        );
    }
}
