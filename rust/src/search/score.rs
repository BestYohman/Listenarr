//! How much a release fits the wishes of a quality profile, in points of 100. As in `SearchResultScorer.cs`.

use std::{collections::HashMap, sync::LazyLock};

use time::OffsetDateTime;

use super::release::{Kind, Release};
use crate::{indexers::Indexer, matching::languages, quality::Profile};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Score {
    pub points: i64,
    /// Why it may not be taken.
    pub problems: Vec<String>,
    /// Only because nothing is left of its points. It is taken when there is nothing better.
    pub is_low: bool,
}

impl Score {
    fn no(problem: String) -> Self {
        Self {
            points: -1,
            problems: vec![problem],
            is_low: false,
        }
    }

    pub fn is_rejected(&self) -> bool {
        !self.problems.is_empty() || self.is_low
    }
}

const MB: i64 = 1024 * 1024;

fn points_of(quality: &str) -> i64 {
    let quality = quality.to_lowercase();
    let has = |word: &str| quality.contains(word);
    [
        ("flac", 100),
        ("aax", 95),
        ("m4b", 90),
        ("opus", 85),
        ("v0", 82),
        ("v1", 76),
        ("v2", 70),
        ("aac", 78),
        ("m4a", 78),
        ("320", 80),
        ("256", 74),
        ("192", 60),
        ("vbr", 65),
        ("cbr", 65),
        ("128", 50),
        ("64", 40),
        ("mp3", 65),
    ]
    .iter()
    .find(|(word, _)| has(word))
    .map_or(0, |(_, points)| *points)
}

#[allow(clippy::cast_possible_truncation)]
pub fn score(release: &Release, profile: &Profile, indexer: Option<&Indexer>) -> Score {
    static NOBODY: LazyLock<Indexer> = LazyLock::new(Indexer::default);
    let indexer = indexer.unwrap_or(&NOBODY);
    let title = release.title.to_lowercase();
    let has = |word: &String| title.contains(&word.to_lowercase());
    let is_usenet = release.kind == Kind::Usenet;
    if let Some(word) = profile
        .forbidden_words
        .iter()
        .find(|word| !word.is_empty() && has(word))
    {
        return Score::no(format!("Has the forbidden word \"{word}\""));
    }
    if let Some(word) = profile
        .required_words
        .iter()
        .find(|word| !word.is_empty() && !has(word))
    {
        return Score::no(format!("Does not have the word \"{word}\""));
    }
    if indexer.maximum_size > 0 && release.size > indexer.maximum_size * MB {
        return Score::no(format!(
            "Larger than {} MB, which is the most for this indexer",
            indexer.maximum_size
        ));
    }
    if !is_usenet && release.size > 0 {
        if profile.minimum_size > 0 && release.size < profile.minimum_size * MB {
            return Score::no(format!("Smaller than {} MB", profile.minimum_size));
        }
        if profile.maximum_size > 0 && release.size > profile.maximum_size * MB {
            return Score::no(format!("Larger than {} MB", profile.maximum_size));
        }
    }
    let seeders = release.seeders.unwrap_or(0);
    if release.kind == Kind::Torrent && seeders < profile.minimum_seeders {
        return Score::no(format!(
            "Has {seeders} seeders, and {} are wanted",
            profile.minimum_seeders
        ));
    }
    let age = release
        .published
        .map_or(0.0, |at| (OffsetDateTime::now_utc() - at).as_seconds_f64());
    let days = age / 86_400.0;
    if release.published.is_some() {
        #[allow(clippy::cast_precision_loss)]
        let is_over = |limit: i64| limit > 0 && days > limit as f64;
        #[allow(clippy::cast_precision_loss)]
        if is_usenet && indexer.minimum_age > 0 && age / 60.0 < indexer.minimum_age as f64 {
            return Score::no(format!("Newer than {} minutes", indexer.minimum_age));
        }
        if is_over(indexer.retention) {
            return Score::no(format!(
                "Older than the {} days of this indexer",
                indexer.retention
            ));
        }
        if is_over(profile.maximum_age) && (is_usenet || indexer.retention <= 0) {
            return Score::no(format!("Older than {} days", profile.maximum_age));
        }
    }
    let mut score = Score {
        points: 100,
        ..Score::default()
    };
    let language = release.language().map(str::to_owned).or_else(|| {
        is_usenet
            .then(|| languages::in_text(&release.title).map(str::to_owned))
            .flatten()
    });
    if !profile.languages.is_empty() {
        score.points += match language {
            Some(language)
                if profile
                    .languages
                    .iter()
                    .any(|wanted| languages::is_same(wanted, &language)) =>
            {
                0
            }
            Some(_) => -15,
            None if is_usenet => 0,
            None => -10,
        };
    }
    let wanted: Vec<String> = profile
        .formats
        .iter()
        .map(|format| format.trim().to_lowercase())
        .filter(|format| !format.is_empty())
        .collect();
    let in_title = wanted.iter().any(|format| title.contains(format));
    if !wanted.is_empty() {
        let format = release.format().map(str::to_lowercase);
        let quality = release.quality().unwrap_or_default().to_lowercase();
        score.points += match format {
            None if is_usenet => {
                if in_title {
                    6
                } else {
                    0
                }
            }
            None => -8,
            Some(format) => {
                if in_title
                    || wanted
                        .iter()
                        .any(|wanted| format.contains(wanted) || quality.contains(wanted))
                {
                    1
                } else {
                    -12
                }
            }
        };
    }
    if !is_usenet {
        match (release.quality(), release.format()) {
            (Some(quality), _) => {
                score.points -= 100 - points_of(quality);
                if profile.refuses(quality) {
                    score.points -= 20;
                    score.problems.push(format!(
                        "\"{quality}\" is not ticked in the quality profile"
                    ));
                }
            }
            (None, Some(format)) if profile.refuses(format) => {
                score.points -= 20;
                score
                    .problems
                    .push(format!("\"{format}\" is not ticked in the quality profile"));
            }
            (None, None) if !in_title => score.points -= 10,
            _ => {}
        }
    }
    let liked = profile
        .preferred_words
        .iter()
        .filter(|word| !word.trim().is_empty() && has(word))
        .count();
    score.points += 5 * i64::try_from(liked).unwrap_or(0) + seeders.clamp(0, 10);
    if days > 0.0 {
        score.points -= ((days / 3650.0 * 60.0) as i64).min(60);
    }
    if !is_usenet && days >= 3650.0 && seeders > 0 {
        score.points += (seeders * 3).min(60);
    }
    if profile.minimum_score > 0 && score.points < profile.minimum_score {
        return Score::no(format!(
            "Has {} points, and {} are wanted",
            score.points, profile.minimum_score
        ));
    }
    score.is_low = score.points <= 0;
    if !score.is_rejected() {
        score.points = score.points.min(100);
    }
    score
}

/// The bitrate that the size of a release comes down to.
#[allow(clippy::cast_precision_loss)]
fn measured(release: &Release, seconds: Option<f64>) -> Option<f64> {
    let seconds = seconds.filter(|seconds| *seconds >= 600.0)?;
    // Usenet posts also have files for repairs.
    let share = if release.kind == Kind::Usenet {
        0.93
    } else {
        1.0
    };
    (release.size > 0).then_some(release.size as f64 * 8.0 / 1000.0 / seconds * share)
}

/// The step of the profile that a release will land on, worked out from its size and the length of the book.
/// Nothing when that cannot be known. An error when it is none of the steps.
#[allow(clippy::cast_possible_truncation, clippy::result_unit_err)]
pub fn estimate(
    release: &Release,
    seconds: Option<f64>,
    profile: &Profile,
) -> Result<Option<String>, ()> {
    static STATED: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r"(?i)(?:^|\D)(\d{2,3})\s*(?:k|kb|kbps|kbit|kbits|kb/s|kbit/s)(?:[^a-z0-9]|$)",
        )
        .unwrap()
    });
    static IN_LABEL: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(?:^|\D)(\d{2,3})(?:\D|$)").unwrap());
    let measured = measured(release, seconds);
    if measured.is_some_and(|kbps| kbps < 16.0) {
        return Err(());
    }
    let format = release.format.as_deref().unwrap_or_default();
    let codec = codec_in(&format!("{} {format}", release.title))
        .or_else(|| codec_in(release.quality.as_deref().unwrap_or_default()))
        .unwrap_or("mp3");
    let mut kbps = None;
    if codec != "flac" {
        let number = |found: regex::Captures| {
            found[1]
                .parse::<f64>()
                .ok()
                .filter(|kbps| (16.0..=500.0).contains(kbps))
        };
        let stated = match STATED.captures(&release.title) {
            Some(found) => number(found),
            None => IN_LABEL
                .captures(release.quality.as_deref().unwrap_or_default())
                .and_then(number),
        };
        let plausible = measured.filter(|kbps| *kbps <= 500.0);
        kbps = match stated {
            // A release that says 128 and has the size of 64 is 64.
            Some(stated) if !plausible.is_some_and(|kbps| kbps < stated * 0.7) => Some(stated),
            _ => plausible,
        };
        if kbps.is_none() {
            return Ok(None);
        }
    }
    let audio = crate::quality::Audio {
        codec: Some(codec.to_owned()),
        format: Some(codec.to_owned()),
        bitrate: kbps.map(|kbps| (kbps * 1000.0) as i64),
        ..crate::quality::Audio::default()
    };
    let rank = crate::quality::rank(&audio, profile);
    rank.step
        .filter(|step| step.allowed && !rank.is_below)
        .map(|step| Some(step.quality.clone()))
        .ok_or(())
}

fn codec_in(text: &str) -> Option<&'static str> {
    static CODECS: LazyLock<HashMap<&str, regex::Regex>> = LazyLock::new(|| {
        [
            "flac", "alac", "m4b", "m4a", "aac", "mp3", "opus", "vorbis", "ogg",
        ]
        .into_iter()
        .map(|name| {
            (
                name,
                regex::Regex::new(&format!(r"(?i)(?:^|[^a-z0-9]){name}(?:[^a-z]|$)")).unwrap(),
            )
        })
        .collect()
    });
    [
        (&["flac", "alac"][..], "flac"),
        (&["m4b", "m4a", "aac"], "aac"),
        (&["mp3"], "mp3"),
        (&["opus"], "opus"),
        (&["vorbis", "ogg"], "vorbis"),
    ]
    .into_iter()
    .find(|(names, _)| names.iter().any(|name| CODECS[name].is_match(text)))
    .map(|(_, codec)| codec)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quality::Step;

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
            formats: vec!["m4b".into()],
            upgrades: true,
            minimum_seeders: 1,
            ..Profile::default()
        }
    }

    fn release(title: &str) -> Release {
        Release {
            title: title.into(),
            seeders: Some(3),
            size: 300 << 20,
            ..Release::default()
        }
    }

    #[test]
    fn gives_points() {
        let good = Release {
            quality: Some("AAC 64kbps".into()),
            format: Some("M4B".into()),
            ..release("A Quiet Harbor")
        };
        // 100 - 22 for AAC + 1 for the format + 3 for the seeders.
        assert_eq!(score(&good, &profile(), None).points, 82);
        let flac = Release {
            quality: Some("FLAC".into()),
            ..good.clone()
        };
        assert!(score(&flac, &profile(), None).is_rejected());
        let lonely = Release {
            seeders: None,
            ..good.clone()
        };
        assert_eq!(
            score(&lonely, &profile(), None).problems,
            ["Has 0 seeders, and 1 are wanted"]
        );
        let picky = Profile {
            forbidden_words: vec!["harbor".into()],
            ..profile()
        };
        assert!(score(&good, &picky, None).is_rejected());
        let small = Indexer {
            maximum_size: 100,
            ..Indexer::default()
        };
        assert!(score(&good, &profile(), Some(&small)).is_rejected());
    }

    #[test]
    fn works_out_the_quality() {
        let ten_hours = Some(36_000.0);
        // 314 MB in 10 hours are 70 kbps.
        assert_eq!(
            estimate(&release("A Quiet Harbor M4B"), ten_hours, &profile()),
            Ok(Some("AAC 64kbps".into()))
        );
        assert_eq!(
            estimate(
                &release("A Quiet Harbor MP3 128kbps"),
                ten_hours,
                &profile()
            ),
            Ok(Some("MP3 64kbps".into()))
        );
        assert_eq!(
            estimate(&release("A Quiet Harbor MP3 64kbps"), ten_hours, &profile()),
            Ok(Some("MP3 64kbps".into()))
        );
        assert_eq!(
            estimate(&release("A Quiet Harbor"), None, &profile()),
            Ok(None)
        );
        let tiny = Release {
            size: 1 << 20,
            ..release("A Quiet Harbor")
        };
        assert_eq!(estimate(&tiny, ten_hours, &profile()), Err(()));
    }
}
