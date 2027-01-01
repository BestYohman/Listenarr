//! A list of books, such as from a spreadsheet, that is looked up and added one after the other.

use std::{sync::Mutex, time::Duration};

use super::{
    Book, InSeries, Person,
    add::{Added, Metadata, Request, add},
    asin, audible, by_asin,
};
use crate::{
    Shared,
    error::{Error, Result},
    matching::{self, Facts, Reference},
    text::sort_key,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub title: String,
    pub author: String,
    pub series: String,
    pub number: String,
    pub asin: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Waiting,
    Added(i64),
    Known(i64),
    /// Somebody has to look for it.
    Unsure(String),
}

#[derive(Clone, Debug, Default)]
pub struct List {
    pub lines: Vec<(Line, State)>,
    pub is_running: bool,
    pub problem: Option<String>,
    request: Request,
    region: String,
}

#[derive(Default)]
pub struct Lists(Mutex<List>);

impl Lists {
    pub fn now(&self) -> List {
        self.0.lock().unwrap().clone()
    }

    pub fn stop(&self) {
        self.0.lock().unwrap().is_running = false;
    }

    pub fn clear(&self) {
        *self.0.lock().unwrap() = List::default();
    }
}

fn split(line: &str, sign: char) -> Vec<String> {
    let mut parts = vec![String::new()];
    let mut is_quoted = false;
    let mut letters = line.chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '"' if is_quoted && letters.peek() == Some(&'"') => {
                letters.next();
                parts.last_mut().unwrap().push('"');
            }
            '"' => is_quoted = !is_quoted,
            letter if letter == sign && !is_quoted => parts.push(String::new()),
            letter => parts.last_mut().unwrap().push(letter),
        }
    }
    parts.iter().map(|part| part.trim().to_owned()).collect()
}

/// Reads a CSV file with names above its columns, or one book in each line: an ASIN, or "Title by Author".
pub fn read(text: &str) -> Vec<Line> {
    let text = text.trim_start_matches('\u{feff}');
    let all: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let Some(first) = all.first() else {
        return Vec::new();
    };
    let sign = ['\t', ';', ',']
        .into_iter()
        .max_by_key(|sign| first.matches(*sign).count())
        .unwrap_or(',');
    let names: Vec<String> = split(first, sign)
        .iter()
        .map(|name| sort_key(name))
        .collect();
    let column = |known: &[&str]| names.iter().position(|name| known.contains(&name.as_str()));
    let (title, number_of_shop) = (
        column(&["title", "book", "book title", "name"]),
        column(&["asin", "audible asin"]),
    );
    let mut lines: Vec<Line> = Vec::new();
    let mut add = |line: Line| {
        let is_known = lines.iter().any(|known| match (&known.asin, &line.asin) {
            (Some(known), Some(asin)) => known == asin,
            _ => {
                sort_key(&known.title) == sort_key(&line.title)
                    && sort_key(&known.author) == sort_key(&line.author)
                    && known.number == line.number
            }
        });
        if !is_known && (!line.title.is_empty() || line.asin.is_some()) {
            lines.push(line);
        }
    };
    if title.is_some() || number_of_shop.is_some() {
        let (author, series) = (
            column(&["author", "authors", "writer"]),
            column(&["series", "series name"]),
        );
        let number = column(&[
            "number",
            "series number",
            "#",
            "book number",
            "position",
            "no",
            "no.",
        ]);
        for line in &all[1..] {
            let parts = split(line, sign);
            let get = |place: Option<usize>| {
                place
                    .and_then(|place| parts.get(place))
                    .cloned()
                    .unwrap_or_default()
            };
            add(Line {
                title: get(title),
                author: get(author),
                series: get(series),
                number: get(number),
                asin: asin(&get(number_of_shop)),
            });
        }
    } else {
        for line in all {
            let line = line.trim();
            add(match (asin(line), line.rsplit_once(" by ")) {
                (Some(asin), _) => Line {
                    asin: Some(asin),
                    ..Line::default()
                },
                (None, Some((title, author))) => Line {
                    title: title.trim().to_owned(),
                    author: author.trim().to_owned(),
                    ..Line::default()
                },
                (None, None) => Line {
                    title: line.to_owned(),
                    ..Line::default()
                },
            });
        }
    }
    lines
}

/// The one that is surely meant.
fn choose(line: &Line, books: Vec<Book>) -> Option<Book> {
    let authors = [line.author.clone()];
    let series = if line.series.is_empty() {
        Vec::new()
    } else {
        vec![(line.series.clone(), line.number.clone())]
    };
    let reference = Reference::new(&Facts {
        title: &line.title,
        authors: &authors,
        series,
        ..Facts::default()
    });
    books.into_iter().find(|book| {
        let names: Vec<String> = book
            .authors
            .iter()
            .map(|author| author.name.clone())
            .collect();
        let is_theirs = names
            .iter()
            .any(|name| matching::same_person(name, &line.author));
        let evidence = matching::Evidence {
            name: &book.title,
            authors: &names,
            ..matching::Evidence::default()
        };
        is_theirs && matching::judge(&reference, &evidence).is_right()
    })
}

async fn find(app: &Shared, line: &Line, region: &str) -> Result<Option<Book>> {
    if let Some(asin) = &line.asin
        && let Some((book, _)) = by_asin(app, asin, region).await?
    {
        return Ok(Some(book));
    }
    if line.title.is_empty() || line.author.is_empty() {
        return Ok(None);
    }
    let fields = [
        ("title", line.title.as_str()),
        ("author", line.author.as_str()),
    ];
    let (books, _) = audible::search(&app.catalog, &fields, "Relevance", 1, 20, region).await?;
    Ok(choose(line, books))
}

/// What the list says itself, where no shop knows the number.
fn from_line(line: &Line) -> Book {
    Book {
        asin: line.asin.clone().unwrap_or_default(),
        title: line.title.clone(),
        authors: vec![Person {
            asin: None,
            name: line.author.clone(),
        }],
        series: if line.series.is_empty() {
            Vec::new()
        } else {
            vec![InSeries {
                asin: None,
                name: line.series.clone(),
                position: Some(line.number.clone()).filter(|number| !number.is_empty()),
            }]
        },
        ..Book::default()
    }
}

async fn one(app: &Shared, line: &Line, list: &List) -> Result<State> {
    if let Some(known) = super::add::known(app, line.asin.as_deref(), &[]).await? {
        return Ok(State::Known(known));
    }
    let book = match find(app, line, &list.region).await? {
        Some(book) => book,
        None if line.asin.is_some() && !line.title.is_empty() && !line.author.is_empty() => {
            from_line(line)
        }
        None => {
            return Ok(State::Unsure(
                if line.author.is_empty() {
                    "The list does not say who wrote it."
                } else {
                    "Audible has no book that is surely this one."
                }
                .to_owned(),
            ));
        }
    };
    let request = Request {
        metadata: Metadata::from(&book),
        source: "BookList",
        message: Some(format!("Audiobook '{}' added from a list", book.title)),
        ..list.request.clone()
    };
    Ok(match add(app, &request).await {
        Ok(Added::New(id)) => State::Added(id),
        Ok(Added::Known(id)) => State::Known(id),
        Err(error) => State::Unsure(error.message().to_owned()),
    })
}

pub fn start(app: &Shared, text: &str, request: Request, region: String) -> Result<usize> {
    let lines = read(text);
    if lines.is_empty() {
        return Err(Error::bad("There is no book in this list."));
    }
    let count = lines.len();
    {
        let mut list = app.lists.0.lock().unwrap();
        if list.is_running {
            return Err(Error::conflict(
                "Another list is being added. Wait for it, or stop it.",
            ));
        }
        *list = List {
            lines: lines
                .into_iter()
                .map(|line| (line, State::Waiting))
                .collect(),
            is_running: true,
            problem: None,
            request,
            region,
        };
    }
    tokio::spawn(go_on(app.clone()));
    Ok(count)
}

/// Goes on with a list that was stopped.
pub fn again(app: &Shared) {
    {
        let mut list = app.lists.0.lock().unwrap();
        if list.is_running || list.lines.is_empty() {
            return;
        }
        list.is_running = true;
        list.problem = None;
    }
    tokio::spawn(go_on(app.clone()));
}

pub async fn go_on(app: Shared) {
    loop {
        let list = app.lists.now();
        let next = list
            .lines
            .iter()
            .position(|(_, state)| *state == State::Waiting);
        let (true, Some(place)) = (list.is_running, next) else {
            break;
        };
        let result = one(&app, &list.lines[place].0, &list).await;
        {
            let mut list = app.lists.0.lock().unwrap();
            match result {
                Ok(state) => {
                    if let Some(line) = list.lines.get_mut(place) {
                        line.1 = state;
                    }
                }
                // The shop does not answer, so the rest would fail too.
                Err(error) => {
                    list.problem = Some(error.message().to_owned());
                    list.is_running = false;
                }
            }
        }
        app.changed();
        tokio::time::sleep(Duration::from_millis(if cfg!(test) { 0 } else { 700 })).await;
    }
    app.lists.stop();
    app.changed();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_lists() {
        let lines = read(
            "Title,Author,Series,Number,ASIN\n\"Made Up, Part One\",Jo Writer,Inventions,1,B0TEST0001\n\"Made Up, Part One\",Jo Writer,Inventions,1,B0TEST0001\n,,,,\n",
        );
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].title, "Made Up, Part One");
        assert_eq!(
            (lines[0].number.as_str(), lines[0].asin.as_deref()),
            ("1", Some("B0TEST0001"))
        );
        let lines = read("B0TEST0002\nThe Road by the Sea by Ann Other\n");
        assert_eq!(lines[0].asin.as_deref(), Some("B0TEST0002"));
        assert_eq!(
            (lines[1].title.as_str(), lines[1].author.as_str()),
            ("The Road by the Sea", "Ann Other")
        );
        assert!(read("\u{feff}\n\n").is_empty());
    }
}
