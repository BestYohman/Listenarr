//! The Discord bot.

use crate::{App, error::Result, settings::Settings};

#[derive(Default)]
pub struct Bot;

impl Bot {
    pub fn again(&self) {}
}

pub fn state(_app: &App) -> String {
    "off".to_owned()
}

pub fn check(_settings: &Settings) -> Result<()> {
    Ok(())
}
