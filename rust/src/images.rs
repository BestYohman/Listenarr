//! The covers that the C# version has downloaded. This version does not download any yet.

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
