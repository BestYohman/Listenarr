//! How this program is doing.

use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use crate::{
    App, Shared,
    error::{Error, Result},
    memory, text,
};

pub const VERSION: &str = match option_env!("LISTENARR_BUILD") {
    Some(build) => build,
    None => "development",
};

pub struct Info {
    pub system: String,
    pub memory: Option<u64>,
    pub uptime: String,
    pub database: i64,
}

pub async fn info(app: &App) -> Result<Info> {
    let database: i64 = sqlx::query_scalar(
        "SELECT page_count * page_size FROM pragma_page_count(), pragma_page_size()",
    )
    .fetch_one(&app.db)
    .await?;
    Ok(Info {
        system: format!("{} ({})", std::env::consts::OS, std::env::consts::ARCH),
        memory: memory::used(),
        uptime: uptime(app.started.elapsed().as_secs()),
        database,
    })
}

fn uptime(seconds: u64) -> String {
    let (days, hours, minutes) = (seconds / 86_400, seconds / 3600 % 24, seconds / 60 % 60);
    let part =
        |number: u64, name: &str| format!("{number} {name}{}", if number == 1 { "" } else { "s" });
    match (days, hours) {
        (0, 0) => part(minutes, "minute"),
        (0, _) => format!("{}, {}", part(hours, "hour"), part(minutes, "minute")),
        _ => format!("{}, {}", part(days, "day"), part(hours, "hour")),
    }
}

pub async fn config(State(app): State<Shared>) -> Json<Value> {
    Json(app.config.answer())
}

pub async fn change_config(
    State(app): State<Shared>,
    Json(changes): Json<Value>,
) -> Result<Json<Value>> {
    let wants_sign_in =
        crate::json::find(&changes, "authenticationRequired").is_some_and(|value| {
            value.as_bool().unwrap_or_else(|| {
                value
                    .as_str()
                    .is_some_and(|word| word.eq_ignore_ascii_case("true"))
            })
        });
    if wants_sign_in && crate::auth::admins(&app.db).await?.is_empty() {
        return Err(Error::bad(
            "Cannot enable the login screen: no admin user exists.",
        ));
    }
    if !changes.is_object() {
        return Err(Error::bad(
            "Startup configuration body must be a JSON object.",
        ));
    }
    app.config.change(&changes)?;
    Ok(Json(app.config.answer()))
}

pub async fn new_key(State(app): State<Shared>) -> Result<Json<Value>> {
    Ok(Json(json!({ "apiKey": app.config.change_api_key()? })))
}

pub async fn show(State(app): State<Shared>) -> Result<Json<Value>> {
    let info = info(&app).await?;
    let used = info.memory.unwrap_or(0);
    Ok(Json(json!({
        "version": VERSION,
        "operatingSystem": info.system,
        "runtime": "Rust",
        "uptime": info.uptime,
        "memory": {
            "usedBytes": used,
            "usedFormatted": text::size(i64::try_from(used).unwrap_or(0)),
        },
    })))
}

pub async fn ready(State(app): State<Shared>) -> Response {
    let works = sqlx::query_scalar::<_, i64>("SELECT 1")
        .fetch_one(&app.db)
        .await
        .is_ok();
    let status = if works {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    let body = Json(json!({
        "isReady": works,
        "status": if works { "ready" } else { "not ready" },
        "databaseConnected": works,
        // Without both of these, the program does not start.
        "migrationsCurrent": true,
        "filesystemReady": true,
        "filesystemStatus": "Ready",
    }));
    (status, body).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_long_it_runs() {
        assert_eq!(uptime(59), "0 minutes");
        assert_eq!(uptime(3660), "1 hour, 1 minute");
        assert_eq!(uptime(180_000), "2 days, 2 hours");
    }
}
