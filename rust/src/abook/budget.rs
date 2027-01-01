//! How often abook.link may be asked. It counts in the same file as the C# version, so the limits hold for both.
//!
//! The site allows 30 requests an hour, 150 thanks a day and 50 unlocks a day. Listenarr stays far below that, and
//! turns itself off as soon as the site does not like something.

use std::{collections::BTreeMap, path::PathBuf, sync::Mutex, time::Duration};

use serde::{Deserialize, Serialize};

use super::{Kind, Trouble};
use crate::{config::write_whole, dates::Moment, search::in_words};

pub const MOST_IN_FIVE_MINUTES: usize = 10;
pub const MOST_REQUESTS_A_DAY: usize = 200;
pub const MOST_UNLOCKS_A_DAY: usize = 25;
/// Looking books up never uses the last requests of a day, so that a book that was found can also be unlocked.
const KEPT_FOR_UNLOCKS: usize = MOST_UNLOCKS_A_DAY;
const REQUESTS_FOR_A_BOOK: usize = 5;
const MOST_ERRORS: u32 = 5;
const MOST_SLOW_DOWNS: usize = 2;
const MOST_MISSES: u32 = 3;
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);
const DAY: Duration = Duration::from_secs(24 * 3600);
/// A book is not looked up again for this long.
pub const BOOK_REST: Duration = Duration::from_secs(30 * 24 * 3600);

/// What a request is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    Lookup,
    Unlock,
    Check,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Ledger {
    requests: Vec<Moment>,
    unlocks: Vec<Moment>,
    slow_downs: Vec<Moment>,
    errors: u32,
    misses: u32,
    outages: u32,
    paused_until: Option<Moment>,
    paused_because: Option<String>,
    looked_up: BTreeMap<i64, Moment>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub requests_today: usize,
    pub most_requests_a_day: usize,
    pub unlocks_today: usize,
    pub most_unlocks_a_day: usize,
    pub books_looked_up: usize,
    pub paused_until: Option<Moment>,
    pub problem: Option<String>,
}

pub struct Budget {
    file: PathBuf,
    ledger: Mutex<Option<Ledger>>,
}

fn until(at: Moment, now: Moment) -> Duration {
    Duration::try_from(at.0 - now.0).unwrap_or_default()
}

impl Ledger {
    fn tidy(&mut self, now: Moment) {
        for times in [&mut self.requests, &mut self.unlocks, &mut self.slow_downs] {
            times.retain(|at| at.is_within(DAY, now));
        }
        self.looked_up.retain(|_, at| at.is_within(BOOK_REST, now));
        if self.paused_until.is_some_and(|until| until <= now) {
            self.paused_until = None;
            self.paused_because = None;
        }
    }

    fn in_burst(&self, now: Moment) -> usize {
        self.requests
            .iter()
            .filter(|at| at.is_within(5 * MINUTE, now))
            .count()
    }

    fn pause(&mut self, wait: Duration, because: &str, now: Moment) {
        let until = now + wait;
        if self.paused_until.is_none_or(|known| until > known) {
            self.paused_until = Some(until);
            self.paused_because = Some(because.to_owned());
        }
    }

    fn no_unlocks_left(&self, now: Moment) -> Option<(String, Duration)> {
        let first = self
            .unlocks
            .first()
            .filter(|_| self.unlocks.len() >= MOST_UNLOCKS_A_DAY)?;
        let wait = until(*first + DAY, now);
        Some((
            format!(
                "Listenarr unlocks at most {MOST_UNLOCKS_A_DAY} books a day at abook.link. Try again {}.",
                in_words(wait)
            ),
            wait,
        ))
    }
}

/// Twice as long each time.
fn growing(times: u32) -> Duration {
    30 * MINUTE * 2u32.pow(times.saturating_sub(1).min(8))
}

impl Budget {
    pub fn new(file: PathBuf) -> Self {
        Self {
            file,
            ledger: Mutex::default(),
        }
    }

    fn load(&self, now: Moment) -> Ledger {
        let text = match std::fs::read_to_string(&self.file) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ledger::default(),
            Err(_) => String::new(),
        };
        serde_json::from_str(&text).unwrap_or_else(|_| {
            tracing::error!("Listenarr lost count of its requests to abook.link");
            Ledger {
                paused_until: Some(now + DAY),
                paused_because: Some("Listenarr lost count of its requests to abook.link, so it leaves the site alone for a day.".into()),
                ..Ledger::default()
            }
        })
    }

    fn with<T>(&self, now: Moment, work: impl FnOnce(&mut Ledger) -> T) -> T {
        let mut known = self.ledger.lock().unwrap();
        let ledger = known.get_or_insert_with(|| self.load(now));
        ledger.tidy(now);
        work(ledger)
    }

    /// Changes the count. What cannot be written down may not happen.
    fn change<T>(&self, now: Moment, work: impl FnOnce(&mut Ledger) -> T) -> (T, bool) {
        self.with(now, |ledger| {
            let result = work(ledger);
            let saved = serde_json::to_string(ledger).is_ok_and(|text| {
                match write_whole(&self.file, &text) {
                    Ok(()) => true,
                    Err(error) => {
                        tracing::error!(
                            "The count of requests to abook.link could not be saved: {error}"
                        );
                        false
                    }
                }
            });
            (result, saved)
        })
    }

    /// Why abook.link cannot be asked for a new book now.
    pub fn reason(&self, now: Moment) -> Option<String> {
        self.with(now, |ledger| match ledger.paused_until {
            Some(_) => ledger.paused_because.clone(),
            None => ledger.no_unlocks_left(now).map(|(reason, _)| reason),
        })
    }

    pub fn usage(&self, now: Moment) -> Usage {
        self.with(now, |ledger| Usage {
            requests_today: ledger.requests.len(),
            most_requests_a_day: MOST_REQUESTS_A_DAY,
            unlocks_today: ledger.unlocks.len(),
            most_unlocks_a_day: MOST_UNLOCKS_A_DAY,
            books_looked_up: ledger.looked_up.len(),
            paused_until: ledger.paused_until,
            problem: ledger
                .paused_until
                .and_then(|_| ledger.paused_because.clone()),
        })
    }

    pub fn has_room_for_a_book(&self, now: Moment) -> bool {
        self.with(now, |ledger| {
            ledger.paused_until.is_none()
                && ledger.unlocks.len() < MOST_UNLOCKS_A_DAY
                && ledger.in_burst(now) + REQUESTS_FOR_A_BOOK <= MOST_IN_FIVE_MINUTES
                && ledger.requests.len() + REQUESTS_FOR_A_BOOK
                    <= MOST_REQUESTS_A_DAY - KEPT_FOR_UNLOCKS
        })
    }

    /// Has to be asked before every single request.
    pub fn take(&self, ask: Ask, now: Moment) -> Result<(), Trouble> {
        let held_back = |reason: String, wait: Duration| {
            Err(Trouble {
                kind: Kind::HeldBack,
                text: reason,
                wait: Some(wait),
            })
        };
        let (result, is_saved) = self.change(now, |ledger| {
            if let Some(paused) = ledger.paused_until {
                return held_back(ledger.paused_because.clone().unwrap_or_default(), until(paused, now));
            }
            if ask == Ask::Unlock
                && let Some((reason, wait)) = ledger.no_unlocks_left(now) {
                    return held_back(reason, wait);
                }
            let most = if ask == Ask::Lookup { MOST_REQUESTS_A_DAY - KEPT_FOR_UNLOCKS } else { MOST_REQUESTS_A_DAY };
            if ledger.requests.len() >= most {
                let wait = until(ledger.requests[0] + DAY, now);
                return held_back(format!("Listenarr has asked abook.link as often as it may in a day. Try again {}.", in_words(wait)), wait);
            }
            if ledger.in_burst(now) >= MOST_IN_FIVE_MINUTES {
                let wait = until(ledger.requests[ledger.requests.len() - MOST_IN_FIVE_MINUTES] + 5 * MINUTE, now);
                let text = format!("Listenarr asks abook.link at most {MOST_IN_FIVE_MINUTES} times in 5 minutes. Try again {}.", in_words(wait));
                return held_back(text, wait);
            }
            ledger.requests.push(now);
            if ask == Ask::Unlock {
                ledger.unlocks.push(now);
            }
            Ok(())
        });
        if result.is_ok() && !is_saved {
            return held_back(
                "Listenarr cannot write down how often it asks abook.link, so it does not ask."
                    .into(),
                HOUR,
            );
        }
        result
    }

    pub fn answered(&self, now: Moment) {
        if self.with(now, |ledger| ledger.errors > 0) {
            self.change(now, |ledger| ledger.errors = 0);
        }
    }

    /// Says why abook.link has to be turned off, when it has to.
    pub fn refused(&self, trouble: &Trouble, ask: Ask, now: Moment) -> Option<String> {
        self.change(now, |ledger| match trouble.kind {
            Kind::TooManyRequests | Kind::UnlockLimit => {
                ledger.slow_downs.push(now);
                let asked = trouble.wait.unwrap_or(if trouble.kind == Kind::UnlockLimit { DAY } else { HOUR });
                ledger.pause(asked.max(HOUR), &trouble.text, now);
                (ledger.slow_downs.len() >= MOST_SLOW_DOWNS).then(|| {
                    ledger.slow_downs.clear();
                    "abook.link asked Listenarr to slow down twice within a day, so Listenarr turned it off.".to_owned()
                })
            }
            Kind::KeyRefused if ask != Ask::Check => Some(format!("{} Listenarr turned abook.link off.", trouble.text)),
            Kind::Unreachable => {
                ledger.errors += 1;
                ledger.pause(growing(ledger.errors), &trouble.text, now);
                (ledger.errors >= MOST_ERRORS).then(|| {
                    ledger.errors = 0;
                    format!("abook.link gave an error {MOST_ERRORS} times in a row, so Listenarr turned it off.")
                })
            }
            _ => {
                ledger.errors = 0;
                None
            }
        })
        .0
    }

    /// After a book was unlocked, whether its files were found.
    pub fn files_looked_for(&self, is_found: bool, now: Moment) -> Option<String> {
        self.change(now, |ledger| {
            ledger.outages = 0;
            ledger.misses = if is_found { 0 } else { ledger.misses + 1 };
            (ledger.misses >= MOST_MISSES).then(|| {
                ledger.misses = 0;
                format!(
                    "The files of {MOST_MISSES} unlocked books in a row could not be found, so Listenarr turned abook.link off. \
                     The list of books whose files were not found shows what was searched for."
                )
            })
        })
        .0
    }

    pub fn files_cannot_be_found(&self, reason: &str, now: Moment) -> Option<String> {
        self.change(now, |ledger| {
            ledger.outages += 1;
            ledger.pause(growing(ledger.outages), reason, now);
            (ledger.outages >= MOST_ERRORS).then(|| {
                ledger.outages = 0;
                format!("The sites with the files could not be searched {MOST_ERRORS} times in a row, so Listenarr turned abook.link off.")
            })
        })
        .0
    }

    pub fn was_looked_up(&self, book: i64, now: Moment) -> bool {
        self.with(now, |ledger| ledger.looked_up.contains_key(&book))
    }

    pub fn mark(&self, book: i64, is_looked_up: bool, now: Moment) {
        self.change(now, |ledger| {
            if is_looked_up {
                ledger.looked_up.insert(book, now)
            } else {
                ledger.looked_up.remove(&book)
            };
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn budget() -> (Budget, PathBuf) {
        let file = std::env::temp_dir().join(format!("budget-{}.json", crate::settings::new_id()));
        (Budget::new(file.clone()), file)
    }

    fn trouble(kind: Kind) -> Trouble {
        Trouble {
            kind,
            text: "No.".into(),
            wait: None,
        }
    }

    #[test]
    fn keeps_every_limit() {
        let (budget, file) = budget();
        let start = Moment::now();
        for _ in 0..MOST_IN_FIVE_MINUTES {
            budget.take(Ask::Lookup, start).unwrap();
        }
        assert_eq!(
            budget.take(Ask::Unlock, start).unwrap_err().kind,
            Kind::HeldBack
        );
        assert!(!budget.has_room_for_a_book(start));
        let mut now = start;
        let mut asked = MOST_IN_FIVE_MINUTES;
        for _ in 0..100 {
            now = now + 5 * MINUTE;
            while budget.take(Ask::Lookup, now).is_ok() {
                asked += 1;
            }
        }
        assert_eq!(asked, MOST_REQUESTS_A_DAY - KEPT_FOR_UNLOCKS);
        // The last ones are for unlocking.
        let mut unlocked = 0;
        for _ in 0..10 {
            now = now + 5 * MINUTE;
            while budget.take(Ask::Unlock, now).is_ok() {
                unlocked += 1;
            }
        }
        assert_eq!(unlocked, MOST_UNLOCKS_A_DAY);
        assert!(budget.reason(now).unwrap().contains("25 books a day"));
        // It is still known after a restart.
        assert_eq!(
            Budget::new(file.clone()).usage(now).unlocks_today,
            MOST_UNLOCKS_A_DAY
        );
        assert!(Budget::new(file.clone()).reason(now + DAY).is_none());
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn stops_when_the_site_does_not_like_it() {
        let (budget, file) = budget();
        let now = Moment::now();
        assert_eq!(
            budget.refused(&trouble(Kind::TooManyRequests), Ask::Lookup, now),
            None
        );
        assert!(budget.take(Ask::Lookup, now + 59 * MINUTE).is_err());
        assert!(budget.take(Ask::Lookup, now + 61 * MINUTE).is_ok());
        assert!(
            budget
                .refused(&trouble(Kind::UnlockLimit), Ask::Unlock, now + 62 * MINUTE)
                .unwrap()
                .contains("twice")
        );
        assert!(
            budget
                .refused(&trouble(Kind::KeyRefused), Ask::Lookup, now)
                .is_some()
        );
        assert!(
            budget
                .refused(&trouble(Kind::KeyRefused), Ask::Check, now)
                .is_none()
        );
        std::fs::remove_file(&file).unwrap();
        let budget = Budget::new(file.clone());
        for time in 1..=5 {
            let stop = budget.refused(&trouble(Kind::Unreachable), Ask::Lookup, now);
            assert_eq!(stop.is_some(), time == 5);
        }
        assert!(budget.take(Ask::Lookup, now + 7 * HOUR).is_err());
        assert!(budget.take(Ask::Lookup, now + 9 * HOUR).is_ok());
        for time in 1..=3 {
            assert_eq!(budget.files_looked_for(false, now).is_some(), time == 3);
        }
        std::fs::write(&file, "broken").unwrap();
        assert!(Budget::new(file.clone()).take(Ask::Lookup, now).is_err());
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn reads_the_file_of_the_c_sharp_version() {
        let (budget, file) = budget();
        let now = Moment::now();
        let at = serde_json::to_string(&now).unwrap();
        let text = format!(
            r#"{{"requests":[{at},"2020-01-01T10:00:00.1234567+00:00"],"unlocks":[{at}],"slowDowns":[],"errors":1,"misses":2,"outages":0,
            "pausedUntil":null,"pausedBecause":null,"lookedUp":{{"12":{at}}}}}"#
        );
        std::fs::write(&file, text).unwrap();
        let usage = budget.usage(now);
        assert_eq!(
            (
                usage.requests_today,
                usage.unlocks_today,
                usage.books_looked_up
            ),
            (1, 1, 1)
        );
        assert!(budget.was_looked_up(12, now) && !budget.was_looked_up(13, now));
        std::fs::remove_file(file).unwrap();
    }
}
