//! Tells open pages when something is different, so that they can load themselves again.

use std::{convert::Infallible, time::Duration};

use axum::{
    extract::State,
    response::sse::{Event, KeepAlive, Sse},
};
use futures_util::{Stream, stream};
use tokio::sync::broadcast::error::RecvError;

use crate::Shared;

pub async fn listen(
    State(app): State<Shared>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let news = stream::unfold(app.listen(), |mut news| async {
        match news.recv().await {
            Ok(()) | Err(RecvError::Lagged(_)) => {
                Some((Ok(Event::default().data("changed")), news))
            }
            Err(RecvError::Closed) => None,
        }
    });
    Sse::new(news).keep_alive(KeepAlive::new().interval(Duration::from_secs(25)))
}
