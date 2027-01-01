//! Signing in.

use axum::{
    Extension,
    extract::{Query, State},
    response::{IntoResponse, Redirect, Response},
};
use maud::{Markup, html};
use serde::Deserialize;

use super::layout;
use crate::{
    Shared,
    auth::{Visitor, safe_return},
};

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Back {
    return_to: Option<String>,
}

pub async fn show(
    State(app): State<Shared>,
    Extension(visitor): Extension<Visitor>,
    Query(back): Query<Back>,
) -> Response {
    let back = safe_return(back.return_to.as_deref());
    if visitor != Visitor::Nobody || !app.config.requires_sign_in() {
        return Redirect::to(back).into_response();
    }
    page("", back, None).into_response()
}

pub fn page(username: &str, back: &str, problem: Option<&str>) -> Markup {
    layout::bare(
        "Sign in",
        &html! {
            main.sign-in {
                img src="/assets/logo.svg" alt="" width="76" height="73";
                h1 { "Sign in to Listenarr" }
                form method="post" action="/login" {
                    @if let Some(problem) = problem { p.problem #problem role="alert" { (problem) } }
                    input type="hidden" name="returnTo" value=(back);
                    label for="username" { "Username" }
                    input #username name="username" value=(username) autocomplete="username" required
                        autofocus[username.is_empty()] spellcheck="false" autocapitalize="none";
                    label for="password" { "Password" }
                    input #password type="password" name="password" autocomplete="current-password" required
                        autofocus[!username.is_empty()] aria-describedby=[problem.map(|_| "problem")];
                    label.tick { input type="checkbox" name="rememberMe"; "Stay signed in for 30 days" }
                    button.button.primary type="submit" { "Sign in" }
                }
            }
        },
    )
}
