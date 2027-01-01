//! The programs that download, and where their folders are on this computer.

use axum::{
    extract::{Path, Query, State},
    response::{IntoResponse, Response},
};
use maud::{Markup, html};
use serde::Deserialize;

use super::{add_card, card};
use crate::{
    Shared,
    clients::{self, AFTERWARDS, Client, KINDS},
    error::{Error, Result},
    forms::{Fields, done, finish},
    mappings::{self, Mapping},
    pages::{Frame, form, layout},
};

const PAGE: &str = "/settings/clients";

pub async fn list(State(app): State<Shared>, frame: Frame) -> Result<Markup> {
    let all = clients::all(&app.db).await?;
    let mappings = mappings::all(&app.db).await?;
    let body = html! {
        ul.settings {
            @for client in &all { (card(&format!("{PAGE}/{}", client.id), &client.name, &[client.address()], client.is_enabled)) }
            @for (kind, label, _) in KINDS { (add_card(&format!("{PAGE}/new?kind={kind}"), &format!("Add {label}"))) }
        }
        h2 { "Folders that are called something else here" }
        p { "Only needed when a download client runs on another computer or in a container, and names its folders in its own way." }
        ul.settings {
            @for mapping in &mappings {
                @let client = all.iter().find(|client| client.id == mapping.download_client_id).map_or("A client that is gone", |client| &client.name);
                (card(&format!("/settings/mappings/{}", mapping.id), client, &[mapping.remote_path.clone(), format!("is {}", mapping.local_path)], true))
            }
            @if !all.is_empty() { (add_card("/settings/mappings/0", "Add a folder")) }
        }
    };
    Ok(layout::page(
        &frame,
        PAGE,
        "Download Clients",
        &html! {},
        &body,
    ))
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct New {
    kind: String,
}

fn page(frame: &Frame, client: &Client, told: Option<(bool, &str)>) -> Markup {
    let (kind, label, port) = KINDS
        .iter()
        .find(|(kind, ..)| client.is(kind))
        .unwrap_or(&KINDS[0]);
    let id = if client.id.is_empty() {
        "new"
    } else {
        &client.id
    };
    let uses_key = *kind == "sabnzbd";
    layout::page(
        frame,
        PAGE,
        label,
        &html! {},
        &html! {
            form.settings-form method="post" action={ (PAGE) "/" (id) } {
                @if let Some((worked, text)) = told {
                    @if worked { p.worked role="status" { (text) } } @else { (form::problem(Some(text))) }
                }
                input type="hidden" name="kind" value=(kind);
                (form::text("name", "Name", &client.name, ""))
                (form::tick("enabled", "Use this client", client.is_enabled, ""))
                (form::text("host", "Computer", &client.host, "localhost, or the name or address of another computer."))
                (form::number("port", "Port", if client.port == 0 { *port } else { client.port }, ""))
                (form::tick("ssl", "It uses https", client.use_ssl, ""))
                (form::text("urlBase", "Path", client.setting("urlBase").as_deref().unwrap_or_default(), "Only when it is not at the top, such as /sabnzbd."))
                @if uses_key {
                    (form::secret("apiKey", "API key", client.setting("apiKey").is_some(), "In SABnzbd under Config, General."))
                }
                @if *kind != "deluge" {
                    (form::text("username", "Username", &client.username, if uses_key { "Only when SABnzbd asks for one." } else { "" }))
                }
                (form::secret("password", "Password", !client.password.is_empty(), ""))
                (form::text("category", if *kind == "deluge" { "Label" } else { "Category" }, client.category().as_deref().unwrap_or("audiobooks"),
                    "Listenarr only looks at downloads with this, and leaves everything else alone."))
                (form::text("recentPriority", "Priority", client.setting("recentPriority").as_deref().unwrap_or_default(), "Leave empty for the usual one."))
                (form::select("afterwards", "When its book is in the library", &client.remove_completed_downloads, AFTERWARDS, if client.is_torrent() {
                    "A torrent that is removed is not shared any more."
                } else { "" }))
                (form::buttons(PAGE, true, (id != "new").then_some("Remove this client? What it downloads goes on.")))
            }
        },
    )
}

pub async fn show(
    State(app): State<Shared>,
    frame: Frame,
    Path(id): Path<String>,
    Query(new): Query<New>,
) -> Result<Markup> {
    let client = if id == "new" {
        let (kind, label, port) = KINDS
            .iter()
            .find(|(kind, ..)| *kind == new.kind)
            .unwrap_or(&KINDS[0]);
        Client {
            kind: (*kind).to_owned(),
            name: (*label).to_owned(),
            port: *port,
            ..Client::default()
        }
    } else {
        clients::one(&app.db, &id)
            .await?
            .ok_or_else(|| Error::not_found("Download client not found"))?
    };
    Ok(page(&frame, &client, None))
}

pub async fn save(
    State(app): State<Shared>,
    frame: Frame,
    Path(id): Path<String>,
    fields: Fields,
) -> Result<Response> {
    if fields.get("do") == Some("delete") {
        return Ok(finish(PAGE, clients::remove(&app.db, &id).await, |_| {
            "The client is removed.".to_owned()
        }));
    }
    let mut client = clients::one(&app.db, &id).await?.unwrap_or_default();
    client.kind = fields.text("kind");
    client.name = fields.text("name");
    client.host = fields.text("host");
    client.port = fields.number("port")?;
    client.use_ssl = fields.is_ticked("ssl");
    client.is_enabled = fields.is_ticked("enabled");
    client.username = fields.text("username");
    if let Some(password) = fields.filled("password") {
        client.password = password;
    }
    client.remove_completed_downloads = fields.text("afterwards");
    for name in ["urlBase", "category", "recentPriority", "apiKey"] {
        match fields.filled(name) {
            Some(value) => {
                client.settings.insert(name.to_owned(), value.into());
            }
            None if name == "apiKey" => {}
            None => {
                client.settings.remove(name);
            }
        }
    }
    if fields.get("do") == Some("test") {
        let result = match client.clone().complete(&app.db).await {
            Ok(complete) => crate::clients::work::test(&complete).await,
            Err(error) => Err(error),
        };
        let told = result.map_or_else(
            |error| (false, error.message().to_owned()),
            |text| (true, text),
        );
        return Ok(page(&frame, &client, Some((told.0, &told.1))).into_response());
    }
    Ok(match client.clone().save(&app.db).await {
        Ok(_) => done(PAGE, format!("{} is saved.", client.name)),
        Err(error) => page(&frame, &client, Some((false, error.message()))).into_response(),
    })
}

fn mapping_page(
    frame: &Frame,
    mapping: &Mapping,
    clients: &[Client],
    problem: Option<&str>,
) -> Markup {
    layout::page(
        frame,
        PAGE,
        "Folder of a client",
        &html! {},
        &html! {
            form.settings-form method="post" action={ "/settings/mappings/" (mapping.id) } {
                (form::problem(problem))
                (form::select("client", "Download client", &mapping.download_client_id, clients.iter().map(|client| (client.id.as_str(), client.name.as_str())), ""))
                (form::text("remote", "The client calls it", &mapping.remote_path, "Such as /downloads."))
                (form::folder("local", "Here it is", &mapping.local_path, "The same folder, as this computer reaches it."))
                (form::buttons(PAGE, false, (mapping.id != 0).then_some("Remove this folder?")))
            }
        },
    )
}

pub async fn mapping(
    State(app): State<Shared>,
    frame: Frame,
    Path(id): Path<i64>,
) -> Result<Markup> {
    let mapping = mappings::all(&app.db)
        .await?
        .into_iter()
        .find(|mapping| mapping.id == id)
        .unwrap_or_default();
    Ok(mapping_page(
        &frame,
        &mapping,
        &clients::all(&app.db).await?,
        None,
    ))
}

pub async fn save_mapping(
    State(app): State<Shared>,
    frame: Frame,
    Path(id): Path<i64>,
    fields: Fields,
) -> Result<Response> {
    if fields.get("do") == Some("delete") {
        return Ok(finish(PAGE, mappings::remove(&app.db, id).await, |()| {
            "Removed.".to_owned()
        }));
    }
    let mapping = Mapping {
        id,
        download_client_id: fields.text("client"),
        remote_path: fields.text("remote"),
        local_path: fields.text("local"),
        ..Mapping::default()
    };
    Ok(match mapping.clone().save(&app.db).await {
        Ok(_) => done(PAGE, "Saved."),
        Err(error) => mapping_page(
            &frame,
            &mapping,
            &clients::all(&app.db).await?,
            Some(error.message()),
        )
        .into_response(),
    })
}
