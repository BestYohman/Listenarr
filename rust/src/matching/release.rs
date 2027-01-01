//! Explains every word of a release name for one book. A word that is left over means that it could be another book.
//! As in `ReleaseNameInterpreter.cs` and `ReleaseSpanInterpreter.cs`.

use std::{
    collections::{HashSet, VecDeque},
    rc::Rc,
    sync::LazyLock,
};

use regex::Regex;

use super::{
    Reference,
    labels::LABELS,
    languages,
    series::{Claim, Found, ends_with_position, fit_together},
    text::{
        View, canonical, is_bracket, is_dash, is_scene, is_separator, presentation, same_person,
        scene_words,
    },
};

const LONGEST_FIELD: usize = 256;
/// Stops for names that are made to keep this busy.
const MOST_STEPS: usize = 20_000;

macro_rules! regex {
    ($pattern:expr) => {{
        static REGEX: LazyLock<Regex> = LazyLock::new(|| Regex::new($pattern).unwrap());
        &*REGEX
    }};
}

/// Words about the files and not about the book.
pub fn is_technical(text: &str) -> bool {
    const WORD: &str = r"(?:a novel|novels?|edition|unabridged|abridged|unabr|unb|m4b|m4a|mp3|flac|aac|opus|audiobook|audio book|audio|chapterized|variable|dcrypt\d{2,4}k|\d{2,4}\s*(?:kbps|kb/s|k)|\d{4})";
    static WORDS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(
            r"(?i)^\.?{WORD}(?:[\s.!\u{{3002}}]+{WORD})*[\s.!\u{{3002}}]*$"
        ))
        .unwrap()
    });
    WORDS.is_match(text)
}

fn is_bitrate(text: &str) -> bool {
    regex!(r"(?i)^\d{2,4}\s*(?:kbps|kb/s|k)$").is_match(text)
}

fn is_size(text: &str) -> bool {
    regex!(r"(?i)^(\d{1,9}(?:\.\d{1,3})?)\s*(?:KB|MB|GB|KiB|MiB|GiB)$")
        .captures(text)
        .is_some_and(|size| {
            size[1]
                .bytes()
                .any(|letter| (b'1'..=b'9').contains(&letter))
        })
}

fn is_group(text: &str) -> bool {
    LABELS.find(text).is_some_and(|label| {
        label.is_group() && (label.can_be("Suffix") || label.can_be("TechnicalSuffix"))
    })
}

/// What one part of the name is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Author,
    Narrator,
    Series,
    Technical,
    Label,
}

#[derive(Debug)]
pub struct Part {
    pub role: Role,
    pub text: String,
    pub language: Option<&'static str>,
    has_position: bool,
    before: Option<Rc<Part>>,
}

enum Fits {
    No,
    Yes(Role, Option<&'static str>),
    Doubt(&'static str),
}

/// Where a part stands.
#[derive(Clone, Copy)]
struct Place {
    before_title: bool,
    after_technical: bool,
    bracketed: bool,
    in_bracket: bool,
    signed: bool,
    is_prefix: bool,
}

fn technical(text: &str, place: Place) -> Option<Option<&'static str>> {
    let known = is_bitrate(text)
        || (place.bracketed || place.after_technical) && regex!(r"^\d{2,4}[kK]b$").is_match(text)
        || is_technical(text)
        || !place.signed
            && text.starts_with(|letter: char| letter.is_ascii_digit())
            && is_size(text);
    if known {
        return Some(None);
    }
    if let Some(scene) =
        regex!(r"(?i)^WEB[- ](SE|EN|DE|FR|ES|IT|NL)[- ]\d{4}[- ]([a-z0-9]{2,32}) iNT$")
            .captures(text)
        && is_group(&scene[2])
    {
        return Some(languages::from_code(&scene[1]));
    }
    if place.in_bracket
        && let Some(language) = languages::from_code(text)
    {
        return Some(Some(language));
    }
    const GENRES: [&str; 6] = [
        "Horror",
        "Thriller",
        "Sci-Fi",
        "Sci Fi",
        "Science Fiction",
        "Classic Fiction",
    ];
    (place.bracketed && GENRES.iter().any(|genre| genre.eq_ignore_ascii_case(text))).then_some(None)
}

fn is_label(text: &str, place: Place) -> bool {
    let without_int = text
        .len()
        .checked_sub(4)
        .filter(|at| text.is_char_boundary(*at) && text[*at..].eq_ignore_ascii_case(" int"));
    let label = LABELS.find(text).or_else(|| {
        LABELS
            .find(&text[..without_int?])
            .filter(|label| label.is_group())
    });
    label.is_some_and(|label| {
        if place.before_title {
            place.is_prefix && label.can_be("DelimitedPrefix")
        } else {
            label.can_be("Suffix")
                || place.after_technical && label.can_be("TechnicalSuffix")
                || place.bracketed && label.can_be("BracketedSuffix")
        }
    })
}

/// The last name of a person, also with "Jr", which is all that some release groups write.
fn surnames(name: &str) -> Vec<String> {
    if name.chars().count() > LONGEST_FIELD || LABELS.is_collective(&canonical(name)) {
        return Vec::new();
    }
    let name = canonical(name);
    let mut words: Vec<&str> = name
        .split(' ')
        .map(|word| word.trim_matches([',', '.']))
        .filter(|word| !word.is_empty())
        .collect();
    if words.len() < 2 {
        return Vec::new();
    }
    let suffix = if LABELS.is_suffix(words[words.len() - 1]) {
        words.pop()
    } else {
        None
    };
    if words.len() < 2 {
        return Vec::new();
    }
    let mut start = words.len() - 1;
    while start > 1 && LABELS.is_particle(words[start - 1]) {
        start -= 1;
    }
    let surname = words[start..].join(" ");
    suffix
        .map(|suffix| format!("{surname} {suffix}"))
        .into_iter()
        .chain([surname.clone()])
        .collect()
}

fn is_same_person(known: &str, name: &str, scene: bool) -> bool {
    same_person(known, name) || scene && same_person(&scene_words(known), &scene_words(name))
}

fn narrator(text: &str, tail: &str, book: &Reference, scene: bool, place: Place) -> Fits {
    let credit = regex!(
        r"(?i)^(?:(?:narrated|read)\s+by|narrator\s*:)\s*([\p{L}\p{M}][\p{L}\p{M}\s.'\x{2019},/-]{0,199})$"
    );
    if let Some(credit) = credit.captures(text) {
        let name = &credit[1];
        if !name.contains('/')
            || book
                .narrators
                .iter()
                .any(|known| same_person(known, name.trim()))
        {
            return Fits::Yes(Role::Narrator, None);
        }
    }
    let can_be_name = scene
        && !place.before_title
        && place.after_technical
        && tail.len() <= 64
        && text.chars().count() <= 200;
    if !can_be_name
        || !text.chars().all(|letter| {
            letter.is_alphabetic() || letter.is_whitespace() || ".'\u{2019},-".contains(letter)
        })
    {
        return Fits::No;
    }
    // "Surname 2019 Group", as some groups end their names
    let rest: Vec<&str> = tail.split_whitespace().collect();
    let [year, group] = rest[..] else {
        return Fits::No;
    };
    if year.len() != 4 || !year.bytes().all(|letter| letter.is_ascii_digit()) || !is_group(group) {
        return Fits::No;
    }
    let plain = |text: &str| {
        canonical(&scene_words(text))
            .trim_end_matches(['.', ','])
            .trim_end()
            .to_uppercase()
    };
    let own = plain(text);
    let mut known: Vec<&String> = book
        .narrators
        .iter()
        .filter(|name| surnames(name).iter().any(|surname| plain(surname) == own))
        .collect();
    known.dedup();
    match known.len() {
        0 => Fits::No,
        1 if book.authors.iter().any(|author| {
            surnames(author)
                .iter()
                .any(|name| is_same_person(name, text, true))
        }) =>
        {
            Fits::No
        }
        1 => Fits::Yes(Role::Narrator, None),
        _ => Fits::Doubt("a name that fits two narrators"),
    }
}

/// Everything that is neither a person nor a series.
fn annotation(text: &str, tail: &str, book: &Reference, scene: bool, place: Place) -> Fits {
    let is_from_book = || {
        book.authors
            .iter()
            .chain(&book.narrators)
            .any(|name| same_person(name, text))
            || book.series.is_known(text)
    };
    let mut words = technical(text, place);
    if words.flatten().is_some() && text.chars().count() <= 3 && is_from_book() {
        words = None;
    }
    let narrator = narrator(text, tail, book, scene, place);
    if matches!(narrator, Fits::Doubt(_)) {
        return narrator;
    }
    let label = is_label(text, place);
    let is_narrator = matches!(narrator, Fits::Yes(..));
    if label && is_from_book()
        || usize::from(words.is_some()) + usize::from(is_narrator) + usize::from(label) > 1
    {
        return Fits::Doubt("a word with two meanings");
    }
    match words {
        Some(language) => Fits::Yes(Role::Technical, language),
        None if label => Fits::Yes(Role::Label, None),
        None => narrator,
    }
}

#[derive(Clone)]
struct State {
    at: usize,
    credited: bool,
    technical: bool,
    path: Option<Rc<Part>>,
    claims: Vec<Claim>,
}

struct Side {
    complete: bool,
    credited: bool,
    path: Option<Rc<Part>>,
    claims: Vec<Claim>,
    reason: Option<&'static str>,
}

struct Reader<'a> {
    view: &'a View,
    book: &'a Reference,
    supplied: &'a [String],
    steps: std::cell::Cell<usize>,
}

impl Reader<'_> {
    fn is_bracketed(&self, mut start: usize, mut end: usize) -> bool {
        let text = &self.view.text;
        while start > 0 && text[start - 1].is_whitespace() {
            start -= 1;
        }
        while end < text.len() && text[end].is_whitespace() {
            end += 1;
        }
        start > 0
            && end < text.len()
            && matches!(
                (text[start - 1], text[end]),
                ('(', ')') | ('[', ']') | ('{', '}')
            )
    }

    fn is_in_bracket(&self, start: usize, end: usize) -> bool {
        let text = &self.view.text;
        let open = text[..start]
            .iter()
            .rev()
            .find(|letter| is_bracket(**letter));
        let close = text[end..].iter().find(|letter| is_bracket(**letter));
        matches!(
            (open, close),
            (Some('('), Some(')')) | (Some('['), Some(']')) | (Some('{'), Some('}'))
        )
    }

    /// "NMR - Author - Title"
    fn is_prefix(&self, start: usize, end: usize) -> bool {
        self.view.letter_before(start).is_none() && self.view.letter_after(end).is_some_and(is_dash)
    }

    fn only_separators(&self, start: usize, end: usize) -> bool {
        self.view.text[start..end]
            .iter()
            .all(|letter| letter.is_whitespace() || is_separator(*letter))
    }

    /// "Author, Narrator - Title"
    fn is_narrator_prefix(&self, start: usize, to: usize, end: usize) -> bool {
        let (raw, _) = self.view.raw(start, to);
        let before: String = self.view.original[..raw].iter().collect();
        let Some(author) = before.trim_end_matches([' ', '.', '\t']).strip_suffix(',') else {
            return false;
        };
        let author = author.trim_end_matches(['.', ' ']);
        self.only_separators(to, end)
            && self
                .book
                .authors
                .iter()
                .any(|known| is_same_person(known, author, self.view.is_scene))
    }

    fn is_parenthetical(&self, start: usize, end: usize) -> bool {
        self.view.letter_before(start) == Some('(') && self.view.letter_after(end) == Some(')')
    }

    /// "Series (Author)"
    fn is_before_author(&self, end: usize) -> bool {
        if end == 0 {
            return false;
        }
        let (_, raw) = self.view.raw(end - 1, end);
        let tail: String = self.view.original[raw..].iter().collect();
        let Some(tail) = tail.trim_start().strip_prefix('(') else {
            return false;
        };
        let Some(close) = tail
            .find(')')
            .filter(|close| (1..LONGEST_FIELD).contains(close))
        else {
            return false;
        };
        self.book
            .authors
            .iter()
            .any(|author| is_same_person(author, &tail[..close], self.view.is_scene))
    }

    fn stands_apart(&self, start: usize, end: usize) -> bool {
        let (from, to) = self.view.raw(start, end);
        let before = self.view.original[..from]
            .iter()
            .rev()
            .find(|letter| !matches!(letter, ' ' | '\t' | '[' | '('));
        let after = self.view.original[to..]
            .iter()
            .find(|letter| !matches!(letter, ' ' | '\t' | ']' | ')'));
        match (before, after) {
            (None, Some(after)) => is_dash(*after) || self.view.is_scene && *after == '.',
            (Some(before), _) => is_dash(*before),
            (None, None) => false,
        }
    }

    /// The author right before or right after the title, with only a space between them.
    fn is_next_to_title(&self, start: usize, from: usize, to: usize, before_title: bool) -> bool {
        let (raw_from, raw_to) = self.view.raw(from, to);
        let original = &self.view.original;
        if before_title {
            original[..raw_from]
                .iter()
                .all(|letter| letter.is_whitespace())
                && original
                    .get(raw_to)
                    .is_some_and(|letter| letter.is_whitespace())
        } else {
            self.only_separators(start, from)
                && raw_from > 0
                && (original[raw_from - 1].is_whitespace()
                    || self.view.is_scene && original[raw_from - 1] == '.')
        }
    }

    fn has_number_after(&self, start: usize, end: usize) -> bool {
        let tail = self.view.part(start, end);
        let tail = tail.trim_start_matches([' ', ',', ':', '#']);
        let Some(first) = tail.chars().next() else {
            return false;
        };
        if matches!(first, '[' | '(') || is_dash(first) {
            return false;
        }
        first.is_ascii_digit()
            || ["book ", "bk ", "vol ", "volume ", "part "]
                .iter()
                .any(|word| tail.to_lowercase().starts_with(word))
    }

    /// "Title 1984": the number can be part of another title.
    fn is_number_after_title(&self, title_end: usize, at: usize, end: usize) -> bool {
        let text = &self.view.text;
        if title_end == 0 || at >= end {
            return false;
        }
        let mut digits = at;
        while digits < end && text[digits] == '.' {
            digits += 1;
        }
        let after = digits + 4;
        if after > end || !text[digits..after].iter().all(char::is_ascii_digit) {
            return false;
        }
        if after < end
            && !text[after].is_whitespace()
            && !is_separator(text[after])
            && !matches!(text[after], '.' | '!' | '\u{3002}')
        {
            return false;
        }
        let mut unit = after;
        while unit < end && text[unit].is_whitespace() {
            unit += 1;
        }
        let mut unit_end = unit;
        while unit_end < end && !text[unit_end].is_whitespace() && !is_separator(text[unit_end]) {
            unit_end += 1;
        }
        if unit > after && unit_end > unit {
            let field = self.view.part(digits, unit_end);
            let field = field.trim_end_matches(['.', '!', '\u{3002}']);
            if is_bitrate(field) || is_size(field) {
                return false;
            }
        }
        let (_, from) = self.view.raw(title_end - 1, title_end);
        let (to, _) = self.view.raw(digits, digits + 1);
        self.view.original[from..to]
            .iter()
            .all(|letter| letter.is_whitespace() || *letter == '.')
    }

    /// Whether everything from `start` to `end` is known.
    #[allow(clippy::too_many_lines)]
    fn explain(&self, start: usize, end: usize, before_title: bool) -> Side {
        let (view, book) = (self.view, self.book);
        let mut people: Vec<(&String, Role, bool)> = Vec::new();
        for name in book.authors.iter().chain(self.supplied) {
            if !people
                .iter()
                .any(|(known, ..)| known.to_lowercase() == name.to_lowercase())
            {
                people.push((
                    name,
                    Role::Author,
                    book.authors.iter().any(|author| same_person(author, name)),
                ));
            }
        }
        if !before_title || view.is_scene && view.text[start..end].contains(&',') {
            people.extend(
                book.narrators
                    .iter()
                    .map(|name| (name, Role::Narrator, false)),
            );
        }
        let longest_name = people
            .iter()
            .map(|(name, ..)| name.chars().count() * 2 + 16)
            .max()
            .unwrap_or(0);
        let longest_series = if book.series.longest == 0 {
            0
        } else {
            book.series.longest * 2 + 64
        };
        let can_stand_alone = |from: usize, to: usize| {
            before_title
                || self.is_bracketed(from, to)
                || view.letter_before(from) == Some(':')
                || self.is_before_author(to)
        };

        let mut waiting = VecDeque::new();
        let mut seen = HashSet::new();
        let mut reason = None;
        let mut complete: Option<State> = None;
        let mut add = |waiting: &mut VecDeque<State>, mut state: State| {
            while state.at < end
                && (view.text[state.at].is_whitespace() || is_separator(view.text[state.at]))
            {
                state.at += 1;
            }
            state.claims.sort();
            state.claims.dedup();
            if seen.insert((
                state.at,
                state.credited,
                state.technical,
                state.claims.clone(),
            )) {
                waiting.push_back(state);
            }
        };
        add(
            &mut waiting,
            State {
                at: start,
                credited: false,
                technical: false,
                path: None,
                claims: Vec::new(),
            },
        );
        while let Some(state) = waiting.pop_front() {
            self.steps.set(self.steps.get() + 1);
            if self.steps.get() > MOST_STEPS {
                return Side {
                    complete: false,
                    credited: false,
                    path: None,
                    claims: Vec::new(),
                    reason: Some("a name that is too long"),
                };
            }
            let at = state.at;
            if at == end {
                let is_credited = state.credited;
                complete = Some(state);
                if is_credited {
                    break;
                }
                continue;
            }
            let is_year = at + 4 <= end
                && view.text[at..at + 4].iter().all(char::is_ascii_digit)
                && (at + 4 == end
                    || view.text[at + 4].is_whitespace()
                    || is_separator(view.text[at + 4]));
            let after_series = state
                .path
                .as_ref()
                .is_some_and(|part| part.role == Role::Series && !part.has_position);
            if after_series
                && is_year
                && !view
                    .letter_before(at)
                    .is_some_and(|letter| "([{".contains(letter))
            {
                reason = reason.or(Some("a number that can be a year or a place in the series"));
                continue;
            }
            if !before_title && state.path.is_none() && self.is_number_after_title(start, at, end) {
                reason = reason.or(Some("a number right after the title"));
                continue;
            }
            let after =
                |role: Role, text: String, language: Option<&'static str>, has_position: bool| {
                    Some(Rc::new(Part {
                        role,
                        text,
                        language,
                        has_position,
                        before: state.path.clone(),
                    }))
                };

            // A series with its number is one thing, and is not read in any other way.
            let mut reserved: Option<(usize, Vec<Claim>)> = None;
            let mut is_in_doubt = false;
            for to in at + 1..=end.min(at + longest_series) {
                if is_bracket(view.text[to - 1]) {
                    break;
                }
                if to < end && !is_separator(view.text[to]) && !view.text[to].is_whitespace() {
                    continue;
                }
                let part = view.part(at, to);
                let part = part.trim_end();
                if part.is_empty() {
                    continue;
                }
                let part_end = at + part.chars().count();
                match book.series.read(part, can_stand_alone(at, part_end)) {
                    Found::Doubt(why) if ends_with_position(part) => {
                        reason = reason.or(Some(why));
                        is_in_doubt = true;
                        break;
                    }
                    Found::Explained(claims) if !claims.is_empty() => {
                        reserved = Some((part_end, claims))
                    }
                    _ => {}
                }
            }
            if is_in_doubt {
                continue;
            }
            let mut add_series =
                |waiting: &mut VecDeque<State>,
                 to: usize,
                 new: &[Claim],
                 reason: &mut Option<&'static str>| {
                    let claims: Vec<Claim> = state.claims.iter().chain(new).cloned().collect();
                    if fit_together(&claims) {
                        let path = after(Role::Series, view.part(at, to), None, !new.is_empty());
                        add(
                            waiting,
                            State {
                                at: to,
                                path,
                                claims,
                                ..state.clone()
                            },
                        );
                    } else {
                        *reason = reason.or(Some("another number in the series"));
                    }
                };
            if let Some((to, claims)) = reserved {
                if !self.has_number_after(to, end) {
                    add_series(&mut waiting, to, &claims, &mut reason);
                }
                continue;
            }

            let chunk_end = (at..end)
                .find(|to| is_separator(view.text[*to]))
                .unwrap_or(end);
            let chunk = view.part(at, chunk_end);
            let chunk = chunk.trim();
            let mut found: Vec<State> = Vec::new();
            if (state.technical || view.is_scene)
                && !chunk.is_empty()
                && chunk
                    .chars()
                    .all(|letter| matches!(letter, '.' | '!' | '\u{3002}'))
            {
                found.push(State {
                    at: chunk_end,
                    technical: true,
                    path: after(Role::Technical, chunk.to_owned(), None, false),
                    ..state.clone()
                });
            }
            let limit = end.min(at + LONGEST_FIELD.max(longest_name + 12).max(longest_series));
            let limit = (at..limit)
                .find(|to| is_bracket(view.text[*to]))
                .unwrap_or(limit);
            for to in at + 1..=limit {
                if to < end && !is_separator(view.text[to]) && !view.text[to].is_whitespace() {
                    continue;
                }
                let part = view.part(at, to);
                let part = part.trim_end();
                let length = part.chars().count();
                if length == 0 {
                    continue;
                }
                let part_end = at + length;
                if length <= LONGEST_FIELD {
                    let (raw, _) = view.raw(at, part_end);
                    let place = Place {
                        before_title,
                        after_technical: state.technical,
                        bracketed: self.is_bracketed(at, part_end),
                        in_bracket: self.is_in_bracket(at, part_end),
                        signed: raw > 0 && "-\u{2212}+".contains(view.original[raw - 1]),
                        is_prefix: self.is_prefix(at, part_end),
                    };
                    match annotation(part, &view.part(part_end, end), book, view.is_scene, place) {
                        Fits::Yes(role, language) => found.push(State {
                            at: part_end,
                            technical: state.technical || role == Role::Technical,
                            path: after(role, part.to_owned(), language, false),
                            ..state.clone()
                        }),
                        Fits::Doubt(why) => {
                            reason = reason.or(Some(why));
                            continue;
                        }
                        Fits::No => {}
                    }
                }
                if length <= longest_name + 12 {
                    let lower = part.to_lowercase();
                    let label = ["written by ", "by ", "author: "]
                        .iter()
                        .find(|label| lower.starts_with(**label))
                        .map_or(0, |label| label.len());
                    for prefix in [label, 0].into_iter().take(if label > 0 { 2 } else { 1 }) {
                        if prefix >= length {
                            continue;
                        }
                        let name = view.raw_text(at + prefix, part_end);
                        for (known, role, is_credit) in &people {
                            if !is_same_person(known, &name, view.is_scene) {
                                continue;
                            }
                            let is_narrator = *role == Role::Narrator;
                            let narrator_prefix = is_narrator
                                && before_title
                                && self.is_narrator_prefix(at, part_end, end);
                            if is_narrator
                                && (before_title && !narrator_prefix
                                    || !view.is_scene && !self.is_bracketed(at, part_end))
                            {
                                continue;
                            }
                            let credit = *is_credit
                                && (prefix > 0
                                    || self.stands_apart(at, part_end)
                                    || !is_technical(&name)
                                        && self.is_next_to_title(
                                            start,
                                            at,
                                            part_end,
                                            before_title,
                                        )
                                    || state.credited
                                    || !before_title
                                        && state
                                            .path
                                            .as_ref()
                                            .is_some_and(|part| part.role == Role::Series)
                                        && self.is_parenthetical(at, part_end)
                                        && !book.subtitle.as_ref().is_some_and(|subtitle| {
                                            is_same_person(subtitle, &name, view.is_scene)
                                        }));
                            found.push(State {
                                at: part_end,
                                credited: state.credited || credit || narrator_prefix,
                                path: after(*role, part.to_owned(), None, false),
                                ..state.clone()
                            });
                        }
                    }
                }
                if length <= longest_series {
                    match book.series.read(part, can_stand_alone(at, part_end)) {
                        Found::Explained(claims) => {
                            if !self.has_number_after(part_end, end) {
                                for state in found.drain(..) {
                                    add(&mut waiting, state);
                                }
                                let all: Vec<Claim> =
                                    state.claims.iter().chain(&claims).cloned().collect();
                                if fit_together(&all) {
                                    let path = after(
                                        Role::Series,
                                        part.to_owned(),
                                        None,
                                        !claims.is_empty(),
                                    );
                                    add(
                                        &mut waiting,
                                        State {
                                            at: part_end,
                                            path,
                                            claims: all,
                                            ..state.clone()
                                        },
                                    );
                                } else {
                                    reason = reason.or(Some("another number in the series"));
                                }
                            }
                        }
                        Found::Doubt(why) => reason = reason.or(Some(why)),
                        Found::Nothing | Found::Unknown => {}
                    }
                }
                for state in found.drain(..) {
                    add(&mut waiting, state);
                }
            }
            for state in found.drain(..) {
                add(&mut waiting, state);
            }
        }
        match complete {
            Some(state) => Side {
                complete: true,
                credited: state.credited,
                path: state.path,
                claims: state.claims,
                reason: None,
            },
            None => Side {
                complete: false,
                credited: false,
                path: None,
                claims: Vec::new(),
                reason,
            },
        }
    }
}

fn is_edge(text: &[char], at: Option<usize>) -> bool {
    at.and_then(|at| text.get(at)).is_none_or(|letter| {
        !letter.is_alphanumeric() && !unicode_normalization::char::is_combining_mark(*letter)
    })
}

fn starts_with(text: &[char], at: usize, words: &[char]) -> bool {
    text.len() >= at + words.len()
        && text[at..at + words.len()]
            .iter()
            .zip(words)
            .all(|(a, b)| a == b || a.to_lowercase().eq(b.to_lowercase()))
}

/// "Narrated by Title Name" is a person, not the title.
fn is_in_narrator(text: &[char], at: usize) -> bool {
    let mut edge = at;
    while edge > 0 {
        let letter = text[edge - 1];
        let before: String = text[..edge - 1].iter().collect();
        let is_narrator_colon =
            letter == ':' && before.trim_end().to_lowercase().ends_with("narrator");
        if is_separator(letter) && letter != '/' && !is_narrator_colon {
            break;
        }
        edge -= 1;
    }
    let before = text[edge..at].iter().collect::<String>().to_lowercase();
    [
        "narrated by ",
        "read by ",
        "narrator ",
        "narrator:",
        "narrator :",
    ]
    .iter()
    .any(|words| before.contains(words))
}

#[derive(Debug, Default)]
pub struct Match {
    /// Every word is explained.
    pub complete: bool,
    /// The author is named too.
    pub credited: bool,
    pub found_title: bool,
    pub title: String,
    pub reason: Option<&'static str>,
    pub languages: Vec<&'static str>,
    /// The technical words and the subtitle, which can name an edition.
    pub notes: Vec<(bool, String)>,
}

fn collect(into: &mut Match, mut path: Option<&Rc<Part>>) {
    while let Some(part) = path {
        into.languages.extend(part.language);
        if part.role == Role::Technical {
            into.notes.push((true, part.text.clone()));
        }
        path = part.before.as_ref();
    }
}

pub fn read(release: &str, book: &Reference, supplied: &[String]) -> Match {
    // Some indexers write dashes that they do not know as question marks.
    let release = release.replace(" ? ", " - ");
    if release.chars().count() > 2000 {
        return Match {
            reason: Some("a name that is too long"),
            ..Match::default()
        };
    }
    let scene = is_scene(&release);
    let mut titles: Vec<(String, String, Option<String>)> = book
        .titles
        .iter()
        .map(|title| (title.clone(), title.clone(), None))
        .collect();
    if let (Some(main), Some(subtitle)) = (&book.main_title, &book.subtitle) {
        titles.insert(
            0,
            (
                format!("{main}: {subtitle}"),
                main.clone(),
                Some(subtitle.clone()),
            ),
        );
    }
    let views = [
        View::new(&release, false, false),
        View::new(&release, true, false),
        View::new(&release, true, true),
    ];
    let mut seen = HashSet::new();
    let mut with_subtitle = HashSet::new();
    let mut result = Match::default();
    let mut uncredited: Option<Match> = None;
    for (display, main, subtitle) in &titles {
        for (mode, view) in views.iter().enumerate() {
            let has_dots = main.contains('.')
                || subtitle
                    .as_ref()
                    .is_some_and(|subtitle| subtitle.contains('.'));
            if mode == 2 && (!scene || has_dots) {
                continue;
            }
            let reader = Reader {
                view,
                book,
                supplied,
                steps: std::cell::Cell::default(),
            };
            let shown = |text: &str| -> Vec<char> {
                if mode > 0 {
                    presentation(text)
                } else {
                    text.to_owned()
                }
                .chars()
                .collect()
            };
            let needle = shown(main);
            let subtitle = subtitle.as_deref().map(shown);
            if needle.is_empty() || needle.len() > view.text.len() {
                continue;
            }
            for at in 0..=view.text.len() - needle.len() {
                let main_end = at + needle.len();
                if !starts_with(&view.text, at, &needle)
                    || !is_edge(&view.text, at.checked_sub(1))
                    || !is_edge(&view.text, Some(main_end))
                    || is_in_narrator(&view.text, at)
                {
                    continue;
                }
                result.found_title = true;
                let raw = view.raw(at, main_end);
                let mut end = main_end;
                let mut subtitle_start = main_end;
                if let Some(subtitle) = &subtitle {
                    while subtitle_start < view.text.len()
                        && (view.text[subtitle_start].is_whitespace()
                            || view.text[subtitle_start] == ':'
                            || is_dash(view.text[subtitle_start]))
                    {
                        subtitle_start += 1;
                    }
                    end = subtitle_start + subtitle.len();
                    if subtitle_start == main_end
                        || !starts_with(&view.text, subtitle_start, subtitle)
                        || !is_edge(&view.text, Some(end))
                    {
                        continue;
                    }
                    end = with_descriptor(view, book, subtitle_start, end);
                    with_subtitle.insert(raw);
                } else if with_subtitle.contains(&raw) {
                    continue;
                }
                if !seen.insert((mode, at, end)) {
                    continue;
                }
                let left = reader.explain(0, at, true);
                let right = reader.explain(end, view.text.len(), false);
                let claims: Vec<Claim> = left.claims.iter().chain(&right.claims).cloned().collect();
                if !left.complete || !right.complete || !fit_together(&claims) {
                    result.reason = result.reason.or(left.reason).or(right.reason);
                    continue;
                }
                let mut complete = Match {
                    complete: true,
                    credited: left.credited || right.credited,
                    found_title: true,
                    title: display.clone(),
                    ..Match::default()
                };
                collect(&mut complete, left.path.as_ref());
                collect(&mut complete, right.path.as_ref());
                if subtitle.is_some() {
                    complete.notes.push((false, view.part(subtitle_start, end)));
                }
                if complete.credited {
                    return complete;
                }
                uncredited = uncredited.or(Some(complete));
            }
        }
    }
    uncredited.unwrap_or(result)
}

/// A subtitle that is a series can have "Series" after it.
fn with_descriptor(view: &View, book: &Reference, start: usize, end: usize) -> usize {
    let Some(series) = book.series.only(&view.part(start, end)) else {
        return end;
    };
    for word in &LABELS.series_descriptors {
        let word: Vec<char> = format!(" {word}").chars().collect();
        let longer = end + word.len();
        if starts_with(&view.text, end, &word)
            && is_edge(&view.text, Some(longer))
            && book.series.only(&view.part(start, longer)) == Some(series)
        {
            return longer;
        }
    }
    end
}
