//! Whether a release is the book that is wanted. Only a release whose every word is explained by the book, and which
//! names its author, is ever taken without somebody looking at it.

mod editions;
mod labels;
pub mod languages;
mod release;
mod series;
mod text;
mod titles;

pub use text::{canonical, is_name, same_person};
pub use titles::{clean_query, query, query_title_only};

use series::Series;

/// What is known about the wanted book.
#[derive(Clone, Debug, Default)]
pub struct Reference {
    titles: Vec<String>,
    main_title: Option<String>,
    subtitle: Option<String>,
    authors: Vec<String>,
    narrators: Vec<String>,
    series: Series,
    asin: String,
    isbns: Vec<String>,
    languages: Vec<String>,
    preferred_languages: Vec<String>,
    editions: Vec<String>,
}

/// The facts about a book, as they are in the library.
#[derive(Clone, Debug, Default)]
pub struct Facts<'a> {
    pub title: &'a str,
    pub subtitle: Option<&'a str>,
    pub authors: &'a [String],
    pub narrators: &'a [String],
    /// Names and numbers.
    pub series: Vec<(String, String)>,
    pub asin: Option<&'a str>,
    pub isbns: &'a [String],
    pub language: Option<&'a str>,
    pub preferred_languages: &'a [String],
}

fn names(names: &[String]) -> Vec<String> {
    let mut clean: Vec<String> = Vec::new();
    for name in names
        .iter()
        .map(|name| canonical(name))
        .filter(|name| is_name(name))
        .take(64)
    {
        if !clean
            .iter()
            .any(|known| known.to_lowercase() == name.to_lowercase())
        {
            clean.push(name);
        }
    }
    clean
}

fn plain_isbn(isbn: &str) -> String {
    isbn.replace(['-', ' '], "").to_uppercase()
}

impl Reference {
    pub fn new(facts: &Facts) -> Self {
        let title = canonical(facts.title);
        let subtitle = canonical(facts.subtitle.unwrap_or_default());
        let mut titles = Vec::new();
        let mut main_title = None;
        if !title.is_empty() {
            titles.push(title.clone());
            if !subtitle.is_empty() {
                let without = title
                    .to_lowercase()
                    .ends_with(&subtitle.to_lowercase())
                    .then(|| {
                        let length = title
                            .chars()
                            .count()
                            .saturating_sub(subtitle.chars().count());
                        title.chars().take(length).collect::<String>()
                    })
                    .and_then(|start| {
                        start
                            .trim_end()
                            .strip_suffix(':')
                            .map(|start| start.trim_end().to_owned())
                    });
                let main = without.unwrap_or_else(|| title.clone());
                if !main.is_empty() {
                    titles.extend([
                        main.clone(),
                        format!("{main}: {subtitle}"),
                        format!("{main}:{subtitle}"),
                    ]);
                    main_title = Some(main);
                }
            }
        }
        let mut series: Vec<(String, String)> = facts
            .series
            .iter()
            .map(|(name, number)| (canonical(name), canonical(number)))
            .filter(|(name, _)| !name.is_empty())
            .collect();
        series.extend(series::in_subtitle(&subtitle));
        series.sort();
        series.dedup();
        let mut editions = editions::in_text(&subtitle, false);
        editions.extend(
            editions::in_title(&title)
                .into_iter()
                .filter(|edition| edition != "unabridged"),
        );
        editions.dedup();
        let mut unique: Vec<String> = Vec::new();
        for title in titles {
            if !unique
                .iter()
                .any(|known| known.to_lowercase() == title.to_lowercase())
            {
                unique.push(title);
            }
        }
        Self {
            titles: titles::variants(&unique, &series),
            subtitle: main_title.as_ref().map(|_| subtitle),
            main_title,
            authors: names(facts.authors),
            narrators: names(facts.narrators),
            series: Series::new(&series),
            asin: facts.asin.unwrap_or_default().trim().to_uppercase(),
            isbns: facts
                .isbns
                .iter()
                .map(|isbn| plain_isbn(isbn))
                .filter(|isbn| !isbn.is_empty())
                .collect(),
            languages: languages::several(facts.language.unwrap_or_default()),
            preferred_languages: facts
                .preferred_languages
                .iter()
                .flat_map(|language| languages::several(language))
                .collect(),
            editions,
        }
    }
}

/// What is known about a release apart from its name, and where that is known from.
#[derive(Clone, Debug, Default)]
pub struct Evidence<'a> {
    pub name: &'a str,
    /// Only names that the indexer itself keeps, not ones that were read out of the release name.
    pub authors: &'a [String],
    pub narrator: Option<&'a str>,
    pub language: Option<&'a str>,
    /// Whether the language is from the indexer, and not guessed from the name.
    pub language_is_certain: bool,
    /// Identifiers that were checked with the indexer.
    pub asin: Option<&'a str>,
    pub isbns: &'a [String],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// It is this book.
    Right,
    /// The title fits, and nothing says that it is another book, but nothing proves it either.
    Maybe(String),
    Wrong(String),
}

impl Verdict {
    pub fn is_right(&self) -> bool {
        *self == Self::Right
    }

    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Right => None,
            Self::Maybe(reason) | Self::Wrong(reason) => Some(reason),
        }
    }
}

fn is_read_by_someone_else(book: &Reference, narrator: &str) -> bool {
    if book.narrators.is_empty() || narrator.trim().is_empty() {
        return false;
    }
    let plain = narrator.replace(" and ", ",").replace(" And ", ",");
    let names: Vec<String> = plain
        .split([',', ';', '&', '/'])
        .map(canonical)
        .filter(|name| is_name(name))
        .collect();
    let same_reader = |a: &str, b: &str| {
        let (first, second): (Vec<&str>, Vec<&str>) = (
            a.split_whitespace().collect(),
            b.split_whitespace().collect(),
        );
        let initial = |words: &[&str]| {
            words
                .first()
                .and_then(|word| word.chars().next())
                .map(|letter| letter.to_lowercase().to_string())
        };
        same_person(a, b)
            || matches!((first.last(), second.last()), (Some(a), Some(b)) if same_person(a, b))
                && initial(&first) == initial(&second)
    };
    !names.is_empty()
        && names
            .iter()
            .all(|name| name.contains(' ') && !labels::LABELS.is_collective(name))
        && !names
            .iter()
            .any(|name| book.narrators.iter().any(|known| same_reader(known, name)))
}

/// Language, edition and narrator. Says what does not fit.
fn what_does_not_fit(
    book: &Reference,
    evidence: &Evidence,
    found: &release::Match,
    by_identifier: bool,
) -> Option<String> {
    let mut languages: Vec<String> = found
        .languages
        .iter()
        .filter_map(|language| languages::normal(language))
        .collect();
    if evidence.language_is_certain {
        languages.extend(languages::several(evidence.language.unwrap_or_default()));
    }
    languages.sort();
    languages.dedup();
    if languages.len() > 1 {
        return Some("it names two languages".to_owned());
    }
    if book.languages.len() > 1 {
        return Some("the language of the book is not clear".to_owned());
    }
    if let Some(language) = languages.iter().find(|language| {
        !book.languages.is_empty() && !book.languages.contains(language)
            || !book.preferred_languages.is_empty() && !book.preferred_languages.contains(language)
    }) {
        return Some(format!("it is in {language}"));
    }
    let mut editions: Vec<String> = found
        .notes
        .iter()
        .flat_map(|(technical, text)| editions::in_text(text, *technical))
        .collect();
    editions.extend(editions::in_title(&found.title));
    editions.sort();
    editions.dedup();
    let has = |list: &[String], word: &str| list.iter().any(|known| known == word);
    if has(&editions, "abridged") && has(&editions, "unabridged") {
        return Some("it says both abridged and unabridged".to_owned());
    }
    if !book.editions.is_empty() {
        let is_other = editions
            .iter()
            .any(|edition| edition != "unabridged" && !book.editions.contains(edition))
            || has(&editions, "unabridged") && has(&book.editions, "abridged");
        if is_other {
            return Some("it is another edition".to_owned());
        }
        if !by_identifier
            && let Some(missing) = book
                .editions
                .iter()
                .find(|edition| !editions.contains(edition))
        {
            return Some(format!("it does not say that it is the {missing} edition"));
        }
    } else if !by_identifier
        && let Some(edition) = editions.iter().find(|edition| *edition != "unabridged")
    {
        return Some(format!("it is the {edition} edition, and your book is not"));
    }
    (!by_identifier && is_read_by_someone_else(book, evidence.narrator.unwrap_or_default()))
        .then(|| "somebody else reads it".to_owned())
}

pub fn judge(book: &Reference, evidence: &Evidence) -> Verdict {
    let supplied = names(evidence.authors);
    let is_same_author = supplied
        .iter()
        .any(|name| book.authors.iter().any(|author| same_person(author, name)));
    let is_other_author = !supplied.is_empty() && !book.authors.is_empty() && !is_same_author;
    let by_identifier = evidence
        .asin
        .is_some_and(|asin| !book.asin.is_empty() && asin.trim().to_uppercase() == book.asin)
        || evidence
            .isbns
            .iter()
            .any(|isbn| book.isbns.contains(&plain_isbn(isbn)));
    if book.titles.is_empty() {
        return if by_identifier && !is_other_author {
            Verdict::Right
        } else {
            Verdict::Wrong("the book has no title".to_owned())
        };
    }
    let found = release::read(evidence.name, book, &supplied);
    if is_other_author {
        return Verdict::Wrong("it is by another author".to_owned());
    }
    if !found.complete {
        return if by_identifier && evidence.name.trim().is_empty() {
            Verdict::Right
        } else if found.found_title {
            Verdict::Maybe(found.reason.map_or_else(
                || "its name has words that do not belong to this book".to_owned(),
                |reason| format!("its name has {reason}"),
            ))
        } else {
            Verdict::Wrong("its name does not have the whole title".to_owned())
        };
    }
    if !by_identifier && !is_same_author && !found.credited {
        return Verdict::Maybe("it does not name the author".to_owned());
    }
    what_does_not_fit(book, evidence, &found, by_identifier).map_or(Verdict::Right, Verdict::Wrong)
}

#[cfg(test)]
mod tests;
