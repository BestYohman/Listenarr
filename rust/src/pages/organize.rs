//! Shows what would be moved, and moves it.

use std::path::{Path, PathBuf};

use axum::{
    extract::{Path as Address, Query, State},
    response::{IntoResponse, Response},
};
use maud::{Markup, html};
use serde::Deserialize;

use super::{Frame, form, layout};
use crate::{
    Shared,
    error::{Error, Result},
    folders,
    forms::{Fields, done, finish},
    import, library, organize, text,
};

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Asked {
    root: String,
}

fn short<'a>(path: &'a Path, base: &Path) -> std::borrow::Cow<'a, str> {
    path.strip_prefix(base).unwrap_or(path).to_string_lossy()
}

pub async fn show(
    State(app): State<Shared>,
    frame: Frame,
    Address(id): Address<i64>,
    Query(asked): Query<Asked>,
) -> Result<Markup> {
    let book = library::details(&app.db, id)
        .await?
        .ok_or_else(|| Error::not_found("This book is not in your library."))?;
    let roots = folders::all(&app.db).await?;
    let root = (!asked.root.is_empty()).then(|| PathBuf::from(&asked.root));
    let plan = organize::plan(&app, &book, root.as_deref()).await;
    let own = book
        .text("BasePath")
        .and_then(|base| folders::of(&roots, Path::new(&base)).map(|root| root.path.clone()))
        .unwrap_or_default();
    let chosen = if asked.root.is_empty() {
        own
    } else {
        asked.root.clone()
    };
    let to = format!("/audiobooks/{id}/organize");
    let body = html! {
        p { a href={ "/audiobooks/" (id) } { "Back to " (book.text("Title").unwrap_or_default()) } }
        @if roots.len() > 1 {
            form.filters.left action=(to) {
                label { "Library folder " select name="root" { @for root in &roots { option value=(root.path) selected[root.path == chosen] { (root.name) } } } }
                button.button { "Show" }
            }
        }
        @match &plan {
            Err(error) => p.problem role="alert" { (error.message()) },
            Ok(plan) if plan.is_empty() => p { "Everything has the name and the place from the settings already." },
            Ok(plan) => {
                dl.facts {
                    dt { "From" } dd { (plan.old.display()) }
                    dt { "To" } dd { (plan.new.display()) }
                }
                div.table { table {
                    thead { tr { th { "Now" } th { "Then" } } }
                    tbody { @for step in &plan.steps { tr { td { (short(&step.from, &plan.old)) } td { (short(&step.to, &plan.new)) } } } }
                } }
                div.buttons.left {
                    form method="post" action=(to) {
                        input type="hidden" name="root" value=(asked.root);
                        button.button.primary { "Move the files" }
                    }
                }
            }
        }
        p.quiet.spaced { "The names come from " a href="/settings/general#names" { "Settings, General" } "." }
    };
    Ok(layout::page(
        &frame,
        "/audiobooks/0",
        "Organize",
        &html! {},
        &body,
    ))
}

pub async fn act(State(app): State<Shared>, Address(id): Address<i64>, fields: Fields) -> Response {
    let root = fields.filled("root").map(PathBuf::from);
    let result = organize::organize(&app, id, root.as_deref()).await;
    let to = if result.is_ok() {
        format!("/audiobooks/{id}")
    } else {
        format!("/audiobooks/{id}/organize")
    };
    finish(&to, result, |count| {
        if count == 0 {
            "Nothing had to be moved.".to_owned()
        } else {
            format!("{} moved.", text::count(count, "file is", "files are"))
        }
    })
}

/// The choice of another library folder for everything in one.
pub fn move_all(to: &str, roots: &[folders::Root], id: i64) -> Markup {
    let others: Vec<&folders::Root> = roots.iter().filter(|root| root.id != id).collect();
    html! {
        @if !others.is_empty() {
            section.panel {
                h2 { "Move the books" }
                p { "Moves every book of this folder, with its files, to another library folder. That can take hours, and the history shows each one." }
                form.settings-form method="post" action=(to) {
                    (form::select("target", "To", "", others.iter().map(|root| (root.path.as_str(), root.name.as_str())), ""))
                    div.buttons { button.button name="do" value="move" data-ask="Move every book of this folder?" { "Move them" } }
                }
            }
        }
    }
}

fn files_page(
    frame: &Frame,
    id: i64,
    title: &str,
    fields: &Fields,
    problem: Option<&str>,
) -> Markup {
    let to = format!("/audiobooks/{id}/import");
    layout::page(
        frame,
        "/audiobooks/0",
        "Import files",
        &html! {},
        &html! {
            form.settings-form method="post" action=(to) {
                (form::problem(problem))
                p { "For " strong { (title) } ". Every audiobook file in the folder is taken." }
                (form::folder("from", "Folder", &fields.text("from"), "Where the files of this book are now."))
                (form::select("how", "Then", fields.get("how").unwrap_or("move"), [("move", "Move the files"), ("copy", "Leave them there, and copy or link them")], ""))
                div.buttons {
                    button.button.primary { "Import" }
                    a.button href={ "/audiobooks/" (id) } { "Cancel" }
                }
            }
        },
    )
}

async fn title_of(app: &Shared, id: i64) -> Result<String> {
    let book = library::details(&app.db, id)
        .await?
        .ok_or_else(|| Error::not_found("This book is not in your library."))?;
    Ok(book.text("Title").unwrap_or_default())
}

/// Files that somebody has for a book already.
pub async fn ask_files(
    State(app): State<Shared>,
    frame: Frame,
    Address(id): Address<i64>,
) -> Result<Markup> {
    Ok(files_page(
        &frame,
        id,
        &title_of(&app, id).await?,
        &Fields::default(),
        None,
    ))
}

pub async fn take_files(
    State(app): State<Shared>,
    frame: Frame,
    Address(id): Address<i64>,
    fields: Fields,
) -> Result<Response> {
    let title = title_of(&app, id).await?;
    let result = async {
        let from = fields
            .filled("from")
            .map(PathBuf::from)
            .ok_or_else(|| Error::bad("Choose the folder with the files."))?;
        if let Some(root) = folders::all(&app.db)
            .await?
            .iter()
            .find(|root| root.folder() == from || root.folder().starts_with(&from))
        {
            return Err(Error::bad(format!(
                "This is your whole library folder \"{}\". Choose the folder of one book.",
                root.name
            )));
        }
        let files = tokio::task::spawn_blocking(move || import::walk(&from))
            .await
            .map_err(|_| Error::bad("The folder could not be read."))?
            .map_err(|_| Error::bad("This folder cannot be opened."))?;
        import::by_hand(&app, id, &files, fields.get("how") != Some("copy")).await
    };
    Ok(match result.await {
        Ok(count) => done(
            &format!("/audiobooks/{id}"),
            format!("{} imported.", text::count(count, "file", "files")),
        ),
        Err(error) => {
            files_page(&frame, id, &title, &fields, Some(error.message())).into_response()
        }
    })
}
