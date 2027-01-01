//! Prowlarr.

use crate::{App, error::{Error, Result}};

pub async fn import(_app: &App, _url: &str, _key: Option<String>, _tag: Option<String>) -> Result<(usize, usize)> {
    Err(Error::bad("Not here yet."))
}
