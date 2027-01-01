//! The pages, made on the server.

pub mod activity;
pub mod add;
pub mod blocklist;
pub mod book;
pub mod calendar;
pub mod edit;
pub mod form;
pub mod history;
pub mod layout;
pub mod library;
pub mod login;
pub mod organize;
pub mod releases;
pub mod settings;
pub mod system;
pub mod takein;
pub mod wanted;

use axum::{
    extract::FromRequestParts,
    http::{StatusCode, Uri, request::Parts},
    response::{IntoResponse, Response},
};
use maud::{Markup, html};

use crate::{
    Shared,
    auth::Visitor,
    error::{Error, Result},
    forms::Notice,
    icons::{Icon, icon},
};

/// What the frame of every page needs.
pub struct Frame {
    pub visitor: Visitor,
    pub notice: Option<Notice>,
    pub look: bool,
    /// Monitored books without files.
    wanted: i64,
    active: i64,
}

impl FromRequestParts<Shared> for Frame {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, app: &Shared) -> Result<Self> {
        let wanted = sqlx::query_scalar(
            "SELECT count(*) FROM Audiobooks AS a WHERE Monitored AND trim(coalesce(FilePath, '')) = ''
             AND NOT EXISTS (SELECT 1 FROM AudiobookFiles AS f WHERE f.AudiobookId = a.Id)",
        )
        .fetch_one(&app.db)
        .await?;
        let active =
            sqlx::query_scalar("SELECT count(*) FROM Downloads WHERE Status IN (0, 1, 2, 5, 8, 9)")
                .fetch_one(&app.db)
                .await?;
        Ok(Self {
            visitor: parts
                .extensions
                .get::<Visitor>()
                .cloned()
                .unwrap_or(Visitor::Nobody),
            notice: parts.extensions.get::<Option<Notice>>().cloned().flatten(),
            look: app.look,
            wanted,
            active,
        })
    }
}

/// A date as `<time>`, which the script turns into the time where the reader is.
pub fn time(at: &str) -> Markup {
    let at = at.trim_end_matches('Z');
    let short = at.get(..16).unwrap_or(at).replace('T', " ");
    html! { time datetime={ (at) "Z" } { (short) } }
}

pub fn empty(sign: Icon, title: &str, more: &str) -> Markup {
    html! {
        div.empty {
            (icon(sign))
            h2 { (title) }
            p { (more) }
        }
    }
}

/// Links to the pages before and after this one. `link` makes the address for an offset.
pub fn pager(offset: i64, limit: i64, total: i64, link: impl Fn(i64) -> String) -> Markup {
    let last = (offset + limit).min(total);
    html! {
        @if total > 0 {
            nav.pager aria-label="Pages" {
                @if offset > 0 {
                    a.button href=(link((offset - limit).max(0))) rel="prev" { (icon(Icon::CaretLeft)) "Previous" }
                }
                span { (offset + 1) " to " (last) " of " (total) }
                @if last < total {
                    a.button href=(link(offset + limit)) rel="next" { "Next" (icon(Icon::CaretRight)) }
                }
            }
        }
    }
}

/// The address of this page with other values. Empty ones are left out.
pub fn address(path: &str, values: &[(&str, &str)]) -> String {
    let query: Vec<String> = values
        .iter()
        .filter(|(_, value)| !value.is_empty())
        .map(|(name, value)| format!("{name}={}", urlencoding::encode(value)))
        .collect();
    if query.is_empty() {
        path.to_owned()
    } else {
        format!("{path}?{}", query.join("&"))
    }
}

pub async fn not_here_yet(frame: Frame, uri: Uri) -> Response {
    let path = uri.path();
    let is_known = layout::is_known(path);
    let body = if is_known {
        empty(
            Icon::Info,
            "Not in the Rust version yet",
            "This page still has to be moved. The current version has it.",
        )
    } else {
        empty(
            Icon::Question,
            "There is no such page",
            "Use the menu to find what you were looking for.",
        )
    };
    let (status, title) = if is_known {
        (StatusCode::OK, "Not here yet")
    } else {
        (StatusCode::NOT_FOUND, "Not found")
    };
    (status, layout::page(&frame, path, title, &html! {}, &body)).into_response()
}
