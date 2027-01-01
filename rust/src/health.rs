//! What somebody should know about, and where it can be put right.

use axum::{Json, extract::State};
use serde::Serialize;

use crate::{
    Shared, abook, clients, dates::Moment, disk, error::Result, folders, indexers, profiles,
    settings::Upgrades, text,
};

/// With less room than this, downloads soon fail.
const LITTLE: u64 = 5 << 30;

#[derive(Clone, Debug, Serialize)]
pub struct Problem {
    /// Nothing works until this is put right.
    #[serde(rename = "isError")]
    pub is_error: bool,
    pub message: String,
    pub link: &'static str,
}

pub async fn problems(app: &Shared) -> Result<Vec<Problem>> {
    let mut all: Vec<Problem> = Vec::new();
    let mut add = |is_error: bool, message: String, link: &'static str| {
        all.push(Problem {
            is_error,
            message,
            link,
        })
    };
    let roots = folders::all(&app.db).await?;
    if roots.is_empty() {
        add(
            true,
            "There is no library folder yet, so nothing can be added or imported.".into(),
            "/settings/folders",
        );
    }
    for root in &roots {
        if !root.is_there() {
            add(
                true,
                format!(
                    "The library folder \"{}\" ({}) cannot be reached.",
                    root.name, root.path
                ),
                "/settings/folders",
            );
        } else if let Some((free, _)) = disk::room(root.folder()).filter(|(free, _)| *free < LITTLE)
        {
            add(
                false,
                format!(
                    "Only {} are free in \"{}\".",
                    text::size(i64::try_from(free).unwrap_or(0)),
                    root.name
                ),
                "/system",
            );
        }
    }
    if profiles::default_id(&app.db).await?.is_none() {
        add(
            true,
            "There is no default quality profile, so books cannot be added.".into(),
            "/settings/profiles",
        );
    }
    let indexers = indexers::all(&app.db).await?;
    if !indexers
        .iter()
        .any(|indexer| indexer.is_enabled && indexer.enable_automatic_search)
    {
        add(
            false,
            "No indexer is searched by itself, so nothing is found.".into(),
            "/settings/indexers",
        );
    }
    for (name, left) in app.rests.all(&indexers) {
        add(
            false,
            format!(
                "{name} asked Listenarr to slow down. It is searched again {}.",
                crate::search::in_words(left)
            ),
            "/settings/indexers",
        );
    }
    let clients = clients::all(&app.db).await?;
    if !clients.iter().any(|client| client.is_enabled) {
        add(
            false,
            "No download program is set up, so nothing can be downloaded.".into(),
            "/settings/clients",
        );
    }
    for problem in app.monitor.problems().into_values() {
        add(
            true,
            format!("A download program does not answer. {problem}"),
            "/settings/clients",
        );
    }
    if abook::indexer(&app.db).await?.is_some()
        && let Some(problem) = app.abook.budget.usage(Moment::now()).problem
    {
        add(false, problem, "/settings/abook");
    }
    let upgrades = Upgrades::load(app);
    for bin in upgrades.bins().filter(|bin| !bin.is_dir()) {
        add(
            false,
            format!(
                "The recycle bin {} cannot be reached. Replaced copies stay beside their books.",
                bin.display()
            ),
            "/settings/general",
        );
    }
    for (folder, name) in [
        (upgrades.watched(), "folder for failed books"),
        (upgrades.auto_import(), "automatic import folder"),
    ] {
        if let Some(folder) = folder.filter(|folder| !folder.is_dir()) {
            add(
                false,
                format!("The {name} {} cannot be reached.", folder.display()),
                "/settings/general",
            );
        }
    }
    let gone = app.scans.report().gone;
    if let Some((_, first)) = gone.first() {
        let count = text::count(gone.len(), "book", "books");
        add(
            false,
            format!(
                "The files of {count} are gone, such as \"{first}\". Open the book and press Refresh when that is right."
            ),
            "/library-import",
        );
    }
    Ok(all)
}

pub async fn index(State(app): State<Shared>) -> Result<Json<Vec<Problem>>> {
    Ok(Json(problems(&app).await?))
}
