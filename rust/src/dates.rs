//! Dates as the database keeps them: `2026-11-01 10:20:30.1234567`, always in UTC.

use std::time::Duration;

use time::{
    OffsetDateTime, PrimitiveDateTime, format_description::BorrowedFormatItem,
    macros::format_description,
};

const STORED: &[BorrowedFormatItem] =
    format_description!("[year]-[month]-[day] [hour]:[minute]:[second].[subsecond digits:7]");
const WHOLE: &[BorrowedFormatItem] =
    format_description!("[year]-[month]-[day] [hour]:[minute]:[second]");

pub fn stored(at: OffsetDateTime) -> String {
    at.to_offset(time::UtcOffset::UTC).format(STORED).unwrap_or_default()
}

pub fn now() -> String {
    stored(OffsetDateTime::now_utc())
}

/// This long ago.
pub fn ago(time: Duration) -> String {
    stored(OffsetDateTime::now_utc() - time)
}

pub fn from_now(time: Duration) -> String {
    stored(OffsetDateTime::now_utc() + time)
}

/// Reads a stored date, or one from an answer with a `T`, and a `Z` or an offset.
pub fn read(text: &str) -> Option<OffsetDateTime> {
    let text = text.trim();
    if let Ok(at) = OffsetDateTime::parse(text, &time::format_description::well_known::Rfc3339) {
        return Some(at);
    }
    let whole = text.get(..19)?.replace('T', " ");
    Some(PrimitiveDateTime::parse(&whole, WHOLE).ok()?.assume_utc())
}

/// How long ago, or nothing when it is still to come or cannot be read.
pub fn since(text: &str) -> Option<Duration> {
    Duration::try_from(OffsetDateTime::now_utc() - read(text)?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_it_writes() {
        let at = OffsetDateTime::from_unix_timestamp(1_790_000_000).unwrap();
        assert_eq!(read(&stored(at)), Some(at));
        assert_eq!(read("2026-09-21T14:13:20Z"), Some(at));
        assert_eq!(read("2026-09-21T16:13:20+02:00"), Some(at));
        assert_eq!(read("soon"), None);
        assert!(stored(at) < now() || now() < stored(at));
    }
}
