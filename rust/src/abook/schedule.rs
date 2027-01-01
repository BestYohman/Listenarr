//! When the next book is looked up: at times that are never the same, and not right after midnight.

use std::{sync::Mutex, time::Duration};

use rand::Rng;
use serde::Serialize;
use time::{OffsetDateTime, UtcOffset};

use crate::dates::Moment;

const fn minutes(minutes: u64) -> Duration {
    Duration::from_secs(minutes * 60)
}

const SHORTEST_GAP: Duration = minutes(20);
const LONGEST_GAP: Duration = minutes(60);
const SHORTEST_QUIET: Duration = minutes(45);
const LONGEST_QUIET: Duration = minutes(180);
const SHORTEST_START: Duration = minutes(5);
/// After the computer slept, a time that has passed is not made up for.
const TOO_LATE: Duration = minutes(10);
const MOST_RESULTS: usize = 10;

pub fn between(shortest: Duration, longest: Duration) -> Duration {
    rand::rng().random_range(shortest..=longest)
}

/// What came of looking a book up.
#[derive(Clone, Debug, Serialize)]
pub struct Outcome {
    pub at: Moment,
    pub title: String,
    pub result: String,
}

#[derive(Default)]
struct Plan {
    next: Option<Moment>,
    is_asked: bool,
    latest: Vec<Outcome>,
}

#[derive(Default)]
pub struct Schedule(Mutex<Plan>);

/// The time is moved out of the hours after midnight, and out of the minutes before it.
fn after_midnight(at: OffsetDateTime, offset: UtcOffset) -> OffsetDateTime {
    let latest = at + TOO_LATE;
    let local = latest.to_offset(offset);
    let since =
        Duration::try_from(local - local.replace_time(time::Time::MIDNIGHT)).unwrap_or_default();
    let quiet = between(SHORTEST_QUIET, LONGEST_QUIET);
    if since < quiet + TOO_LATE {
        latest - since + quiet
    } else {
        at
    }
}

fn choose(now: Moment, shortest: Duration, here: UtcOffset) -> Moment {
    let at = now.0 + between(shortest, LONGEST_GAP);
    Moment(after_midnight(after_midnight(at, UtcOffset::UTC), here))
}

impl Schedule {
    pub fn next(&self) -> Option<Moment> {
        self.0.lock().unwrap().next
    }

    pub fn latest(&self) -> Vec<Outcome> {
        self.0.lock().unwrap().latest.clone()
    }

    pub fn report(&self, title: &str, result: impl Into<String>) {
        let result = result.into();
        tracing::info!("abook.link, {title}: {result}");
        let mut plan = self.0.lock().unwrap();
        plan.latest.insert(
            0,
            Outcome {
                at: Moment::now(),
                title: title.to_owned(),
                result,
            },
        );
        plan.latest.truncate(MOST_RESULTS);
    }

    pub fn ask_now(&self) {
        let mut plan = self.0.lock().unwrap();
        plan.next = Some(Moment::now());
        plan.is_asked = true;
    }

    pub fn stop(&self) {
        let mut plan = self.0.lock().unwrap();
        plan.next = None;
        plan.is_asked = false;
    }

    /// Whether it is time now. Chooses the next time when it is.
    pub fn is_due(&self, now: Moment, here: UtcOffset) -> bool {
        let mut plan = self.0.lock().unwrap();
        let Some(next) = plan.next else {
            plan.next = Some(choose(now, SHORTEST_START, here));
            return false;
        };
        if now < next {
            return false;
        }
        let is_due = plan.is_asked || next.is_within(TOO_LATE, now);
        plan.is_asked = false;
        plan.next = Some(choose(now, SHORTEST_GAP, here));
        is_due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_quiet_after_midnight() {
        let here = UtcOffset::from_hms(-5, 0, 0).unwrap();
        let start = OffsetDateTime::from_unix_timestamp(1_790_000_000).unwrap();
        for step in 0..3000u32 {
            let now = start + minutes(7) * step;
            let at = choose(Moment(now), SHORTEST_GAP, here).0;
            assert!(at - now >= SHORTEST_GAP);
            for offset in [UtcOffset::UTC, here] {
                let time = at.to_offset(offset);
                let minute = u32::from(time.hour()) * 60 + u32::from(time.minute());
                assert!((45..23 * 60 + 51).contains(&minute), "{time}");
            }
        }
    }

    #[test]
    fn does_not_make_up_for_lost_time() {
        let schedule = Schedule::default();
        let now = Moment::now();
        assert!(!schedule.is_due(now, UtcOffset::UTC));
        let next = schedule.next().unwrap();
        assert!(!schedule.is_due(next + minutes(30), UtcOffset::UTC));
        let next = schedule.next().unwrap();
        assert!(schedule.is_due(next + minutes(1), UtcOffset::UTC));
        schedule.ask_now();
        assert!(schedule.is_due(Moment::now(), UtcOffset::UTC));
        assert!(!schedule.is_due(Moment::now(), UtcOffset::UTC));
    }
}
