//! Where to search for releases.

use axum::{
    extract::{Path, Query, State},
    response::{IntoResponse, Response},
};
use maud::{Markup, html};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{add_card, card};
use crate::{
    Shared,
    error::{Error, Result},
    forms::{Fields, done, finish, problem},
    indexers::{self, Indexer, KINDS},
    pages::{Frame, form, layout},
    search,
};

const PAGE: &str = "/settings/indexers";

pub async fn list(State(app): State<Shared>, frame: Frame) -> Result<Markup> {
    let all = indexers::all(&app.db).await?;
    let body = html! {
        ul.settings {
            @for indexer in &all {
                @let kind = KINDS.iter().find(|(name, ..)| indexer.is(name)).map_or(indexer.implementation.as_str(), |(_, name, _)| name);
                @let problem = (indexer.last_test_successful == Some(false)).then(|| format!("Last problem: {}", indexer.last_test_error.as_deref().unwrap_or("unknown")));
                @let lines: Vec<String> = [Some(kind.to_owned()), Some(format!("Priority {}", indexer.priority)), problem].into_iter().flatten().collect();
                (card(&format!("{PAGE}/{}", indexer.id), &indexer.name, &lines, indexer.is_enabled))
            }
            @for (name, label, _) in KINDS { (add_card(&format!("{PAGE}/0?kind={name}"), &format!("Add {label}"))) }
        }
        (prowlarr(&app).await?)
        @if all.iter().any(|indexer| indexer.is("AbookLink")) { (super::abook::section(&app)) }
    };
    Ok(layout::page(&frame, PAGE, "Indexers", &html! {}, &body))
}

async fn prowlarr(app: &crate::App) -> Result<Markup> {
    let settings = crate::settings::Settings::load(&app.db).await?;
    Ok(html! {
        section.panel {
            h2 { "Take indexers from Prowlarr" }
            p { "Adds the indexers that Prowlarr has and Listenarr does not. Prowlarr can also keep them up to date itself: add Listenarr there as an application." }
            form.settings-form method="post" action="/settings/prowlarr" {
                (form::text("url", "Address", settings.prowlarr_url.as_deref().unwrap_or_default(), "Such as http://localhost:9696."))
                (form::secret("key", "API key", settings.prowlarr_api_key_encrypted.is_some(), "In Prowlarr under Settings, General."))
                (form::text("tag", "Only with this tag", settings.prowlarr_tag_filter.as_deref().unwrap_or_default(), "Leave empty for all of them."))
                div.buttons { button.button.primary { "Save and take them over" } }
            }
        }
    })
}

pub async fn take_from_prowlarr(State(app): State<Shared>, fields: Fields) -> Response {
    let result = crate::prowlarr::import(
        &app,
        &fields.text("url"),
        fields.filled("key"),
        fields.filled("tag"),
    )
    .await;
    finish(PAGE, result, |(added, skipped)| {
        format!(
            "{} added. {} there already.",
            crate::text::count(added, "indexer", "indexers"),
            crate::text::count(skipped, "was", "were")
        )
    })
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct New {
    kind: String,
}

fn page(frame: &Frame, indexer: &Indexer, has_key: bool, told: Option<(bool, &str)>) -> Markup {
    let kind = KINDS.iter().find(|(name, ..)| indexer.is(name));
    let is_web = indexer.is("Newznab") || indexer.is("Torznab") || kind.is_none();
    let back = format!("{PAGE}/{}", indexer.id);
    layout::page(
        frame,
        PAGE,
        kind.map_or("Indexer", |(_, label, _)| label),
        &html! {},
        &html! {
            form.settings-form method="post" action=(back) {
                @if let Some((worked, text)) = told {
                    @if worked { p.worked role="status" { (text) } } @else { (form::problem(Some(text))) }
                }
                input type="hidden" name="implementation" value=(indexer.implementation);
                (form::text("name", "Name", &indexer.name, ""))
                (form::tick("enabled", "Use this indexer", indexer.is_enabled, ""))
                @if is_web {
                    (form::text("url", "Address", &indexer.url, "Without /api at the end."))
                }
                @if indexer.is("MyAnonamouse") {
                    (form::secret("mam_id", "Session (mam_id)", has_key, "From MyAnonamouse: Preferences, Security, for the address of this computer."))
                    (form::tick("freeleech", "Use a freeleech wedge when I have one", indexer.setting("use_freeleech_wedge").is_some_and(|set| set == true), ""))
                } @else if indexer.is("InternetArchive") {
                    (form::text("collection", "Collection", &indexer.word("collection").unwrap_or_else(|| "librivoxaudio".to_owned()), ""))
                } @else {
                    (form::secret("key", "API key", has_key, if indexer.is("AbookLink") { "Made for this app on abook.link. Keep it to yourself." } else { "" }))
                }
                @if is_web {
                    (form::text("categories", "Categories", indexer.categories.as_deref().unwrap_or("3030"), "Numbers with commas between them. 3030 is audiobooks."))
                    @if !indexer.is_torrent() {
                        (form::number("minimum_age", "Youngest post, in minutes", indexer.minimum_age, "New posts may not be everywhere yet. 0 takes all."))
                        (form::number("retention", "Oldest post, in days", indexer.retention, "0 takes all."))
                    }
                    (form::number("maximum_size", "Largest release, in MB", indexer.maximum_size, "0 takes all."))
                }
                (form::tick("automatic", "For searches that Listenarr does by itself", indexer.enable_automatic_search, ""))
                (form::tick("interactive", "For searches that you do", indexer.enable_interactive_search, ""))
                (form::number("priority", "Priority", indexer.priority, "From 1 to 50. Of two equal releases, the one with the lower number wins."))
                (form::buttons(PAGE, true, (indexer.id != 0).then_some("Remove this indexer?")))
            }
        },
    )
}

fn has_key(indexer: &Indexer) -> bool {
    indexer
        .api_key
        .as_deref()
        .is_some_and(|key| !key.is_empty())
        || indexer.word("mam_id").is_some()
}

pub async fn show(
    State(app): State<Shared>,
    frame: Frame,
    Path(id): Path<i64>,
    Query(new): Query<New>,
) -> Result<Markup> {
    let indexer = if id == 0 {
        let (name, _, kind) = KINDS
            .iter()
            .find(|(name, ..)| *name == new.kind)
            .unwrap_or(&KINDS[0]);
        Indexer {
            name: (*name).to_owned(),
            implementation: (*name).to_owned(),
            kind: (*kind).to_owned(),
            ..Indexer::default()
        }
    } else {
        indexers::one(&app.db, id).await?
    };
    Ok(page(&frame, &indexer, has_key(&indexer), None))
}

/// What was typed on top of what is saved.
fn typed(saved: &Indexer, fields: &Fields) -> Result<Indexer> {
    let mut new = saved.clone();
    new.name = fields.text("name");
    new.implementation = fields.text("implementation");
    new.is_enabled = fields.is_ticked("enabled");
    new.enable_automatic_search = fields.is_ticked("automatic");
    new.enable_interactive_search = fields.is_ticked("interactive");
    new.priority = fields.number("priority")?.clamp(1, 50);
    if let Some(url) = fields.get("url") {
        url.clone_into(&mut new.url);
    }
    if let Some(categories) = fields.get("categories") {
        new.categories = Some(categories.to_owned());
        new.maximum_size = fields.number_or("maximum_size", 0)?.max(0);
        new.minimum_age = fields.number_or("minimum_age", 0)?.max(0);
        new.retention = fields.number_or("retention", 0)?.max(0);
    }
    if let Some(key) = fields.filled("key") {
        new.api_key = Some(key);
    }
    let mut own: serde_json::Map<String, Value> = saved
        .additional_settings
        .as_deref()
        .and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or_default();
    if let Some(session) = fields.filled("mam_id") {
        own.insert("mam_id".to_owned(), session.into());
    }
    if new.is("MyAnonamouse") {
        own.insert(
            "use_freeleech_wedge".to_owned(),
            json!(fields.is_ticked("freeleech")),
        );
    }
    if let Some(collection) = fields.filled("collection") {
        own.insert("collection".to_owned(), collection.into());
    }
    new.additional_settings = (!own.is_empty()).then(|| Value::Object(own).to_string());
    Ok(new)
}

pub async fn save(
    State(app): State<Shared>,
    frame: Frame,
    Path(id): Path<i64>,
    fields: Fields,
) -> Response {
    if fields.get("do") == Some("delete") {
        return finish(PAGE, indexers::remove(&app.db, id).await, |()| {
            "The indexer is removed.".to_owned()
        });
    }
    let saved = if id == 0 {
        Ok(Indexer::default())
    } else {
        indexers::one(&app.db, id).await
    };
    let new = match saved.and_then(|saved| typed(&saved, &fields)) {
        Ok(new) => new,
        Err(error) => return problem(&format!("{PAGE}/{id}"), &error),
    };
    if fields.get("do") == Some("test") {
        let told = match search::test(&app, &new).await {
            Ok(text) => (true, text),
            Err(error) => (false, error.message().to_owned()),
        };
        return page(&frame, &new, has_key(&new), Some((told.0, &told.1))).into_response();
    }
    let result: Result<(), Error> = if id == 0 {
        new.clone().add(&app.db).await.map(|_| ())
    } else {
        new.clone().change(&app.db, id).await
    };
    match result {
        Ok(()) => done(PAGE, format!("{} is saved.", new.name)),
        Err(error) => {
            page(&frame, &new, has_key(&new), Some((false, error.message()))).into_response()
        }
    }
}
