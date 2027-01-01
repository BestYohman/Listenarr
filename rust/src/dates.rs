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
    at.to_offset(time::UtcOffset::UTC)
        .format(STORED)
        .unwrap_or_default()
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

/// A point in time in the JSON files that both versions read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Moment(pub OffsetDateTime);

impl Moment {
    pub fn now() -> Self {
        Self(OffsetDateTime::now_utc())
    }

    pub fn is_within(self, time: Duration, now: Self) -> bool {
        now.0 - self.0 < time
    }
}

impl std::ops::Add<Duration> for Moment {
    type Output = Self;

    fn add(self, time: Duration) -> Self {
        Self(self.0 + time)
    }
}

impl serde::Serialize for Moment {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(
            &self
                .0
                .format(&time::format_description::well_known::Rfc3339)
                .unwrap_or_default(),
        )
    }
}

impl<'de> serde::Deserialize<'de> for Moment {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = <std::borrow::Cow<str> as serde::Deserialize>::deserialize(deserializer)?;
        read(&text)
            .map(Self)
            .ok_or_else(|| serde::de::Error::custom("not a date"))
    }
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
