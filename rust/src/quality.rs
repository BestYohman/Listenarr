//! How good a copy of a book is, by the steps of its quality profile. As in `QualityMatcher.cs`.

use std::sync::LazyLock;

use regex::Regex;
use serde::Deserialize;
use serde_json::Value;

use crate::json::object;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Step {
    pub quality: String,
    #[serde(default = "yes")]
    pub allowed: bool,
    pub priority: i64,
    pub codec: Option<String>,
    pub bitrate: Option<i64>,
    pub is_lossless: bool,
}

impl Step {
    pub fn answer(&self) -> Value {
        object([
            ("quality", self.quality.clone().into()),
            ("allowed", self.allowed.into()),
            ("priority", self.priority.into()),
            ("codec", self.codec.clone().into()),
            ("bitrate", self.bitrate.into()),
            ("isLossless", self.is_lossless.into()),
        ])
    }
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, Default)]
pub struct Profile {
    pub id: i64,
    pub name: String,
    pub steps: Vec<Step>,
    pub upgrades: bool,
    pub cutoff: Option<String>,
    pub formats: Vec<String>,
    /// In MB. Nothing is 0.
    pub minimum_size: i64,
    pub maximum_size: i64,
    pub preferred_words: Vec<String>,
    pub forbidden_words: Vec<String>,
    pub required_words: Vec<String>,
    pub languages: Vec<String>,
    pub minimum_seeders: i64,
    pub minimum_score: i64,
    /// In days.
    pub maximum_age: i64,
}

/// What is known about one file.
#[derive(Clone, Debug, Default)]
pub struct Audio {
    pub codec: Option<String>,
    pub container: Option<String>,
    pub format: Option<String>,
    /// In bits a second.
    pub bitrate: Option<i64>,
    pub path: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Downloading,
    NoFile,
    Mismatch,
    Match,
}

impl Status {
    pub fn name(self) -> &'static str {
        match self {
            Self::Downloading => "downloading",
            Self::NoFile => "no-file",
            Self::Mismatch => "quality-mismatch",
            Self::Match => "quality-match",
        }
    }
}

impl serde::Serialize for Status {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

const LOSSLESS: [&str; 6] = ["FLAC", "ALAC", "AIFF", "APE", "DSD", "WavPack"];
const MPEG4: [&str; 5] = ["aac", "m4b", "m4a", "mp4", "aax"];

/// A file made for 128 kbps often reports 127, so this much less still counts.
const TOLERANCE: f64 = 0.05;

struct Rung<'a> {
    step: &'a Step,
    codec: Option<String>,
    kbps: Option<i64>,
    is_lossless: bool,
}

impl<'a> Rung<'a> {
    fn of(step: &'a Step) -> Self {
        if let Some(codec) = step
            .codec
            .as_deref()
            .filter(|codec| !codec.trim().is_empty())
        {
            return Self {
                step,
                codec: Some(codec_name(codec)),
                kbps: step.bitrate,
                is_lossless: step.is_lossless,
            };
        }
        let (codec, kbps, is_lossless) = read_label(&step.quality);
        Self {
            step,
            codec: codec.map(str::to_owned),
            kbps: step.bitrate.or(kbps),
            is_lossless: step.is_lossless || is_lossless,
        }
    }
}

fn has_any(text: &str, words: &[&str]) -> bool {
    words.iter().any(|word| text.contains(word))
}

/// Codec, bitrate and whether nothing is lost, from a name such as "AAC 64kbps".
fn read_label(label: &str) -> (Option<&'static str>, Option<i64>, bool) {
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[0-9]{2,}").unwrap());
    let label = label.trim().to_lowercase();
    let kbps = NUMBER
        .find(&label)
        .and_then(|number| number.as_str().parse::<i32>().ok())
        .map(i64::from);
    let (codec, is_lossless) = if label.contains("flac") {
        (Some("FLAC"), true)
    } else if label.contains("alac") {
        (Some("ALAC"), true)
    } else if has_any(&label, &MPEG4) {
        (Some("AAC"), false)
    } else if label.contains("mp3") {
        (Some("MP3"), false)
    } else if label.contains("opus") {
        (Some("OPUS"), false)
    } else if has_any(&label, &["vorbis", "ogg"]) {
        (Some("OGG Vorbis"), false)
    } else if label.contains("aiff") {
        (Some("AIFF"), true)
    } else if label.contains("ape") {
        (Some("APE"), true)
    } else if label.contains("dsd") {
        (Some("DSD"), true)
    } else if has_any(&label, &["wav", "wv"]) {
        (Some("WavPack"), true)
    } else {
        (None, label.contains("lossless"))
    };
    (codec, kbps, is_lossless)
}

fn codec_name(codec: &str) -> String {
    let lower = codec.trim().to_lowercase();
    if lower.contains("flac") {
        "FLAC"
    } else if lower.contains("alac") {
        "ALAC"
    } else if has_any(&lower, &MPEG4) {
        "AAC"
    } else if lower.contains("mp3") {
        "MP3"
    } else if lower.contains("opus") {
        "OPUS"
    } else if has_any(&lower, &["vorbis", "ogg"]) {
        "OGG Vorbis"
    } else {
        codec.trim()
    }
    .to_owned()
}

/// The letters after the last dot, in small letters.
fn extension(path: Option<&str>) -> String {
    let name = path
        .unwrap_or_default()
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default();
    name.rsplit_once('.')
        .map(|(_, extension)| extension.trim().to_lowercase())
        .unwrap_or_default()
}

fn codecs_of(file: &Audio) -> Vec<&'static str> {
    let words: Vec<String> = [&file.codec, &file.container, &file.format]
        .into_iter()
        .flatten()
        .map(|word| word.trim().to_lowercase())
        .chain([extension(file.path.as_deref())])
        .filter(|word| !word.is_empty())
        .collect();
    let any = |needles: &[&str]| words.iter().any(|word| has_any(word, needles));
    let mut codecs = Vec::new();
    for (needles, codec) in [
        (&["flac"][..], "FLAC"),
        (&["alac"], "ALAC"),
        (&["aiff"], "AIFF"),
        (&["ape"], "APE"),
        (&["dsd"], "DSD"),
        (&["wav", "wv"], "WavPack"),
        (&["mp3"], "MP3"),
        (&["opus"], "OPUS"),
        (&["vorbis", "ogg"], "OGG Vorbis"),
        (&MPEG4, "AAC"),
    ] {
        if any(needles) {
            codecs.push(codec);
        }
    }
    if codecs.contains(&"AAC") {
        codecs.push("M4B");
    }
    codecs
}

fn kbps_of(file: &Audio) -> Option<i64> {
    let bits = file.bitrate.filter(|bits| *bits > 0)?;
    // Some old rows hold it in kbps already. Halves go to the even number, as in C#.
    Some(if bits >= 1000 {
        let (whole, rest) = (bits / 1000, bits % 1000);
        whole + i64::from(rest > 500 || rest == 500 && whole % 2 == 1)
    } else {
        bits
    })
}

#[allow(clippy::cast_precision_loss)]
fn reaches(file: i64, step: i64) -> bool {
    file >= step || (step - file) as f64 <= (step as f64 * TOLERANCE).max(1.0)
}

/// The highest step that a file reaches, if that step is ticked.
pub fn step_of<'a>(file: &Audio, profile: &'a Profile) -> Option<&'a Step> {
    reached(file, profile)
        .map(|rung| rung.step)
        .filter(|step| step.allowed)
}

/// The highest step that a file reaches, ticked or not.
fn reached<'a>(file: &Audio, profile: &'a Profile) -> Option<Rung<'a>> {
    let named = || {
        profile
            .steps
            .iter()
            .filter(|step| !step.quality.trim().is_empty())
    };
    let codecs = codecs_of(file);
    let is_lossless = codecs.iter().any(|codec| LOSSLESS.contains(codec));
    let (own, other): (Vec<_>, Vec<_>) = named()
        .map(Rung::of)
        .filter(|rung| rung.is_lossless == is_lossless)
        .partition(|rung| {
            rung.codec
                .as_ref()
                .is_some_and(|codec| codecs.iter().any(|known| known.eq_ignore_ascii_case(codec)))
        });
    // A step without a codec is for all of them.
    let pool: Vec<Rung> = if own.is_empty() {
        other
            .into_iter()
            .filter(|rung| rung.codec.is_none())
            .collect()
    } else {
        own
    };
    let best = |rungs: &mut dyn Iterator<Item = &Rung<'a>>| {
        rungs
            .min_by_key(|rung| rung.step.priority)
            .map(|rung| rung.step)
    };
    let worst = || {
        // The first of the worst, as with a stable sort.
        pool.iter()
            .filter(|rung| rung.kbps.is_some())
            .rev()
            .max_by_key(|rung| rung.step.priority)
            .map(|rung| rung.step)
    };
    let variable = || best(&mut pool.iter().filter(|rung| rung.kbps.is_none()));
    let step = if is_lossless {
        best(&mut pool.iter())
    } else if let Some(kbps) = kbps_of(file) {
        best(
            &mut pool
                .iter()
                .filter(|rung| rung.kbps.is_some_and(|step| reaches(kbps, step))),
        )
        .or_else(worst)
        .or_else(variable)
    } else {
        variable().or_else(worst)
    };
    step.map(Rung::of)
}

/// How much better a codec sounds than MP3 at the same bitrate.
fn efficiency(codec: Option<&str>) -> f64 {
    match codec {
        Some("AAC") => 1.3,
        Some("OPUS") => 1.6,
        Some("OGG Vorbis") => 1.15,
        _ => 1.0,
    }
}

/// How good a copy is, to compare it with another.
#[derive(Clone, Copy, Debug)]
pub struct Rank<'a> {
    pub step: Option<&'a Step>,
    /// What an MP3 that sounds the same would have. Without end when nothing is lost.
    pub kbps: Option<f64>,
    pub is_lossless: bool,
    /// Worse than the lowest step of its codec.
    pub is_below: bool,
}

impl Rank<'_> {
    /// Lower is better.
    pub fn order(&self) -> i64 {
        match self.step {
            Some(step) if !self.is_below => step.priority,
            _ => i64::MAX,
        }
    }
}

#[allow(clippy::cast_precision_loss)]
pub fn rank<'a>(file: &Audio, profile: &'a Profile) -> Rank<'a> {
    let codecs = codecs_of(file);
    let is_lossless = codecs.iter().any(|codec| LOSSLESS.contains(codec));
    let kbps = kbps_of(file);
    let named = file
        .codec
        .as_deref()
        .filter(|codec| !codec.trim().is_empty())
        .map(codec_name);
    let known = named
        .as_deref()
        .filter(|codec| ["AAC", "MP3", "OPUS", "OGG Vorbis"].contains(codec));
    let codec = known.or_else(|| {
        ["OPUS", "AAC", "OGG Vorbis"]
            .into_iter()
            .find(|codec| codecs.contains(codec))
    });
    let sound = if is_lossless {
        Some(f64::INFINITY)
    } else {
        kbps.map(|kbps| kbps as f64 * efficiency(codec))
    };
    let rung = reached(file, profile);
    let is_below = !is_lossless
        && matches!((kbps, rung.as_ref().and_then(|rung| rung.kbps)), (Some(kbps), Some(step)) if !reaches(kbps, step));
    Rank {
        step: rung.map(|rung| rung.step),
        kbps: sound,
        is_lossless,
        is_below,
    }
}

/// The same for the name of a step.
#[allow(clippy::cast_precision_loss)]
pub fn rank_of_label<'a>(label: &str, profile: &'a Profile) -> Rank<'a> {
    let step = profile
        .steps
        .iter()
        .find(|step| step.quality.to_lowercase() == label.to_lowercase());
    let rung = step.map(Rung::of);
    let kbps = rung.as_ref().map(|rung| {
        if rung.is_lossless {
            f64::INFINITY
        } else {
            rung.kbps.unwrap_or(200) as f64 * efficiency(rung.codec.as_deref())
        }
    });
    Rank {
        step,
        kbps,
        is_lossless: rung.is_some_and(|rung| rung.is_lossless),
        is_below: false,
    }
}

/// Hardly anybody hears a difference of 5%.
pub fn sounds_as_good(new: Option<f64>, old: Option<f64>) -> bool {
    matches!((new, old), (Some(new), Some(old)) if new.is_infinite() || !old.is_infinite() && new >= old * 0.95)
}

/// The rank of most of a book. A short intro in another quality does not decide for the whole book.
pub fn typical<'a>(files: &[(Rank<'a>, f64)], worst: bool) -> Option<Rank<'a>> {
    let mut sorted: Vec<&(Rank, f64)> = files.iter().collect();
    sorted.sort_by_key(|(rank, _)| {
        if worst {
            -i128::from(rank.order())
        } else {
            i128::from(rank.order())
        }
    });
    let mut odd = files.iter().map(|(_, seconds)| seconds).sum::<f64>() * 0.02;
    sorted
        .into_iter()
        .find(|(_, seconds)| {
            odd -= seconds;
            odd <= 0.0
        })
        .map(|(rank, _)| *rank)
}

/// What a whole book sounds like. A copy that is there counts as without loss when half of it is.
pub fn average(files: &[(Rank, f64)], owned: bool) -> Option<f64> {
    if files.iter().any(|(rank, _)| rank.kbps.is_none()) {
        return None;
    }
    let lossy = || files.iter().filter(|(rank, _)| !rank.is_lossless);
    let seconds: f64 = lossy().map(|(_, seconds)| seconds).sum();
    let all: f64 = files.iter().map(|(_, seconds)| seconds).sum();
    if lossy().next().is_none() || owned && seconds < all / 2.0 {
        return Some(f64::INFINITY);
    }
    Some(
        lossy()
            .map(|(rank, seconds)| rank.kbps.unwrap_or_default() * seconds)
            .sum::<f64>()
            / seconds,
    )
}

impl Profile {
    /// Whether this quality may not be taken. A name that no step knows is judged by its codec.
    pub fn refuses(&self, label: &str) -> bool {
        let label = label.trim().to_lowercase();
        let named = || {
            self.steps
                .iter()
                .filter(|step| !step.quality.trim().is_empty())
        };
        if label.is_empty() || named().next().is_none() {
            return false;
        }
        let same = |name: &str| {
            let name = name.trim().to_lowercase();
            !name.is_empty() && (label.contains(&name) || name.contains(&label))
        };
        let refused = |steps: Vec<&Step>| !steps.iter().any(|step| step.allowed);
        let by_name: Vec<&Step> = named().filter(|step| same(&step.quality)).collect();
        if !by_name.is_empty() {
            return refused(by_name);
        }
        let by_codec: Vec<&Step> = read_label(&label).0.map_or_else(Vec::new, |codec| {
            named()
                .filter(|step| {
                    Rung::of(step)
                        .codec
                        .is_some_and(|own| own.eq_ignore_ascii_case(codec))
                })
                .collect()
        });
        if by_codec.is_empty() {
            !self.formats.iter().any(|format| same(format))
        } else {
            refused(by_codec)
        }
    }
}

fn ticked<'a>(profile: &'a Profile, label: &str) -> Option<&'a Step> {
    profile.steps.iter().find(|step| {
        step.allowed && !step.quality.trim().is_empty() && step.quality.eq_ignore_ascii_case(label)
    })
}

impl Profile {
    /// Where upgrading stops. `None` when this profile does not upgrade at all.
    fn goal(&self) -> Option<&str> {
        self.cutoff
            .as_deref()
            .filter(|cutoff| self.upgrades && !self.steps.is_empty() && !cutoff.trim().is_empty())
    }

    pub fn is_enough(&self, file: &Audio) -> bool {
        self.goal().is_none_or(|goal| {
            ticked(self, goal).is_some_and(|goal| {
                step_of(file, self).is_some_and(|step| step.priority <= goal.priority)
            })
        })
    }

    pub fn is_label_enough(&self, label: &str) -> bool {
        self.goal().is_none_or(|goal| {
            ticked(self, goal).is_some_and(|goal| {
                ticked(self, label).is_some_and(|step| step.priority <= goal.priority)
            })
        })
    }
}

/// As in `AudiobookStatusEvaluator.cs`.
pub fn status(
    is_downloading: bool,
    has_any_file: bool,
    pinned: Option<&str>,
    profile: Option<&Profile>,
    files: &[Audio],
) -> Status {
    if is_downloading {
        return Status::Downloading;
    }
    if !has_any_file {
        return Status::NoFile;
    }
    let Some(profile) = profile else {
        return Status::Match;
    };
    let wanted: Vec<String> = profile
        .formats
        .iter()
        .map(|format| format.trim().to_lowercase())
        .filter(|format| !format.is_empty())
        .collect();
    let clean = |text: &Option<String>| text.as_deref().unwrap_or_default().trim().to_lowercase();
    let usable: Vec<&Audio> = files
        .iter()
        .filter(|file| {
            let format = [
                clean(&file.format),
                clean(&file.container),
                extension(file.path.as_deref()),
            ]
            .into_iter()
            .find(|format| !format.is_empty())
            .unwrap_or_default();
            wanted.is_empty() || wanted.iter().any(|wanted| format.contains(wanted.as_str()))
        })
        .collect();
    let is_enough = if usable.is_empty() {
        files.is_empty()
    } else if let Some(pinned) = pinned.filter(|pinned| !pinned.trim().is_empty()) {
        profile.is_label_enough(pinned)
    } else {
        usable.iter().any(|file| profile.is_enough(file))
    };
    if is_enough {
        Status::Match
    } else {
        Status::Mismatch
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(quality: &str, priority: i64) -> Step {
        Step {
            quality: quality.to_owned(),
            allowed: true,
            priority,
            ..Step::default()
        }
    }

    fn profile(cutoff: &str) -> Profile {
        Profile {
            steps: [
                "FLAC",
                "AAC 128kbps",
                "MP3 VBR",
                "MP3 128kbps",
                "AAC 64kbps",
                "MP3 64kbps",
            ]
            .iter()
            .zip(0..)
            .map(|(quality, priority)| step(quality, priority))
            .collect(),
            upgrades: true,
            cutoff: Some(cutoff.to_owned()),
            ..Profile::default()
        }
    }

    fn audio(codec: &str, bitrate: Option<i64>) -> Audio {
        Audio {
            codec: Some(codec.to_owned()),
            bitrate,
            ..Audio::default()
        }
    }

    #[test]
    fn finds_the_step_of_a_file() {
        let profile = profile("MP3 128kbps");
        for (codec, bitrate, expected) in [
            ("mp3", Some(320_000), "MP3 128kbps"),
            ("mp3", Some(127_241), "MP3 128kbps"),
            ("mp3", Some(122_000), "MP3 128kbps"),
            ("mp3", Some(121_000), "MP3 64kbps"),
            ("mp3", Some(20_000), "MP3 64kbps"),
            ("mp3", None, "MP3 VBR"),
            ("aac", None, "AAC 64kbps"),
            ("aac", Some(64), "AAC 64kbps"),
            ("flac", Some(1), "FLAC"),
        ] {
            let found = step_of(&audio(codec, bitrate), &profile).map(|step| step.quality.as_str());
            assert_eq!(found, Some(expected), "{codec} {bitrate:?}");
        }
        assert!(step_of(&audio("opus", Some(64_000)), &profile).is_none());
    }

    #[test]
    fn a_step_that_is_not_ticked_does_not_count() {
        let mut profile = profile("MP3 64kbps");
        profile.steps[3].allowed = false;
        assert!(step_of(&audio("mp3", Some(128_000)), &profile).is_none());
        assert!(!profile.is_enough(&audio("mp3", Some(128_000))));
    }

    #[test]
    fn a_profile_without_upgrades_is_always_content() {
        let mut profile = profile("FLAC");
        assert!(!profile.is_enough(&audio("mp3", Some(64_000))));
        profile.upgrades = false;
        assert!(profile.is_enough(&audio("mp3", Some(64_000))));
    }
}
