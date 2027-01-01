//! Asking for books in Discord.

use axum::{
    extract::State,
    response::{IntoResponse, Response},
};
use maud::{Markup, html};

use crate::{
    Shared, discord,
    error::Result,
    forms::{Fields, done},
    pages::{Frame, form, layout},
    settings::Settings,
};

const PAGE: &str = "/settings/discord";

fn page(frame: &Frame, settings: &Settings, state: &str, problem: Option<&str>) -> Markup {
    let text = |value: &Option<String>| value.clone().unwrap_or_default();
    layout::page(
        frame,
        PAGE,
        "Discord Bot",
        &html! {},
        &html! {
            p { "People in your Discord can ask for a book with a command. It is added to your library and searched." }
            p.help { "Right now: " (state) }
            form.settings-form method="post" action=(PAGE) {
                (form::problem(problem))
                (form::tick("enabled", "Use the bot", settings.discord_bot_enabled, ""))
                (form::text("application", "Application ID", &text(&settings.discord_application_id), "From the Discord developer page of your bot."))
                (form::secret("token", "Bot token", settings.discord_bot_token.as_deref().is_some_and(|token| !token.is_empty()), ""))
                (form::text("guild", "Server ID", &text(&settings.discord_guild_id), "With this, the command is there at once. Without, it can take an hour."))
                (form::text("channel", "Channel ID", &text(&settings.discord_channel_id), "Only answer in this channel. Leave empty for all."))
                (form::text("group", "Command", &text(&settings.discord_command_group_name), "As in /request audiobook."))
                (form::text("subcommand", "Second word", &text(&settings.discord_command_subcommand_name), ""))
                (form::buttons(PAGE, false, None))
            }
        },
    )
}

pub async fn show(State(app): State<Shared>, frame: Frame) -> Result<Markup> {
    Ok(page(
        &frame,
        &Settings::load(&app.db).await?,
        &discord::state(&app),
        None,
    ))
}

pub async fn save(State(app): State<Shared>, frame: Frame, fields: Fields) -> Result<Response> {
    let mut settings = Settings::load(&app.db).await?;
    settings.discord_bot_enabled = fields.is_ticked("enabled");
    settings.discord_application_id = fields.filled("application");
    settings.discord_guild_id = fields.filled("guild");
    settings.discord_channel_id = fields.filled("channel");
    settings.discord_command_group_name = fields.filled("group");
    settings.discord_command_subcommand_name = fields.filled("subcommand");
    if let Some(token) = fields.filled("token") {
        settings.discord_bot_token = Some(token);
    }
    let result = match discord::check(&settings) {
        Ok(()) => settings.save(&app.db).await,
        Err(error) => Err(error),
    };
    Ok(match result {
        Ok(()) => {
            app.discord.again();
            done(PAGE, "Saved.")
        }
        Err(error) => page(
            &frame,
            &settings,
            &discord::state(&app),
            Some(error.message()),
        )
        .into_response(),
    })
}
