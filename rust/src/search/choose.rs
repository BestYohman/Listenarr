//! Which release is taken. As in `AutomaticSearchScoringService.cs` and `UpgradeCandidatePolicy.cs`.

use std::collections::{HashMap, HashSet};

use super::{
    release::{Kind, Release},
    score::{self, Score, score},
    wanted::{Wanted, audio, status},
};
use crate::{
    indexers::Indexer,
    matching::{self, Evidence, Verdict},
    quality,
};

#[derive(Clone, Debug)]
pub struct Candidate {
    pub release: Release,
    pub verdict: Verdict,
    pub score: Score,
    /// Why it does not take the place of the copy that is there.
    pub not_better: Option<String>,
}

impl Candidate {
    pub fn new(wanted: &Wanted, release: Release, indexers: &HashMap<i64, Indexer>) -> Self {
        let evidence = Evidence {
            name: release.name.as_deref().unwrap_or(&release.title),
            authors: &release.authors,
            narrator: release.narrator.as_deref(),
            language: release.language(),
            language_is_certain: release.language_is_certain,
            ..Evidence::default()
        };
        let verdict = matching::judge(&wanted.reference, &evidence);
        let score = match &wanted.profile {
            Some(profile) => score(&release, profile, indexers.get(&release.indexer)),
            None => Score {
                points: -1,
                problems: vec!["The book has no quality profile".into()],
                is_low: false,
            },
        };
        Self {
            release,
            verdict,
            score,
            not_better: None,
        }
    }

    /// It is this book, and nothing but a low score is against it.
    fn is_possible(&self) -> bool {
        self.verdict.is_right() && self.score.problems.is_empty()
    }

    fn is_good(&self) -> bool {
        self.is_possible() && !self.score.is_low && self.not_better.is_none()
    }

    /// Everything that is against it, for people.
    pub fn problems(&self) -> Vec<String> {
        let verdict = self.verdict.reason().map(|reason| {
            let mut text = reason.to_owned();
            if let Some(first) = text.get(..1) {
                text.replace_range(..1, &first.to_uppercase());
            }
            text
        });
        let low = self.score.is_low.then(|| "Too few points".to_owned());
        verdict
            .into_iter()
            .chain(self.score.problems.iter().cloned())
            .chain(low)
            .chain(self.not_better.clone())
            .collect()
    }
}

/// The best first. What may not be taken comes last.
pub fn sort(candidates: &mut [Candidate]) {
    candidates.sort_by(|a, b| {
        (
            b.is_good(),
            b.is_possible(),
            b.verdict.is_right(),
            b.score.points,
            b.release.seeders,
        )
            .cmp(&(
                a.is_good(),
                a.is_possible(),
                a.verdict.is_right(),
                a.score.points,
                a.release.seeders,
            ))
            .then_with(|| {
                (a.release.indexer, &a.release.id).cmp(&(b.release.indexer, &b.release.id))
            })
    });
}

/// Releases that were downloaded for this book before. Ones that failed may be tried again, as they are on the
/// blocklist when they should not be.
fn tried(wanted: &Wanted, only_blocked: bool) -> HashSet<String> {
    wanted
        .earlier
        .iter()
        .filter(|download| {
            if only_blocked {
                download.status == status::IMPORT_BLOCKED
            } else {
                download.status != status::FAILED
            }
        })
        .filter_map(|download| Some(download.identity.as_ref()?.to_lowercase()))
        .collect()
}

fn is_in(release: &Release, known: &HashSet<String>) -> bool {
    release
        .identity()
        .is_some_and(|identity| known.contains(&identity.to_lowercase()))
}

/// Without the blocked ones, and without the ones that could not be imported before.
pub fn usable(wanted: &Wanted, releases: Vec<Release>, blocked: &HashSet<String>) -> Vec<Release> {
    let tried = if wanted.files.is_empty() {
        tried(wanted, true)
    } else {
        HashSet::new()
    };
    releases
        .into_iter()
        .filter(|release| !is_in(release, blocked) && !is_in(release, &tried))
        .collect()
}

/// With the quality that each release will really have, where the book is there already and has to become better.
pub fn candidates(
    wanted: &Wanted,
    mut releases: Vec<Release>,
    indexers: &HashMap<i64, Indexer>,
) -> Vec<Candidate> {
    if let (false, Some(profile)) = (wanted.files.is_empty(), &wanted.profile) {
        let seconds = wanted.measured().or(wanted.listed);
        for release in &mut releases {
            match score::estimate(release, seconds, profile) {
                Ok(Some(label)) => release.quality = Some(label),
                Ok(None) => {}
                Err(()) => release.quality = None,
            }
        }
    }
    let mut all: Vec<Candidate> = releases
        .into_iter()
        .map(|release| Candidate::new(wanted, release, indexers))
        .collect();
    compare(wanted, &mut all);
    sort(&mut all);
    all
}

/// Marks what is not better than the copy that is there.
#[allow(clippy::cast_precision_loss)]
fn compare(wanted: &Wanted, candidates: &mut [Candidate]) {
    let (false, Some(profile)) = (wanted.files.is_empty(), &wanted.profile) else {
        return;
    };
    let is_timed = wanted
        .files
        .iter()
        .all(|file| file.seconds.is_some_and(|seconds| seconds > 0.0));
    let files: Vec<_> = wanted
        .files
        .iter()
        .map(|file| {
            (
                quality::rank(&audio(file), profile),
                if is_timed {
                    file.seconds.unwrap_or(1.0)
                } else {
                    1.0
                },
            )
        })
        .collect();
    let placed: Vec<_> = files
        .iter()
        .filter(|(rank, _)| rank.step.is_some())
        .copied()
        .collect();
    let best = quality::typical(&placed, false);
    let sound = quality::average(&files, true);
    let owned: Option<i64> = wanted
        .files
        .iter()
        .map(|file| file.size.filter(|size| *size > 0))
        .sum();
    let tried = tried(wanted, false);
    for candidate in candidates {
        let release = &candidate.release;
        let label = release.quality().unwrap_or_default();
        let rank = quality::rank_of_label(label, profile);
        candidate.not_better = if !profile.upgrades {
            Some("Upgrades are switched off in the quality profile".to_owned())
        } else if !rank.step.is_some_and(|step| step.allowed) {
            Some("Its quality cannot be worked out from the listing".to_owned())
        } else if best.is_some_and(|best| rank.order() >= best.order()) {
            Some(format!("\"{label}\" is not better than what is there"))
        } else if best.is_some() && !quality::sounds_as_good(rank.kbps, sound) {
            Some(format!(
                "\"{label}\" would not sound as good as what is there"
            ))
        } else if owned
            .is_some_and(|owned| (release.size - owned).abs() as f64 <= owned as f64 * 0.005)
        {
            Some(
                "It is as large as what is there, so these are most likely the same files"
                    .to_owned(),
            )
        } else if is_in(release, &tried) {
            Some("It was already downloaded for this book".to_owned())
        } else {
            None
        };
    }
}

/// The one that is taken without anybody looking at it.
pub fn best<'a>(wanted: &Wanted, candidates: &'a [Candidate]) -> Option<&'a Candidate> {
    let first = |a: &&Candidate, b: &&Candidate| {
        b.score.points.cmp(&a.score.points).then_with(|| {
            (a.release.indexer, &a.release.id).cmp(&(b.release.indexer, &b.release.id))
        })
    };
    if wanted.files.is_empty() {
        // A low score is better than no book.
        return candidates
            .iter()
            .filter(|candidate| candidate.is_good())
            .min_by(first)
            .or_else(|| {
                candidates
                    .iter()
                    .filter(|candidate| candidate.is_possible())
                    .min_by(first)
            });
    }
    let profile = wanted.profile.as_ref()?;
    let step = |candidate: &Candidate| {
        quality::rank_of_label(candidate.release.quality().unwrap_or_default(), profile).order()
    };
    candidates
        .iter()
        .filter(|candidate| candidate.is_possible() && candidate.not_better.is_none())
        .min_by(|a, b| step(a).cmp(&step(b)).then_with(|| first(a, b)))
}

/// The other program that downloads it, or nothing for what Listenarr downloads itself.
pub fn client(clients: &[crate::clients::Client], kind: Kind) -> Option<&crate::clients::Client> {
    let kinds: &[&str] = match kind {
        Kind::Torrent => &["qbittorrent", "transmission", "deluge"],
        Kind::Usenet => &["sabnzbd", "nzbget"],
        Kind::Direct => &[],
    };
    kinds.iter().find_map(|kind| {
        clients
            .iter()
            .find(|client| client.is_enabled && client.is(kind))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        library::File,
        quality::{Profile, Step},
        search::wanted::Earlier,
    };

    fn wanted(files: Vec<File>) -> Wanted {
        let step = |(priority, quality): (i64, &str)| Step {
            quality: quality.into(),
            allowed: true,
            priority,
            ..Step::default()
        };
        let profile = Profile {
            steps: [
                (0, "AAC 128kbps"),
                (1, "MP3 128kbps"),
                (2, "AAC 64kbps"),
                (3, "MP3 64kbps"),
            ]
            .map(step)
            .into(),
            upgrades: true,
            cutoff: Some("AAC 128kbps".into()),
            ..Profile::default()
        };
        Wanted::for_test("A Quiet Harbor", "Ada Lowell", profile, files)
    }

    fn file(codec: &str, bitrate: i64) -> File {
        File {
            id: 1,
            path: Some("x".into()),
            size: Some(bitrate * 36_000 / 8),
            seconds: Some(36_000.0),
            format: None,
            container: None,
            codec: Some(codec.into()),
            bitrate: Some(bitrate),
            sample_rate: None,
            channels: None,
            source: None,
            created: "2026-10-01 10:00:00".into(),
        }
    }

    fn release(title: &str, size_mb: i64) -> Release {
        Release {
            id: title.into(),
            title: title.into(),
            size: size_mb << 20,
            kind: Kind::Usenet,
            url: Some("u".into()),
            ..Release::default()
        }
    }

    fn pick(wanted: &Wanted, releases: Vec<Release>) -> Option<String> {
        let releases = usable(wanted, releases, &HashSet::new());
        let all = candidates(wanted, releases, &HashMap::new());
        best(wanted, &all).map(|best| best.release.title.clone())
    }

    #[test]
    fn takes_only_the_right_book() {
        let releases = vec![
            release("Ada Lowell - A Quiet Harbor Returns", 300),
            release("A Quiet Harbor", 300),
        ];
        assert_eq!(pick(&wanted(Vec::new()), releases.clone()), None);
        let right = [releases, vec![release("Ada Lowell - A Quiet Harbor", 300)]].concat();
        assert_eq!(
            pick(&wanted(Vec::new()), right).as_deref(),
            Some("Ada Lowell - A Quiet Harbor")
        );
    }

    #[test]
    fn upgrades_only_to_something_better() {
        let owned = wanted(vec![file("mp3", 64_000)]);
        // 600 MB in ten hours are 130 kbps for a post of Usenet, 290 MB are 63.
        let better = release("Ada Lowell - A Quiet Harbor m4b", 620);
        let same = release("Ada Lowell - A Quiet Harbor mp3", 290);
        assert_eq!(
            pick(&owned, vec![same.clone(), better.clone()]),
            Some(better.title.clone())
        );
        assert_eq!(pick(&owned, vec![same]), None);
        let mut tried = wanted(vec![file("mp3", 64_000)]);
        tried.earlier.push(Earlier {
            status: status::MOVED,
            identity: better.identity(),
            started: "2026-10-01 09:00:00".into(),
            is_question: false,
        });
        assert_eq!(pick(&tried, vec![better.clone()]), None);
        tried.earlier[0].status = status::FAILED;
        assert!(pick(&tried, vec![better]).is_some());
    }

    #[test]
    fn leaves_some_copies_alone() {
        assert_eq!(
            wanted(vec![file("mp3", 64_000)]).reason_not_to_upgrade(),
            None
        );
        let mut other = wanted(vec![file("mp3", 64_000)]);
        other.listed = Some(20_000.0);
        assert!(other.reason_not_to_upgrade().is_some());
        let unmeasured = File {
            bitrate: None,
            ..file("mp3", 1)
        };
        assert!(wanted(vec![unmeasured]).reason_not_to_upgrade().is_some());
        assert!(wanted(vec![file("aac", 128_000)]).is_good_enough());
    }
}
