//! How this program is doing, and what it is.

use axum::{Extension, extract::State};
use maud::{Markup, html};

use super::{Frame, layout};
use crate::{
    Shared,
    auth::Visitor,
    error::Result,
    system::{self, VERSION},
    text,
};

pub async fn status(
    State(app): State<Shared>,
    Extension(visitor): Extension<Visitor>,
) -> Result<Markup> {
    let frame = Frame::of(&app, visitor).await?;
    let info = system::info(&app).await?;
    let body = html! {
        section.panel {
            h2 { "This program" }
            dl {
                dt { "Version" } dd { "Rust " (VERSION) }
                dt { "Memory" } dd { (info.memory.and_then(|memory| i64::try_from(memory).ok()).map_or_else(|| "Unknown".to_owned(), text::size)) }
                dt { "Running for" } dd { (info.uptime) }
                dt { "System" } dd { (info.system) }
                dt { "Database" } dd { (text::size(info.database)) }
                dt { "Settings" } dd { (app.config.root().join("config").display()) }
            }
        }
    };
    Ok(layout::page(&frame, "/system", "Status", &html! {}, &body))
}

pub async fn about(
    State(app): State<Shared>,
    Extension(visitor): Extension<Visitor>,
) -> Result<Markup> {
    let frame = Frame::of(&app, visitor).await?;
    let body = html! {
        section.panel {
            p {
                "This is the Rust version of Listenarr, while it is being made. It shows the library of the current version, "
                "and changes nothing in it except who is signed in. Keep using the current version for everything else."
            }
            dl {
                dt { "Version" } dd { "Rust " (VERSION) }
                dt { "What works" }
                dd { a href="https://github.com/BestYohman/Listenarr/blob/rust/rust/PORTING.md" { "The list of everything" } }
                dt { "Source code" } dd { a href="https://github.com/BestYohman/Listenarr" { "BestYohman/Listenarr" } }
                dt { "License" } dd { a href="https://www.gnu.org/licenses/agpl-3.0.html" { "GNU AGPL, version 3 or later" } }
            }
        }
    };
    Ok(layout::page(
        &frame,
        "/system/about",
        "About",
        &html! {},
        &body,
    ))
}
