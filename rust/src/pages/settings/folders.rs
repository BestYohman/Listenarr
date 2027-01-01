//! Library folders.

use axum::{
    extract::{Path, State},
    response::{IntoResponse, Response},
};
use maud::{Markup, html};

use super::{add_card, card};
use crate::{
    Shared,
    error::Result,
    folders::{self, Typed},
    forms::{Fields, done, finish},
    pages::{Frame, form, layout},
};

const PAGE: &str = "/settings/folders";

pub async fn list(State(app): State<Shared>, frame: Frame) -> Result<Markup> {
    let roots = folders::all(&app.db).await?;
    let counts: Vec<(String,)> =
        sqlx::query_as("SELECT BasePath FROM Audiobooks WHERE BasePath IS NOT NULL")
            .fetch_all(&app.db)
            .await?;
    let body = html! {
        p { "Your books are in these folders, each in a folder of its own." }
        ul.settings {
            @for root in &roots {
                @let books = counts.iter().filter(|(path,)| crate::paths::is_in(std::path::Path::new(path), root.folder())).count();
                (card(&format!("{PAGE}/{}", root.id), &root.name, &[
                    root.path.clone(),
                    crate::text::count(books, "book", "books"),
                    if root.is_default { "For new books".to_owned() } else { String::new() },
                    if root.is_there() { String::new() } else { "Cannot be reached right now".to_owned() },
                ].into_iter().filter(|line| !line.is_empty()).collect::<Vec<_>>(), true))
            }
            (add_card(&format!("{PAGE}/0"), "Add a folder"))
        }
    };
    Ok(layout::page(&frame, PAGE, "Root Folders", &html! {}, &body))
}

fn page(frame: &Frame, typed: &Typed, roots: &[folders::Root], problem: Option<&str>) -> Markup {
    let is_new = typed.id == 0;
    layout::page(
        frame,
        PAGE,
        if is_new {
            "Add a folder"
        } else {
            "Root folder"
        },
        &html! {},
        &html! {
            form.settings-form method="post" action={ (PAGE) "/" (typed.id) } {
                (form::problem(problem))
                (form::text("name", "Name", &typed.name, "For you, such as \"Audiobooks\"."))
                (form::folder("path", "Folder", &typed.path, if is_new {
                    "The full path, such as D:\\Audiobooks."
                } else {
                    "If you moved this folder yourself, choose where it is now. The books are found there again. Nothing is moved on your disk."
                }))
                (form::tick("default", "Put new books here", typed.is_default, ""))
                (form::buttons(PAGE, false, (!is_new).then_some("Take this folder out of Listenarr? Its files stay where they are.")))
            }
            @if !is_new { (crate::pages::organize::move_all(&format!("{PAGE}/{}", typed.id), roots, typed.id)) }
        },
    )
}

pub async fn show(State(app): State<Shared>, frame: Frame, Path(id): Path<i64>) -> Result<Markup> {
    let typed = if id == 0 {
        Typed::default()
    } else {
        let root = folders::one(&app.db, id).await?;
        Typed {
            id,
            name: root.name,
            path: root.path,
            is_default: root.is_default,
        }
    };
    Ok(page(&frame, &typed, &folders::all(&app.db).await?, None))
}

pub async fn save(
    State(app): State<Shared>,
    frame: Frame,
    Path(id): Path<i64>,
    fields: Fields,
) -> Response {
    if fields.get("do") == Some("delete") {
        return finish(PAGE, folders::remove(&app, id).await, |()| {
            "The folder is out of Listenarr. Its files are still there.".to_owned()
        });
    }
    if fields.get("do") == Some("move") {
        let result = async {
            let root = folders::one(&app.db, id).await?;
            let target = std::path::PathBuf::from(fields.text("target"));
            let books: Vec<i64> = crate::library::all(&app.db)
                .await?
                .iter()
                .filter(|book| {
                    book.base_path.as_deref().is_some_and(|base| {
                        crate::paths::is_in(std::path::Path::new(base), root.folder())
                    })
                })
                .map(|book| book.id)
                .collect();
            let count = books.len();
            crate::organize::several(&app, books, Some(target));
            Ok(count)
        }
        .await;
        return finish(PAGE, result, |count| {
            format!(
                "{} being moved, one after the other.",
                crate::text::count(count, "book is", "books are")
            )
        });
    }
    let typed = Typed {
        id,
        name: fields.text("name"),
        path: fields.text("path"),
        is_default: fields.is_ticked("default"),
    };
    let result = async {
        if id == 0 {
            folders::add(&app, &typed).await?;
            return Ok("The folder is added.".to_owned());
        }
        let moved = folders::move_to(&app, id, &typed.path).await?;
        folders::change(&app, id, &typed).await?;
        Ok(if moved > 0 {
            format!(
                "Saved. {} now point to the new place.",
                crate::text::count(moved, "book", "books")
            )
        } else {
            "Saved.".to_owned()
        })
    };
    match result.await {
        Ok(text) => {
            app.changed();
            done(PAGE, text)
        }
        Err::<String, crate::error::Error>(error) => {
            page(&frame, &typed, &[], Some(error.message())).into_response()
        }
    }
}
