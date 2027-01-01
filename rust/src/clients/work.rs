//! Talking to the download clients.

use super::Client;
use crate::{App, error::{Error, Result}};

pub async fn test(_app: &App, _client: &Client) -> Result<String> {
    Err(Error::bad("Not here yet."))
}
