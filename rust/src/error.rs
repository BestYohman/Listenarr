//! What goes wrong while answering.

use std::borrow::Cow;

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;

type Message = Cow<'static, str>;

#[derive(Debug)]
pub enum Error {
    /// With the message for the caller.
    NotFound(Message),
    BadRequest(Message),
    /// What is asked does not fit with what is there.
    Conflict(Message),
    Internal(anyhow::Error),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

impl Error {
    pub fn not_found(message: impl Into<Message>) -> Self {
        Self::NotFound(message.into())
    }

    pub fn bad(message: impl Into<Message>) -> Self {
        Self::BadRequest(message.into())
    }

    pub fn conflict(message: impl Into<Message>) -> Self {
        Self::Conflict(message.into())
    }

    /// For the person. What went wrong inside is only for the log.
    pub fn message(&self) -> &str {
        match self {
            Self::NotFound(message) | Self::BadRequest(message) | Self::Conflict(message) => {
                message
            }
            Self::Internal(error) => {
                tracing::error!("{error:#}");
                "Something went wrong. The log says more."
            }
        }
    }

    pub fn status(&self) -> StatusCode {
        match self {
            Self::NotFound(_) => StatusCode::NOT_FOUND,
            Self::BadRequest(_) => StatusCode::BAD_REQUEST,
            Self::Conflict(_) => StatusCode::CONFLICT,
            Self::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl<E: Into<anyhow::Error>> From<E> for Error {
    fn from(error: E) -> Self {
        let error = error.into();
        // Another computer that does not answer is nothing that is wrong in here.
        match error.downcast_ref::<reqwest::Error>() {
            Some(error) => Self::bad(crate::http::explain(error)),
            None => Self::Internal(error),
        }
    }
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        (self.status(), Json(json!({ "message": self.message() }))).into_response()
    }
}
