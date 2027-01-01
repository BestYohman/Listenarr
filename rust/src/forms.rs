//! What people send from the pages, and what they are told afterwards.

use axum::{
    extract::{FromRequest, Request},
    http::{HeaderMap, HeaderValue, header},
    middleware::Next,
    response::{IntoResponse, Redirect, Response},
};

use crate::error::{Error, Result};

/// The fields of a form. One name can be there more than once.
#[derive(Clone, Debug, Default)]
pub struct Fields(Vec<(String, String)>);

impl<S: Send + Sync> FromRequest<S> for Fields {
    type Rejection = Response;

    async fn from_request(request: Request, state: &S) -> std::result::Result<Self, Response> {
        let axum::Form(fields) = axum::Form::<Vec<(String, String)>>::from_request(request, state)
            .await
            .map_err(IntoResponse::into_response)?;
        Ok(Self(fields))
    }
}

impl Fields {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(known, _)| known == name)
            .map(|(_, value)| value.trim())
    }

    pub fn text(&self, name: &str) -> String {
        self.get(name).unwrap_or_default().to_owned()
    }

    /// Nothing when the field is empty.
    pub fn filled(&self, name: &str) -> Option<String> {
        self.get(name)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    }

    /// A box that is not ticked is not sent at all.
    pub fn is_ticked(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    pub fn number(&self, name: &str) -> Result<i64> {
        let text = self.get(name).unwrap_or_default();
        text.parse()
            .map_err(|_| Error::bad(format!("\"{text}\" is not a whole number.")))
    }

    pub fn number_or(&self, name: &str, other: i64) -> Result<i64> {
        if self.filled(name).is_none() {
            Ok(other)
        } else {
            self.number(name)
        }
    }

    pub fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> {
        self.0
            .iter()
            .filter(move |(known, _)| known == name)
            .map(|(_, value)| value.trim())
    }

    pub fn numbers(&self, name: &str) -> Vec<i64> {
        self.all(name)
            .filter_map(|value| value.parse().ok())
            .collect()
    }

    /// Words with commas or new lines between them.
    pub fn words(&self, name: &str) -> Vec<String> {
        words(self.get(name).unwrap_or_default())
    }

    /// One in each line, for names that can have a comma.
    pub fn lines(&self, name: &str) -> Vec<String> {
        self.get(name)
            .unwrap_or_default()
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect()
    }
}

pub fn words(text: &str) -> Vec<String> {
    text.split([',', '\n'])
        .map(str::trim)
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

const COOKIE: &str = "listenarr_notice";

/// What the next page says at the top, once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub is_problem: bool,
    pub text: String,
}

fn read_notice(headers: &HeaderMap) -> Option<Notice> {
    let text = crate::auth::cookie(headers, COOKIE)?;
    let text = urlencoding::decode(text).ok()?;
    let (kind, text) = text.split_once(':')?;
    Some(Notice {
        is_problem: kind == "problem",
        text: text.to_owned(),
    })
}

/// Goes to a page that says what happened.
pub fn go(to: &str, notice: &Notice) -> Response {
    let kind = if notice.is_problem { "problem" } else { "done" };
    let text: String = notice.text.chars().take(600).collect();
    let cookie = format!(
        "{COOKIE}={}; Path=/; Max-Age=60; HttpOnly; SameSite=Strict",
        urlencoding::encode(&format!("{kind}:{text}"))
    );
    let mut response = Redirect::to(to).into_response();
    if let Ok(cookie) = HeaderValue::from_str(&cookie) {
        response.headers_mut().append(header::SET_COOKIE, cookie);
    }
    response
}

pub fn done(to: &str, text: impl Into<String>) -> Response {
    go(
        to,
        &Notice {
            is_problem: false,
            text: text.into(),
        },
    )
}

pub fn problem(to: &str, error: &Error) -> Response {
    go(
        to,
        &Notice {
            is_problem: true,
            text: error.message().to_owned(),
        },
    )
}

/// For buttons: back to the page, with what came out.
pub fn finish<T>(to: &str, result: Result<T>, text: impl FnOnce(T) -> String) -> Response {
    match result {
        Ok(value) => done(to, text(value)),
        Err(error) => problem(to, &error),
    }
}

/// Gives the notice to the page, and forgets it once it was shown.
pub async fn notices(mut request: Request, next: Next) -> Response {
    let notice = read_notice(request.headers());
    let has_notice = notice.is_some();
    request.extensions_mut().insert(notice);
    let mut response = next.run(request).await;
    let is_page = response
        .headers()
        .get(header::CONTENT_TYPE)
        .is_some_and(|kind| kind.as_bytes().starts_with(b"text/html"));
    if has_notice && is_page {
        let gone = format!("{COOKIE}=; Path=/; Max-Age=0; HttpOnly; SameSite=Strict");
        if let Ok(gone) = HeaderValue::from_str(&gone) {
            response.headers_mut().append(header::SET_COOKIE, gone);
        }
    }
    response
}
