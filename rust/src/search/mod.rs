//! Searching the indexers.

use crate::{App, error::{Error, Result}, indexers::Indexer};

pub async fn test(_app: &App, _indexer: &Indexer) -> Result<String> {
    Err(Error::bad("Not here yet."))
}
