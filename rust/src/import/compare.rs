//! Whether a new copy may take the place of the one that is there. As in `ReplacementEvaluator.cs`.

use std::{
    collections::{BTreeSet, HashMap},
    sync::LazyLock,
};

use regex::Regex;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use super::audio::Media;
use crate::quality::{self, Audio, Profile, Rank};

/// Why it is not simply done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Doubt {
    /// Something about the new copy is wrong, so it is not taken again. Somebody can still say yes.
    Review(String),
    /// It cannot be told. Somebody has to decide.
    Hold(String),
    /// It may work later.
    Retry(String),
}

/// What is known about the book itself.
#[derive(Clone, Debug, Default)]
pub struct Known {
    pub seconds: Option<f64>,
    pub authors: Vec<String>,
    pub narrators: Vec<String>,
}

/// Yes, no, or a doubt.
pub fn is_better(
    old: &[Option<Media>],
    new: &[Option<Media>],
    profile: &Profile,
    is_approved: bool,
    known: &Known,
) -> Result<bool, Doubt> {
    let complete = |files: &[Option<Media>]| -> Option<Vec<Media>> {
        let files: Option<Vec<Media>> = files.iter().cloned().collect();
        files.filter(|files| {
            !files.is_empty()
                && files
                    .iter()
                    .all(|file| file.seconds().is_some() && file.sound.codec.is_some())
        })
    };
    if is_approved && !new.is_empty() && new.iter().all(Option::is_some) {
        return Ok(true);
    }
    let (Some(old), Some(new)) = (complete(old), complete(new)) else {
        return Err(Doubt::Retry(
            "The sound, its length or its format could not be read from every file.".into(),
        ));
    };
    let (old_audio, new_audio): (Vec<Audio>, Vec<Audio>) = (
        old.iter().map(Media::audio).collect(),
        new.iter().map(Media::audio).collect(),
    );
    let ranks = |audio: &[Audio], media: &[Media]| -> Vec<(Rank<'_>, f64)> {
        audio
            .iter()
            .zip(media)
            .map(|(audio, media)| {
                (
                    quality::rank(audio, profile),
                    media.seconds().unwrap_or(0.0),
                )
            })
            .collect()
    };
    let (before, after) = (ranks(&old_audio, &old), ranks(&new_audio, &new));
    if before
        .iter()
        .chain(&after)
        .any(|(rank, _)| rank.kbps.is_none())
    {
        return Err(Doubt::Hold(
            "The bitrate of at least one file is unknown.".into(),
        ));
    }
    if !is_higher(&before, &after, profile)? {
        return Ok(false);
    }
    compare_narrators(&old, &new, known)?;
    compare_length(&old, &new, known.seconds)?;
    if let Some(track) = missing_track(&new) {
        return Err(Doubt::Review(format!(
            "Track {track} seems to be missing from the new copy."
        )));
    }
    Ok(true)
}

#[allow(clippy::cast_possible_truncation)]
fn is_higher(
    before: &[(Rank, f64)],
    after: &[(Rank, f64)],
    profile: &Profile,
) -> Result<bool, Doubt> {
    let sounds = || {
        quality::sounds_as_good(
            quality::average(after, false),
            quality::average(before, true),
        )
    };
    if profile.steps.is_empty() {
        let kbps = |files| quality::average(files, false).unwrap_or(0.0);
        return Ok(kbps(after) > kbps(before));
    }
    if !profile.steps.iter().any(|step| step.allowed) {
        return Ok(false);
    }
    if before.iter().any(|(rank, _)| rank.step.is_none()) {
        return Err(Doubt::Hold("The quality profile does not list the format of the copy that is there, so the two cannot be compared.".into()));
    }
    if after.iter().any(|(rank, _)| rank.step.is_none()) {
        return Err(Doubt::Review(
            "The format of the new copy is not in the quality profile.".into(),
        ));
    }
    let all: f64 = after.iter().map(|(_, seconds)| seconds).sum();
    let refused: f64 = after
        .iter()
        .filter(|(rank, _)| !rank.step.is_some_and(|step| step.allowed))
        .map(|(_, seconds)| seconds)
        .sum();
    if refused > all * 0.02 {
        return Ok(false);
    }
    let (Some(worst), Some(best)) = (
        quality::typical(after, true),
        quality::typical(before, false),
    ) else {
        return Ok(false);
    };
    Ok(!worst.is_below && worst.order() < best.order() && sounds())
}

fn length(seconds: f64) -> String {
    if seconds < 5400.0 {
        format!("{:.1} minutes", seconds / 60.0)
    } else {
        format!("{:.1} hours", seconds / 3600.0)
    }
}

fn compare_length(old: &[Media], new: &[Media], listed: Option<f64>) -> Result<(), Doubt> {
    let sum = |files: &[Media]| files.iter().filter_map(Media::seconds).sum::<f64>();
    let (before, after) = (sum(old), sum(new));
    let is_shorter = before - after > (before * 0.01).clamp(90.0, 180.0);
    let is_longer = after - before > (before * 0.03).clamp(180.0, 900.0);
    if !is_shorter && !is_longer {
        return Ok(());
    }
    if let Some(listed) = listed.filter(|listed| *listed > 0.0)
        && (before - listed).abs() > listed * 0.10
        && (after - listed).abs() <= listed * 0.10
    {
        return Err(Doubt::Hold(format!(
            "Your copy is {} long, but this book should be about {}. The new copy is {}.",
            length(before),
            length(listed),
            length(after)
        )));
    }
    let is_unsure = is_shorter && before - after <= before * 0.01
        || listed.is_some_and(|listed| {
            listed > 0.0 && (after - listed).abs() * 2.0 < (before - listed).abs()
        });
    let text = format!(
        "The new copy is {} {} than yours ({} instead of {}).",
        length((before - after).abs()),
        if is_shorter { "shorter" } else { "longer" },
        length(after),
        length(before)
    );
    Err(if is_unsure {
        Doubt::Hold(text)
    } else {
        Doubt::Review(text)
    })
}

/// The first number that is not there, when all files have numbers.
fn missing_track(files: &[Media]) -> Option<u32> {
    fn gap(files: &[&Media]) -> Option<u32> {
        let numbers: BTreeSet<u32> = files.iter().filter_map(|file| file.track).collect();
        let totals: BTreeSet<u32> = files.iter().map(|file| file.tracks.unwrap_or(0)).collect();
        let total = if totals.len() == 1 {
            *totals.first()?
        } else {
            0
        };
        let (first, last) = (*numbers.first()?, *numbers.last()?);
        let last = last.max(if first == 0 {
            total.saturating_sub(1)
        } else {
            total
        });
        // A tag with a wild number must not keep this busy.
        (first..=last.min(first + 10_000)).find(|number| !numbers.contains(number))
    }
    if files.len() < 2 || files.iter().any(|file| file.track.is_none()) {
        return None;
    }
    let is_once = |files: &[&Media]| {
        files
            .iter()
            .filter_map(|file| file.track)
            .collect::<BTreeSet<_>>()
            .len()
            == files.len()
    };
    let all: Vec<&Media> = files.iter().collect();
    if is_once(&all) {
        return gap(&all);
    }
    let mut discs: HashMap<u32, Vec<&Media>> = HashMap::new();
    for file in files {
        discs.entry(file.disc.unwrap_or(0)).or_default().push(file);
    }
    let mut discs: Vec<_> = discs.into_iter().collect();
    discs.sort_by_key(|(disc, _)| *disc);
    if discs.iter().all(|(_, files)| is_once(files)) {
        discs.iter().find_map(|(_, files)| gap(files))
    } else {
        None
    }
}

/// The words of each name, without the ones that say nothing.
fn people<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<Vec<String>> {
    const NOISE: [&str; 24] = [
        "and",
        "by",
        "cast",
        "full",
        "narrated",
        "narrator",
        "read",
        "the",
        "with",
        "artists",
        "author",
        "ensemble",
        "multiple",
        "narrators",
        "reader",
        "readers",
        "unknown",
        "various",
        "jr",
        "sr",
        "ii",
        "iii",
        "phd",
        "md",
    ];
    static AND: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\s+and\s+").unwrap());
    names
        .into_iter()
        .flat_map(|name| {
            let plain: String = name
                .nfd()
                .filter(|letter| !is_combining_mark(*letter))
                .collect::<String>()
                .to_lowercase();
            AND.replace_all(&plain, ",")
                .split([',', ';', '/', '&', '(', ')'])
                .map(|person| {
                    person
                        .split([' ', '.', '-'])
                        .filter(|word| word.chars().count() > 1 && !NOISE.contains(word))
                        .map(str::to_owned)
                        .collect::<Vec<_>>()
                })
                .filter(|person| !person.is_empty())
                .collect::<Vec<_>>()
        })
        .collect()
}

fn are_different(old: &[Vec<String>], new: &[Vec<String>]) -> bool {
    let words = |people: &[Vec<String>]| people.iter().flatten().cloned().collect::<BTreeSet<_>>();
    let (before, after) = (words(old), words(new));
    let lasts = |people: &[Vec<String>]| {
        people
            .iter()
            .filter_map(|person| person.last().cloned())
            .collect::<BTreeSet<_>>()
    };
    before.intersection(&after).count() < before.len().min(after.len()).min(2)
        && lasts(old).is_disjoint(&lasts(new))
}

fn compare_narrators(old: &[Media], new: &[Media], known: &Known) -> Result<(), Doubt> {
    let writers: BTreeSet<String> = people(known.authors.iter().map(String::as_str))
        .into_iter()
        .flatten()
        .collect();
    let readers = |files: &[Media]| -> Vec<Vec<String>> {
        // Some tags have the writer there.
        people(files.iter().filter_map(|file| file.narrator.as_deref()))
            .into_iter()
            .map(|person| {
                person
                    .into_iter()
                    .filter(|word| !writers.contains(word))
                    .collect::<Vec<_>>()
            })
            .filter(|person| !person.is_empty())
            .collect()
    };
    let named = |files: &[Media]| {
        let names: BTreeSet<&str> = files
            .iter()
            .filter_map(|file| file.narrator.as_deref())
            .collect();
        names
            .iter()
            .take(3)
            .map(|name| format!("\"{}\"", name.chars().take(80).collect::<String>()))
            .collect::<Vec<_>>()
            .join(" and ")
    };
    let (before, after) = (readers(old), readers(new));
    if after.is_empty() {
        return Ok(());
    }
    if !before.is_empty() {
        return if are_different(&before, &after) {
            Err(Doubt::Review(format!(
                "Somebody else seems to read the new copy: it names {}, and yours names {}.",
                named(new),
                named(old)
            )))
        } else {
            Ok(())
        };
    }
    let listed = people(known.narrators.iter().map(String::as_str));
    if !listed.is_empty() && are_different(&listed, &after) {
        return Err(Doubt::Hold(format!(
            "The new copy names {} as the reader, and the book lists {}.",
            named(new),
            known.narrators.join(", ")
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{files::Sound, quality::Step};

    fn profile() -> Profile {
        let step = |(priority, quality): (i64, &str)| Step {
            quality: quality.into(),
            allowed: true,
            priority,
            ..Step::default()
        };
        Profile {
            steps: [
                (0, "AAC 128kbps"),
                (1, "MP3 128kbps"),
                (2, "AAC 64kbps"),
                (3, "MP3 64kbps"),
            ]
            .map(step)
            .into(),
            upgrades: true,
            ..Profile::default()
        }
    }

    fn media(codec: &str, kbps: i64, hours: f64) -> Option<Media> {
        Some(Media {
            sound: Sound {
                seconds: Some(hours * 3600.0),
                codec: Some(codec.into()),
                bitrate: Some(kbps * 1000),
                ..Sound::default()
            },
            ..Media::default()
        })
    }

    fn with(media: Option<Media>, change: impl FnOnce(&mut Media)) -> Option<Media> {
        media.map(|mut media| {
            change(&mut media);
            media
        })
    }

    #[test]
    fn compares_copies() {
        let known = Known {
            seconds: Some(36_000.0),
            ..Known::default()
        };
        let better = |old: &[Option<Media>], new: &[Option<Media>]| {
            is_better(old, new, &profile(), false, &known)
        };
        let old = [media("mp3", 64, 10.0)];
        assert_eq!(better(&old, &[media("aac", 128, 10.0)]), Ok(true));
        assert_eq!(better(&old, &[media("mp3", 64, 10.0)]), Ok(false));
        // A step higher, but the many tracks of the old copy sound better.
        assert_eq!(
            better(&[media("mp3", 128, 10.0)], &[media("aac", 64, 10.0)]),
            Ok(false)
        );
        assert!(matches!(
            better(&old, &[media("aac", 128, 9.0)]),
            Err(Doubt::Review(_))
        ));
        assert!(matches!(
            better(&[media("mp3", 64, 5.0)], &[media("aac", 128, 10.0)]),
            Err(Doubt::Hold(_))
        ));
        assert!(matches!(better(&old, &[None]), Err(Doubt::Retry(_))));
        assert_eq!(
            is_better(&old, &[media("aac", 128, 5.0)], &profile(), true, &known),
            Ok(true)
        );
        let track = |number| with(media("aac", 128, 5.0), |media| media.track = Some(number));
        assert_eq!(better(&old, &[track(1), track(2)]), Ok(true));
        assert!(matches!(
            better(&old, &[track(1), track(3)]),
            Err(Doubt::Review(_))
        ));
    }

    #[test]
    fn compares_readers() {
        let known = Known {
            seconds: None,
            authors: vec!["Ada Lowell".into()],
            narrators: vec!["Nora Reed".into()],
        };
        let old = [media("mp3", 64, 10.0)];
        let read_by = |name: &str| {
            [with(media("aac", 128, 10.0), |media| {
                media.narrator = Some(name.into())
            })]
        };
        let better = |old: &[Option<Media>], name: &str| {
            is_better(old, &read_by(name), &profile(), false, &known)
        };
        assert_eq!(better(&old, "N. Reed"), Ok(true));
        assert_eq!(better(&old, "Ada Lowell"), Ok(true));
        assert!(matches!(better(&old, "Someone Else"), Err(Doubt::Hold(_))));
        let old = [with(media("mp3", 64, 10.0), |media| {
            media.narrator = Some("Nora Reed".into())
        })];
        assert!(matches!(
            better(&old, "Someone Else"),
            Err(Doubt::Review(_))
        ));
    }
}
