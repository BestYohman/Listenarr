//! The settings.

pub mod abook;
pub mod clients;
pub mod discord;
pub mod folders;
pub mod general;
pub mod indexers;
pub mod notifications;
pub mod profiles;

use maud::{Markup, html};

/// One thing in a list of settings, which opens when it is chosen.
fn card(to: &str, title: &str, lines: &[String], is_on: bool) -> Markup {
    html! {
        li {
            a.setting.off[!is_on] href=(to) {
                strong { (title) }
                @for line in lines { span { (line) } }
                @if !is_on { span.tag { "Off" } }
            }
        }
    }
}

fn add_card(to: &str, label: &str) -> Markup {
    html! { li { a.setting.add href=(to) { (crate::icons::icon(crate::icons::Icon::Plus)) span { (label) } } } }
}
