//! Quality profiles.

use axum::{
    extract::{Path, State},
    response::{IntoResponse, Response},
};
use maud::{Markup, html};

use super::{add_card, card};
use crate::{
    Shared,
    error::Result,
    forms::{Fields, done, finish},
    icons::{Icon, icon},
    pages::{Frame, form, layout},
    profiles::{self, Draft},
};

const PAGE: &str = "/settings/profiles";

pub async fn list(State(app): State<Shared>, frame: Frame) -> Result<Markup> {
    let default = profiles::default_id(&app.db).await?;
    let mut all: Vec<_> = profiles::all(&app.db).await?.into_values().collect();
    all.sort_by_key(|profile| (default != Some(profile.id), profile.name.to_lowercase()));
    let body = html! {
        p { "A profile says which copies of a book are good, which is better, and when to stop looking for a better one." }
        ul.settings {
            @for profile in &all {
                @let good = profile.steps.iter().filter(|step| step.allowed).count();
                @let until = match (&profile.cutoff, profile.upgrades) {
                    (_, false) => "Keeps the first copy".to_owned(),
                    (Some(cutoff), true) => format!("Upgrades until {cutoff}"),
                    (None, true) => "Upgrades to the best".to_owned(),
                };
                (card(&format!("{PAGE}/{}", profile.id), &profile.name, &[
                    format!("{good} of {} qualities", profile.steps.len()),
                    until,
                    if default == Some(profile.id) { "For new books".to_owned() } else { String::new() },
                ].into_iter().filter(|line| !line.is_empty()).collect::<Vec<_>>(), true))
            }
            (add_card(&format!("{PAGE}/0"), "Add a profile"))
        }
    };
    Ok(layout::page(
        &frame,
        PAGE,
        "Quality Profiles",
        &html! {},
        &body,
    ))
}

fn page(frame: &Frame, draft: &Draft, problem: Option<&str>) -> Markup {
    let steps: Vec<(&str, &str)> = draft
        .qualities
        .iter()
        .map(|step| (step.quality.as_str(), step.quality.as_str()))
        .collect();
    layout::page(
        frame,
        PAGE,
        if draft.id == 0 {
            "Add a profile"
        } else {
            "Quality profile"
        },
        &html! {},
        &html! {
            form.settings-form method="post" action={ (PAGE) "/" (draft.id) } {
                (form::problem(problem))
                (form::text("name", "Name", &draft.name, ""))
                fieldset.steps {
                    legend { "Qualities, the best first" }
                    p.help { "Tick the ones you want. Move one up when it sounds better to you than the one above it." }
                    ol data-sort="" {
                        @for step in &draft.qualities {
                            li {
                                input type="hidden" name="step" value=(step.quality);
                                label.tick { input type="checkbox" name="allowed" value=(step.quality) checked[step.allowed]; span { (step.quality) } }
                                button type="button" data-move="up" aria-label={ "Move " (step.quality) " up" } { (icon(Icon::CaretUp)) }
                                button type="button" data-move="down" aria-label={ "Move " (step.quality) " down" } { (icon(Icon::CaretDown)) }
                            }
                        }
                    }
                }
                (form::tick("upgrades", "Replace a copy when a better one is found", draft.upgrade_allowed, ""))
                (form::select("cutoff", "Stop at", draft.cutoff_quality.as_deref().unwrap_or_default(),
                    std::iter::once(("", "The best that is ticked")).chain(steps), "Once a book has this, no better copy is looked for."))
                (form::text("formats", "Kinds of files", &draft.preferred_formats.join(", "), "Only these are good. Leave empty for all of them."))
                (form::text("languages", "Languages", &draft.preferred_languages.join(", "), "Leave empty for all of them."))
                (form::area("avoid", "Never with these words", &draft.must_not_contain.join("\n"), "One in each line."))
                (form::area("need", "Only with one of these words", &draft.must_contain.join("\n"), "One in each line."))
                (form::area("prefer", "Better with these words", &draft.preferred_words.join("\n"), "One in each line."))
                (form::number("minimum_size", "Smallest release, in MB", draft.minimum_size, "0 takes all."))
                (form::number("maximum_size", "Largest release, in MB", draft.maximum_size, "0 takes all."))
                (form::number("seeders", "Fewest people sharing a torrent", draft.minimum_seeders, ""))
                (form::number("age", "Oldest release, in days", draft.maximum_age, "0 takes all."))
                (form::number("score", "Lowest score", draft.minimum_score, "0 takes all."))
                (form::tick("newer", "Of two equal releases, take the newer one", draft.prefer_newer_releases, ""))
                (form::tick("default", "For new books", draft.is_default, ""))
                (form::buttons(PAGE, false, (draft.id != 0 && !draft.is_default).then_some("Remove this profile?")))
            }
        },
    )
}

pub async fn show(State(app): State<Shared>, frame: Frame, Path(id): Path<i64>) -> Result<Markup> {
    let draft = if id == 0 {
        Draft::default()
    } else {
        Draft::load(&app.db, id).await?
    };
    Ok(page(&frame, &draft, None))
}

fn typed(mut draft: Draft, fields: &Fields) -> Result<Draft> {
    draft.name = fields.text("name");
    let order: Vec<&str> = fields.all("step").collect();
    let allowed: Vec<&str> = fields.all("allowed").collect();
    for step in &mut draft.qualities {
        let place = order
            .iter()
            .position(|name| *name == step.quality)
            .unwrap_or(order.len());
        step.priority = i64::try_from(place)?;
        step.allowed = allowed.contains(&step.quality.as_str());
    }
    draft.qualities.sort_by_key(|step| step.priority);
    draft.upgrade_allowed = fields.is_ticked("upgrades");
    draft.cutoff_quality = fields.filled("cutoff");
    draft.preferred_formats = fields
        .words("formats")
        .iter()
        .map(|kind| kind.trim_start_matches('.').to_lowercase())
        .collect();
    draft.preferred_languages = fields.words("languages");
    draft.must_not_contain = fields.lines("avoid");
    draft.must_contain = fields.lines("need");
    draft.preferred_words = fields.lines("prefer");
    draft.minimum_size = fields.number_or("minimum_size", 0)?;
    draft.maximum_size = fields.number_or("maximum_size", 0)?;
    draft.minimum_seeders = fields.number_or("seeders", 0)?;
    draft.maximum_age = fields.number_or("age", 0)?;
    draft.minimum_score = fields.number_or("score", 0)?;
    draft.prefer_newer_releases = fields.is_ticked("newer");
    draft.is_default = fields.is_ticked("default");
    Ok(draft)
}

pub async fn save(
    State(app): State<Shared>,
    frame: Frame,
    Path(id): Path<i64>,
    fields: Fields,
) -> Result<Response> {
    if fields.get("do") == Some("delete") {
        return Ok(finish(PAGE, profiles::remove(&app.db, id).await, |()| {
            "The profile is removed.".to_owned()
        }));
    }
    let saved = if id == 0 {
        Draft::default()
    } else {
        Draft::load(&app.db, id).await?
    };
    let draft = typed(saved, &fields)?;
    Ok(match draft.clone().save(&app.db).await {
        Ok(_) => {
            app.changed();
            done(PAGE, format!("{} is saved.", draft.name))
        }
        Err(error) => page(&frame, &draft, Some(error.message())).into_response(),
    })
}
