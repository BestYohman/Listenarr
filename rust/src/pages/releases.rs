//! Every release that was found for a book, to choose one by hand.

use axum::{
    extract::{Path, Query, State},
    response::Response,
};
use maud::{Markup, html};
use serde::Deserialize;

use super::{Frame, empty, layout, time};
use crate::{
    Shared,
    abook::Errand,
    dates,
    downloads::{self, Order},
    error::{Error, Result},
    forms::{Fields, finish},
    icons::Icon,
    search::{
        self, Search, Who,
        choose::{self, Candidate},
        wanted,
    },
    text,
};

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Asked {
    query: String,
}

fn row(to: &str, id: &str, candidate: &Candidate) -> Markup {
    let release = &candidate.release;
    let problems = candidate.problems();
    html! {
        tr.off[!candidate.verdict.is_right()] {
            td {
                @match release.page.as_deref().filter(|page| page.starts_with("http") && !page.contains('?')) {
                    Some(page) => a href=(page) rel="noreferrer" target="_blank" { (release.title) },
                    None => (release.title),
                }
                @if let Some(narrator) = &release.narrator { div.quiet { "Read by " (narrator) } }
                @if !problems.is_empty() { ul.problems { @for problem in &problems { li { (problem) } } } }
            }
            td { (release.indexer_name) }
            td { (text::size(release.size)) }
            td { @if let Some(seeders) = release.seeders { (seeders) " / " (release.leechers.unwrap_or(0)) } }
            td { (release.quality().unwrap_or_default()) @if let Some(language) = release.language() { div.quiet { (language) } } }
            td.date { @if let Some(at) = release.published { (time(&crate::json::date(&dates::stored(at)))) } }
            td { (candidate.score.points) }
            td {
                form method="post" action=(to) {
                    input type="hidden" name="id" value=(id);
                    button.button.primary[problems.is_empty()] aria-label={ "Download " (release.title) }
                        data-ask=[(!problems.is_empty()).then(|| format!("Download it anyway? {}.", problems.join(", ")))] { "Download" }
                }
            }
        }
    }
}

pub async fn show(
    State(app): State<Shared>,
    frame: Frame,
    Path(id): Path<i64>,
    Query(asked): Query<Asked>,
) -> Result<Markup> {
    let to = format!("/audiobooks/{id}/releases");
    let wanted = wanted::load(&app.db, id).await?;
    let typed = asked.query.trim();
    let result = if typed.is_empty() {
        search::for_book(&app, &wanted, Who::Person).await
    } else {
        match search::everywhere(&app, typed, Who::Person).await {
            Ok(found) => {
                let indexers = search::by_id(&app).await?;
                Ok(Search {
                    query: typed.to_owned(),
                    candidates: choose::candidates(&wanted, found.releases, &indexers),
                    problems: found.problems,
                })
            }
            Err(error) => Err(error),
        }
    };
    let (search, problem) = match result {
        Ok(search) => (search, None),
        Err(error) => (
            Search {
                query: if typed.is_empty() {
                    wanted.query()
                } else {
                    typed.to_owned()
                },
                candidates: Vec::new(),
                problems: Vec::new(),
            },
            Some(error.message().to_owned()),
        ),
    };
    let ids = app.shown.keep(
        search
            .candidates
            .iter()
            .map(|candidate| candidate.release.clone()),
    );
    let body = html! {
        p { a href={ "/audiobooks/" (id) } { "Back to " (wanted.title) } }
        form.filters.left action=(to) role="search" {
            label { "Search for " input type="search" name="query" value=(search.query) size="40"; }
            button.button { "Search" }
        }
        @if let Some(problem) = &problem { p.problem role="alert" { (problem) } }
        @for problem in &search.problems { p.problem { (problem) } }
        @if search.candidates.is_empty() && problem.is_none() {
            (empty(Icon::MagnifyingGlass, "Nothing was found", "Try fewer words, such as only the title."))
        } @else if !search.candidates.is_empty() {
            p.quiet { (text::count(search.candidates.len(), "release", "releases")) ". The best come first." }
            div.table { table {
                thead { tr { th { "Release" } th { "Indexer" } th { "Size" } th { "Seeders" } th { "Quality" } th { "Date" } th { "Points" } th { span.hidden { "Download" } } } }
                tbody { @for (id, candidate) in ids.iter().zip(&search.candidates) { (row(&to, id, candidate)) } }
            } }
        }
    };
    Ok(layout::page(
        &frame,
        "/audiobooks/0",
        "Choose a release",
        &html! {},
        &body,
    ))
}

pub async fn send(app: &Shared, token: &str, book: i64) -> Result<String> {
    let release = app.shown.get(token)?;
    let wanted = wanted::load(&app.db, book).await?;
    if wanted.is_busy() {
        return Err(Error::conflict(
            "This book is being downloaded already. Remove that download from the queue first.",
        ));
    }
    let indexers = search::by_id(app).await?;
    let points = Candidate::new(&wanted, release.clone(), &indexers)
        .score
        .points;
    let order = Order {
        release,
        book,
        points,
        who: Who::Person,
        errand: Errand::default(),
    };
    Ok(downloads::send(app, order).await?)
}

pub async fn get(State(app): State<Shared>, Path(id): Path<i64>, fields: Fields) -> Response {
    let result = send(&app, &fields.text("id"), id).await;
    let to = if result.is_ok() {
        format!("/audiobooks/{id}")
    } else {
        format!("/audiobooks/{id}/releases")
    };
    finish(&to, result, |_| {
        "It is downloading. The queue shows how far it is.".to_owned()
    })
}
