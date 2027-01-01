//! Where to tell people what happens.

use axum::{
    extract::{Path, State},
    response::{IntoResponse, Response},
};
use maud::{Markup, html};

use super::{add_card, card};
use crate::{
    Shared,
    error::{Error, Result},
    forms::{Fields, done, finish},
    notify,
    pages::{Frame, form, layout},
    settings::{Settings, Webhook},
};

const PAGE: &str = "/settings/notifications";

pub async fn list(State(app): State<Shared>, frame: Frame) -> Result<Markup> {
    let settings = Settings::load(&app.db).await?;
    let body = html! {
        ul.settings {
            @for hook in settings.webhooks.iter().flatten() {
                @let triggers: Vec<String> = notify::TRIGGERS.iter().filter(|(name, _)| hook.triggers.iter().any(|known| known == name)).map(|(_, label)| (*label).to_owned()).collect();
                (card(&format!("{PAGE}/{}", hook.id), &hook.name, &[hook.kind.clone(), triggers.join(", ")], hook.is_enabled))
            }
            (add_card(&format!("{PAGE}/new"), "Add a notification"))
        }
    };
    Ok(layout::page(
        &frame,
        PAGE,
        "Notifications",
        &html! {},
        &body,
    ))
}

fn page(frame: &Frame, hook: &Webhook, is_new: bool, told: Option<(bool, &str)>) -> Markup {
    layout::page(
        frame,
        PAGE,
        "Notification",
        &html! {},
        &html! {
            form.settings-form method="post" action={ (PAGE) "/" (if is_new { "new" } else { &hook.id }) } {
                @if let Some((worked, text)) = told {
                    @if worked { p.worked role="status" { (text) } } @else { (form::problem(Some(text))) }
                }
                (form::text("name", "Name", &hook.name, ""))
                (form::tick("enabled", "Send these", hook.is_enabled, ""))
                (form::select("kind", "To", &hook.kind, notify::KINDS.iter().map(|kind| (*kind, *kind)), ""))
                (form::secret("url", "Address", !hook.url.is_empty(), "The webhook address of the service. It is like a password."))
                fieldset {
                    legend { "When" }
                    @for (name, label) in notify::TRIGGERS {
                        label.tick { input type="checkbox" name="trigger" value=(name) checked[hook.triggers.iter().any(|known| known == name)]; span { (label) } }
                    }
                }
                (form::buttons(PAGE, true, (!is_new).then_some("Remove this notification?")))
            }
        },
    )
}

fn find(settings: &Settings, id: &str) -> Result<Webhook> {
    if id == "new" {
        let triggers = notify::TRIGGERS
            .iter()
            .map(|(name, _)| (*name).to_owned())
            .collect();
        return Ok(Webhook {
            kind: "Discord".to_owned(),
            triggers,
            ..Webhook::default()
        });
    }
    let found = settings
        .webhooks
        .iter()
        .flatten()
        .find(|hook| hook.id == id);
    found
        .cloned()
        .ok_or_else(|| Error::not_found("There is no such notification"))
}

pub async fn show(
    State(app): State<Shared>,
    frame: Frame,
    Path(id): Path<String>,
) -> Result<Markup> {
    Ok(page(
        &frame,
        &find(&Settings::load(&app.db).await?, &id)?,
        id == "new",
        None,
    ))
}

pub async fn save(
    State(app): State<Shared>,
    frame: Frame,
    Path(id): Path<String>,
    fields: Fields,
) -> Result<Response> {
    let mut settings = Settings::load(&app.db).await?;
    let mut hook = find(&settings, &id)?;
    let mut hooks = settings.webhooks.take().unwrap_or_default();
    if fields.get("do") == Some("delete") {
        hooks.retain(|known| known.id != id);
        settings.webhooks = Some(hooks);
        return Ok(finish(PAGE, settings.save(&app.db).await, |()| {
            "The notification is removed.".to_owned()
        }));
    }
    hook.name = fields.text("name");
    hook.kind = fields.text("kind");
    hook.is_enabled = fields.is_ticked("enabled");
    hook.triggers = fields.all("trigger").map(str::to_owned).collect();
    if let Some(url) = fields.filled("url") {
        hook.url = url;
    }
    if hook.name.is_empty() {
        hook.name.clone_from(&hook.kind);
    }
    let is_new = id == "new";
    if let Err(error) = notify::check(&hook) {
        return Ok(page(&frame, &hook, is_new, Some((false, error.message()))).into_response());
    }
    if fields.get("do") == Some("test") {
        let result = notify::test(&app, &hook).await;
        let told = result.map_or_else(
            |error| (false, error.message().to_owned()),
            |()| (true, "Sent. Look if it arrived.".to_owned()),
        );
        return Ok(page(&frame, &hook, is_new, Some((told.0, &told.1))).into_response());
    }
    match hooks.iter_mut().find(|known| known.id == hook.id) {
        Some(known) => known.clone_from(&hook),
        None => hooks.push(hook.clone()),
    }
    settings.webhooks = Some(hooks);
    settings.enable_notifications = true;
    Ok(match settings.save(&app.db).await {
        Ok(()) => done(PAGE, format!("{} is saved.", hook.name)),
        Err(error) => page(&frame, &hook, is_new, Some((false, error.message()))).into_response(),
    })
}
