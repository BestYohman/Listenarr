//! abook.link.

use maud::{Markup, html};

use crate::{App, error::Result};

pub async fn settings_section(_app: &App) -> Result<Markup> {
    Ok(html! {})
}
