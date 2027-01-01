//! The frame around every page: the bar at the top and the menu.

use maud::{DOCTYPE, Markup, html};

use super::Frame;
use crate::{
    auth::Visitor,
    icons::{Icon, icon},
    routes::assets_version,
    system::VERSION,
};

struct Section {
    name: &'static str,
    icon: Icon,
    path: &'static str,
    pages: &'static [(&'static str, &'static str)],
}

const MENU: &[Section] = &[
    Section {
        name: "Audiobooks",
        icon: Icon::Books,
        path: "/audiobooks",
        pages: &[
            ("Books", "/audiobooks"),
            ("Authors", "/audiobooks?group=authors"),
            ("Series", "/audiobooks?group=series"),
            ("Add New", "/add-new"),
            ("Library Import", "/library-import"),
        ],
    },
    Section {
        name: "Calendar",
        icon: Icon::CalendarBlank,
        path: "/calendar",
        pages: &[],
    },
    Section {
        name: "Activity",
        icon: Icon::Pulse,
        path: "/activity",
        pages: &[
            ("Queue", "/activity"),
            ("History", "/history"),
            ("Blocklist", "/blocklist"),
        ],
    },
    Section {
        name: "Wanted",
        icon: Icon::Heart,
        path: "/wanted",
        pages: &[("Missing", "/wanted"), ("Cutoff Unmet", "/wanted/cutoff")],
    },
    Section {
        name: "Settings",
        icon: Icon::Gear,
        path: "/settings",
        pages: &[
            ("Root Folders", "/settings/folders"),
            ("Indexers", "/settings/indexers"),
            ("Clients", "/settings/clients"),
            ("Quality Profiles", "/settings/profiles"),
            ("Notifications", "/settings/notifications"),
            ("Discord Bot", "/settings/discord"),
            ("General", "/settings/general"),
        ],
    },
    Section {
        name: "System",
        icon: Icon::Monitor,
        path: "/system",
        pages: &[
            ("Status", "/system"),
            ("Updates", "/system/updates"),
            ("About", "/system/about"),
            ("Log Files", "/logs"),
        ],
    },
];

fn is_in(section: &Section, path: &str) -> bool {
    let path = path.split('?').next().unwrap_or(path);
    section
        .pages
        .iter()
        .map(|(_, page)| *page)
        .chain([section.path])
        .any(|page| {
            let page = page.split('?').next().unwrap_or(page);
            path == page
                || path
                    .strip_prefix(page)
                    .is_some_and(|rest| rest.starts_with('/'))
        })
}

/// Whether the C# version has this page.
pub fn is_known(path: &str) -> bool {
    MENU.iter().any(|section| is_in(section, path))
}

fn head(title: &str) -> Markup {
    html! {
        meta charset="utf-8";
        meta name="viewport" content="width=device-width, initial-scale=1";
        meta name="theme-color" content="#2a2a2a";
        title { (title) " - Listenarr" }
        link rel="icon" href="/assets/favicon.ico";
        link rel="stylesheet" href={ "/assets/listenarr.css?v=" (assets_version()) };
        script src={ "/assets/listenarr.js?v=" (assets_version()) } defer {}
    }
}

pub fn bare(title: &str, body: &Markup) -> Markup {
    html! {
        (DOCTYPE)
        html lang="en" {
            head { (head(title)) }
            body.bare { (body) }
        }
    }
}

fn badge(section: &Section, frame: &Frame) -> Markup {
    let (count, what) = match section.name {
        "Activity" => (frame.active, "downloading"),
        "Wanted" => (frame.wanted, "missing"),
        _ => (0, ""),
    };
    html! {
        @if count > 0 { span.badge { (count) span.hidden { " " (what) } } }
    }
}

fn menu(frame: &Frame, path: &str) -> Markup {
    html! {
        nav #menu aria-label="Main" {
            ul {
                @for section in MENU {
                    @let is_open = is_in(section, path);
                    li.open[is_open] {
                        a.section href=(section.path) aria-current=[(is_open && section.pages.is_empty()).then_some("page")] {
                            (icon(section.icon)) span { (section.name) } (badge(section, frame))
                        }
                        @if is_open && !section.pages.is_empty() {
                            ul {
                                @for (name, page) in section.pages {
                                    li { a href=(page) aria-current=[(*page == path).then_some("page")] { (name) } }
                                }
                            }
                        }
                    }
                }
            }
            footer {
                span { "Rust " (VERSION) }
                a href="https://github.com/BestYohman/Listenarr" aria-label="Listenarr on GitHub" { (icon(Icon::GithubLogo)) }
            }
        }
    }
}

/// `path` is the address in the menu, and `tools` go on the bar above the page.
pub fn page(frame: &Frame, path: &str, title: &str, tools: &Markup, body: &Markup) -> Markup {
    html! {
        (DOCTYPE)
        html lang="en" {
            head { (head(title)) }
            body {
                a.skip href="#content" { "Skip to content" }
                header.top {
                    button #menu-button type="button" aria-expanded="false" aria-controls="menu" aria-label="Menu" {
                        (icon(Icon::List))
                    }
                    a.brand href="/" { img src="/assets/logo.svg" alt="" width="44" height="42"; "Listenarr" }
                    form.search role="search" action="/audiobooks" {
                        (icon(Icon::MagnifyingGlass))
                        input type="search" name="search" placeholder="Search your library..." aria-label="Search your audiobooks";
                    }
                    @if let Visitor::User { name, .. } = &frame.visitor {
                        form.out method="post" action="/logout" {
                            span { (name) }
                            button type="submit" aria-label="Sign out" title="Sign out" { (icon(Icon::SignOut)) }
                        }
                    }
                }
                (menu(frame, path))
                main #content tabindex="-1" {
                    div.toolbar { h1 { (title) } (tools) }
                    @if frame.look {
                        p.notice { "This one only shows your library. Nothing can be changed here." }
                    }
                    @if let Some(notice) = &frame.notice {
                        p.notice.problem[notice.is_problem] role=(if notice.is_problem { "alert" } else { "status" }) { (notice.text) }
                    }
                    div.page { (body) }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_the_section_of_a_page() {
        let open = |path| {
            MENU.iter()
                .filter(|section| is_in(section, path))
                .map(|section| section.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(open("/audiobooks/12"), ["Audiobooks"]);
        assert_eq!(open("/audiobooks?group=series"), ["Audiobooks"]);
        assert_eq!(open("/history"), ["Activity"]);
        assert_eq!(open("/wanted/cutoff"), ["Wanted"]);
        assert_eq!(open("/systematic"), Vec::<&str>::new());
        assert!(is_known("/settings"));
        assert!(!is_known("/nothing"));
    }
}
