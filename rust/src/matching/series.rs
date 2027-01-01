//! Series in release names. As in `ReleaseSeriesRule.cs` and `ReleaseSeriesCatalog.cs`.

use std::{collections::HashMap, sync::LazyLock};

use regex::Regex;

use super::{
    labels::LABELS,
    text::{canonical, scene_words},
};

static NUMBERED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?P<name>.+?)(?:\s*[,#:.]\s*|\s+)(?:(?P<cue>books?|bk|vol(?:ume)?|part)\s*)?(?P<position>\d{1,4}(?:\.\d{1,3})?|[IVXLCDM]{1,12})$",
    )
    .unwrap()
});
static POSITION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:books?|bk|vol(?:ume)?)\s*#?\s*(?P<position>\d{1,4}(?:\.\d{1,3})?|[IVXLCDM]{1,12})$").unwrap()
});
static SUBTITLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?P<name>.+?),\s*(?:book|bk|volume|vol|part)\s+(?P<position>\d{1,4}(?:\.\d{1,3})?|[IVXLCDM]{1,12})$").unwrap()
});

/// "2", "2.5" and "IV" as thousandths, so that they can be compared.
pub fn position(text: &str) -> Option<u32> {
    let text = text.trim();
    if text.is_empty() || text.len() > 16 {
        return None;
    }
    if text
        .bytes()
        .all(|letter| letter.is_ascii_digit() || letter == b'.')
    {
        let number: f64 = text.parse().ok()?;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        return (number < 1e6).then(|| (number * 1000.0).round() as u32);
    }
    let value = |letter| {
        Some(match letter {
            'I' => 1,
            'V' => 5,
            'X' => 10,
            'L' => 50,
            'C' => 100,
            'D' => 500,
            'M' => 1000,
            _ => return None,
        })
    };
    let roman = text.to_uppercase();
    let values: Vec<i32> = roman.chars().map(value).collect::<Option<_>>()?;
    let total: i32 = values
        .iter()
        .enumerate()
        .map(|(at, n)| {
            if values.get(at + 1).is_some_and(|next| n < next) {
                -n
            } else {
                *n
            }
        })
        .sum();
    let mut left = u32::try_from(total)
        .ok()
        .filter(|total| (1..4000).contains(total))?;
    let number = left;
    let mut written = String::new();
    for (size, letters) in [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ] {
        while left >= size {
            written.push_str(letters);
            left -= size;
        }
    }
    (written == roman).then_some(number * 1000)
}

/// "Harbor Lane, Book 2" as a subtitle names the series.
pub fn in_subtitle(subtitle: &str) -> Option<(String, String)> {
    let found = SUBTITLE.captures(subtitle)?;
    position(&found["position"])?;
    Some((
        found["name"].trim().to_owned(),
        found["position"].to_owned(),
    ))
}

pub fn ends_with_position(text: &str) -> bool {
    POSITION.is_match(text) || NUMBERED.is_match(text)
}

fn key(name: &str) -> String {
    let text: Vec<char> = scene_words(name).chars().collect();
    let is_digit = |at: Option<usize>| {
        at.and_then(|at| text.get(at))
            .is_some_and(char::is_ascii_digit)
    };
    let plain: String = text
        .iter()
        .enumerate()
        .map(|(at, letter)| match letter {
            ':' | ',' => ' ',
            '.' if !(is_digit(at.checked_sub(1)) && is_digit(Some(at + 1))) => ' ',
            other => *other,
        })
        .collect();
    canonical(&plain).to_uppercase()
}

/// "The Harbor Lane Series" is "Harbor Lane".
fn loose_key(key: &str) -> String {
    let mut key = key.strip_prefix("THE ").unwrap_or(key).to_owned();
    for word in &LABELS.series_descriptors {
        let tail = format!(" {}", word.to_uppercase());
        if key.len() > tail.len() && key.ends_with(&tail) {
            key.truncate(key.len() - tail.len());
            break;
        }
    }
    for pair in &LABELS.series_word_pairs {
        let (one, many) = (pair.singular.to_uppercase(), pair.plural.to_uppercase());
        if key == many || key.ends_with(&format!(" {many}")) {
            key.truncate(key.len() - many.len());
            return key + &one;
        }
    }
    key
}

#[derive(Clone, Debug)]
pub struct Fact {
    key: String,
    positions: Vec<u32>,
    is_invalid: bool,
}

/// The series of a book, under every name that a release can have for them.
#[derive(Clone, Debug, Default)]
pub struct Series {
    facts: Vec<Fact>,
    exact: HashMap<String, Vec<usize>>,
    loose: HashMap<String, Vec<usize>>,
    pub longest: usize,
}

/// A series with the number that the release gives it.
pub type Claim = (String, u32);

pub fn fit_together(claims: &[Claim]) -> bool {
    claims.iter().all(|(name, number)| {
        claims
            .iter()
            .all(|(other, second)| name != other || number == second)
    })
}

#[derive(Debug, PartialEq, Eq)]
pub enum Found {
    Nothing,
    /// The name of no series of this book.
    Unknown,
    /// It could be about another book.
    Doubt(&'static str),
    Explained(Vec<Claim>),
}

impl Series {
    pub fn new(series: &[(String, String)]) -> Self {
        let mut facts: Vec<(String, Fact)> = Vec::new();
        for (name, number) in series {
            let own = key(name);
            let place = facts
                .iter()
                .position(|(_, fact)| fact.key == own)
                .unwrap_or_else(|| {
                    facts.push((
                        name.clone(),
                        Fact {
                            key: own.clone(),
                            positions: Vec::new(),
                            is_invalid: false,
                        },
                    ));
                    facts.len() - 1
                });
            let fact = &mut facts[place].1;
            match position(number) {
                Some(position) if !fact.positions.contains(&position) => {
                    fact.positions.push(position)
                }
                None if !number.trim().is_empty() => fact.is_invalid = true,
                _ => {}
            }
        }
        facts.sort_by(|(a, _), (b, _)| a.cmp(b));
        let mut new = Self::default();
        for (place, (name, fact)) in facts.iter().enumerate() {
            new.exact.entry(fact.key.clone()).or_default().push(place);
            for name in std::iter::once(name.as_str()).chain(LABELS.aliases(name)) {
                let places = new.loose.entry(loose_key(&key(name))).or_default();
                if !places.contains(&place) {
                    places.push(place);
                }
            }
        }
        let longest = new
            .exact
            .keys()
            .chain(new.loose.keys())
            .map(|key| key.chars().count())
            .max();
        let word = LABELS
            .series_descriptors
            .iter()
            .map(|word| word.len() + 1)
            .max()
            .unwrap_or(0);
        new.longest = longest.map_or(0, |longest| longest + word + 4);
        new.facts = facts.into_iter().map(|(_, fact)| fact).collect();
        new
    }

    fn resolve(&self, name: &str) -> Vec<usize> {
        let key = key(name);
        self.exact
            .get(&key)
            .or_else(|| self.loose.get(&loose_key(&key)))
            .cloned()
            .unwrap_or_default()
    }

    pub fn is_known(&self, name: &str) -> bool {
        !self.facts.is_empty() && !self.resolve(name).is_empty()
    }

    /// The one series that this names, when it has a single number.
    pub fn only(&self, name: &str) -> Option<usize> {
        match self.resolve(name)[..] {
            [one] if !self.facts[one].is_invalid && self.facts[one].positions.len() <= 1 => {
                Some(one)
            }
            _ => None,
        }
    }

    /// Reads a part of a release name. Without a number it only counts where a series is expected.
    pub fn read(&self, text: &str, without_number: bool) -> Found {
        let label = text
            .get(..7)
            .is_some_and(|start| start.eq_ignore_ascii_case("series:"));
        let text = if label { text[7..].trim() } else { text };
        let numbered = NUMBERED.captures(text);
        let alone = POSITION.captures(text);
        let is_clear = alone.is_some()
            || numbered.as_ref().is_some_and(|found| {
                found.name("cue").is_some()
                    || text[..found.name("position").unwrap().start()]
                        .trim_end()
                        .ends_with('#')
            });
        let literal = if without_number && !is_clear {
            self.exact.get(&key(text)).cloned().unwrap_or_default()
        } else {
            Vec::new()
        };
        let mut number = None;
        let known = if !literal.is_empty() && alone.is_none() {
            literal
        } else if let Some(alone) = &alone {
            number = Some(alone["position"].to_owned());
            if self.facts.len() != 1 {
                return Found::Nothing;
            }
            vec![0]
        } else if let Some(numbered) = &numbered {
            number = Some(numbered["position"].to_owned());
            self.resolve(numbered["name"].trim().trim_end_matches(','))
        } else if without_number || label {
            self.resolve(text)
        } else {
            return Found::Nothing;
        };
        if known.is_empty() {
            return Found::Unknown;
        }
        let is_year = number.as_ref().is_some_and(|number| {
            number.len() == 4 && number.bytes().all(|letter| letter.is_ascii_digit())
        });
        if numbered.is_some() && alone.is_none() && is_year && !is_clear {
            return Found::Doubt("a number that can be a year or a place in the series");
        }
        if known.len() > 1 {
            return Found::Doubt("a name that fits two series");
        }
        let fact = &self.facts[known[0]];
        if fact.is_invalid || fact.positions.len() > 1 {
            return Found::Doubt("a series whose number is not clear");
        }
        let Some(number) = number else {
            return Found::Explained(Vec::new());
        };
        let Some(number) = position(&number) else {
            return Found::Nothing;
        };
        match fact.positions.first() {
            None if alone.is_some() => Found::Unknown,
            Some(own) if *own != number => Found::Doubt("another number in the series"),
            _ => Found::Explained(vec![(fact.key.clone(), number)]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_numbers() {
        for (text, expected) in [
            ("2", Some(2000)),
            ("2.5", Some(2500)),
            ("IV", Some(4000)),
            ("IIII", None),
            ("x", Some(10_000)),
            ("two", None),
        ] {
            assert_eq!(position(text), expected, "{text}");
        }
    }

    #[test]
    fn knows_the_series_of_a_book() {
        let series = Series::new(&[("The Harbor Lane Series".into(), "2".into())]);
        assert!(matches!(
            series.read("Harbor Lane 2", false),
            Found::Explained(_)
        ));
        assert!(matches!(
            series.read("Harbor Lane, Book II", false),
            Found::Explained(_)
        ));
        assert!(matches!(series.read("Book 2", false), Found::Explained(_)));
        assert!(matches!(
            series.read("Harbor Lane 3", false),
            Found::Doubt(_)
        ));
        assert_eq!(series.read("Other Lane 2", false), Found::Unknown);
        assert_eq!(series.read("Harbor Lane", false), Found::Nothing);
        assert!(matches!(
            series.read("Harbor Lane", true),
            Found::Explained(_)
        ));
    }
}
