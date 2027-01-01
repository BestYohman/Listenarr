//! Answers in the same shape as the C# version: names in its order, and nothing where there is no value.

use serde_json::{Map, Value};

pub fn object<const N: usize>(fields: [(&str, Value); N]) -> Value {
    Value::Object(
        fields
            .into_iter()
            .filter(|(_, value)| !value.is_null())
            .map(|(name, value)| (name.to_owned(), value))
            .collect::<Map<_, _>>(),
    )
}

/// The database writes `2026-11-01 10:20:30.12`.
pub fn date(text: &str) -> String {
    let text = text.replacen(' ', "T", 1);
    match text.split_once('.') {
        Some((whole, fraction)) => match fraction.trim_end_matches('0') {
            "" => whole.to_owned(),
            fraction => format!("{whole}.{fraction}"),
        },
        None => text,
    }
}

/// For the few dates that the C# version marks as UTC.
pub fn utc_date(text: &str) -> String {
    format!("{}Z", date(text))
}
