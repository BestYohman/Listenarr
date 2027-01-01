//! Names of release groups and other small things that are known. The list is the one of the C# version.

use std::sync::LazyLock;

use serde::Deserialize;

use super::text::canonical;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Labels {
    labels: Vec<Label>,
    series_aliases: Vec<Alias>,
    pub series_descriptors: Vec<String>,
    pub series_word_pairs: Vec<Pair>,
    name_particles: Vec<String>,
    name_suffixes: Vec<String>,
    collective_credits: Vec<String>,
}

#[derive(Deserialize)]
pub struct Label {
    name: String,
    kind: String,
    placements: String,
}

impl Label {
    pub fn is_group(&self) -> bool {
        self.kind == "Group"
    }

    pub fn can_be(&self, placement: &str) -> bool {
        self.placements.split(", ").any(|known| known == placement)
    }
}

#[derive(Deserialize)]
struct Alias {
    canonical: String,
    alias: String,
}

#[derive(Deserialize)]
pub struct Pair {
    pub singular: String,
    pub plural: String,
}

pub static LABELS: LazyLock<Labels> = LazyLock::new(|| {
    serde_json::from_str(include_str!("labels.json"))
        .expect("The list of labels is part of the program")
});

fn has(list: &[String], word: &str) -> bool {
    list.iter().any(|known| known.eq_ignore_ascii_case(word))
}

impl Labels {
    pub fn find(&self, text: &str) -> Option<&Label> {
        let text = canonical(text);
        self.labels
            .iter()
            .find(|label| label.name.eq_ignore_ascii_case(&text))
    }

    pub fn aliases<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> {
        self.series_aliases
            .iter()
            .filter(move |alias| alias.canonical.eq_ignore_ascii_case(name))
            .map(|alias| alias.alias.as_str())
    }

    pub fn is_particle(&self, word: &str) -> bool {
        has(&self.name_particles, word)
    }

    pub fn is_suffix(&self, word: &str) -> bool {
        has(&self.name_suffixes, word)
    }

    /// "Full Cast" is nobody in particular.
    pub fn is_collective(&self, name: &str) -> bool {
        has(&self.collective_credits, name)
    }
}
