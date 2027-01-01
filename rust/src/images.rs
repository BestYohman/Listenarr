//! The covers, which are kept in `config/cache/images`.

use std::path::PathBuf;

use axum::{
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};

use crate::{
    App, Shared,
    error::{Error, Result},
};

const FOLDERS: [&str; 4] = ["library", "authors", "series", "temp"];
const KINDS: [&str; 6] = ["jpg", "jpeg", "png", "webp", "gif", "svg"];

/// The name of the file of a cover, or `None` when it could lead out of its folder.
fn file_name(identifier: &str) -> Option<String> {
    if identifier.len() > 256 || identifier.contains(['/', '\\', '\0']) {
        return None;
    }
    let name = identifier
        .split(|letter: char| letter.is_control() || "<>:\"|?*".contains(letter))
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("_");
    let name = name.trim().to_owned();
    (!name.is_empty() && name != "." && name != "..").then_some(name)
}

async fn find(app: &App, identifier: &str) -> Option<(PathBuf, &'static str)> {
    let name = file_name(identifier)?;
    let images = app
        .config
        .root()
        .join("config")
        .join("cache")
        .join("images");
    for folder in FOLDERS {
        for kind in KINDS {
            let path = images.join(folder).join(format!("{name}.{kind}"));
            if tokio::fs::try_exists(&path).await.unwrap_or(false) {
                return Some((path, kind));
            }
        }
    }
    None
}

/// The name of a cover in an address that one of the versions gave it.
pub fn identifier(address: &str) -> Option<String> {
    if let Some(name) = address.strip_prefix("/api/v1/images/") {
        return Some(urlencoding::decode(name).ok()?.into_owned());
    }
    let (folder, name) = address
        .strip_prefix("/config/cache/images/")?
        .split_once('/')?;
    FOLDERS.contains(&folder).then(|| {
        name.rsplit_once('.')
            .map_or(name, |(name, _)| name)
            .to_owned()
    })
}

pub async fn is_there(app: &App, address: &str) -> bool {
    match identifier(address) {
        Some(name) => find(app, &name).await.is_some(),
        None => false,
    }
}

/// Fetches a picture from the internet and keeps it. Returns its new address, which the C# version understands too.
pub async fn keep(app: &App, folder: &str, identifier: &str, address: &str) -> Result<String> {
    let name = file_name(identifier).ok_or_else(|| Error::bad("This name cannot be kept."))?;
    let response = crate::http::get_public(address).await?;
    let is_picture = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|kind| kind.to_str().ok())
        .is_some_and(|kind| {
            matches!(
                kind.split(';').next().unwrap_or_default().trim(),
                "image/jpeg" | "image/jpg" | "image/png" | "image/webp" | "image/gif"
            )
        });
    if !is_picture {
        return Err(Error::bad("This address does not lead to a picture."));
    }
    let bytes = crate::http::read(response, 15 << 20).await?;
    let place = app.config.in_config("cache").join("images").join(folder);
    tokio::fs::create_dir_all(&place).await?;
    let partial = place.join(format!("{name}.jpg.partial"));
    tokio::fs::write(&partial, &bytes).await?;
    tokio::fs::rename(&partial, place.join(format!("{name}.jpg"))).await?;
    Ok(format!(
        "/config/cache/images/{folder}/{}.jpg",
        urlencoding::encode(&name)
    ))
}

/// Removes a cover that no book uses any more.
pub async fn forget(app: &App, identifier: &str) {
    while let Some((path, _)) = find(app, identifier).await {
        if let Err(error) = tokio::fs::remove_file(&path).await {
            tracing::warn!("{} could not be removed: {error}", path.display());
            return;
        }
    }
}

pub async fn delete(State(app): State<Shared>, Path(identifier): Path<String>) -> StatusCode {
    forget(&app, &identifier).await;
    StatusCode::NO_CONTENT
}

pub async fn show(State(app): State<Shared>, Path(identifier): Path<String>) -> Result<Response> {
    if file_name(&identifier).is_none() {
        return Err(Error::bad("Invalid identifier"));
    }
    let Some((path, kind)) = find(&app, &identifier).await else {
        // Not kept for long: the cover can still arrive.
        return Ok((
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "image/svg+xml"),
                (header::CACHE_CONTROL, "private, max-age=300"),
            ],
            include_str!("../assets/no-cover.svg"),
        )
            .into_response());
    };
    let bytes = tokio::fs::read(path).await?;
    let kind = mime_guess::from_ext(kind)
        .first_or_octet_stream()
        .to_string();
    Ok((
        [
            (header::CONTENT_TYPE, kind),
            (header::CACHE_CONTROL, "private, max-age=86400".to_owned()),
            // A cover is only ever a picture, even one that is an SVG with a script in it.
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; style-src 'unsafe-inline'".to_owned(),
            ),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
        ],
        bytes,
    )
        .into_response())
}

/// The address that the C# version writes into the database.
pub async fn show_kept(
    state: State<Shared>,
    Path((_, file)): Path<(String, String)>,
) -> Result<Response> {
    let name = file
        .rsplit_once('.')
        .map_or(file.as_str(), |(name, _)| name)
        .to_owned();
    show(state, Path(name)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_in_its_folder() {
        assert_eq!(file_name("B0TEST0001").as_deref(), Some("B0TEST0001"));
        assert_eq!(file_name("Who? Me").as_deref(), Some("Who_ Me"));
        for bad in ["", "..", "../config", "a/b", "a\\b", "?"] {
            assert_eq!(file_name(bad), None, "{bad}");
        }
    }
}
