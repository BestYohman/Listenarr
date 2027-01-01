//! The real release names that the C# version was made with, and what was decided about each of them.

use serde_json::Value;

use super::*;

fn fixture(name: &str) -> Value {
    let path = format!(
        "{}/../tests/Fixtures/AutomaticSearch/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn words(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn reference(book: &Value, facts: Option<&Value>) -> Reference {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let mut series = Vec::new();
    let mut narrators = Vec::new();
    if let Some(facts) = facts {
        series.push((text(&facts["series"]), text(&facts["seriesNumber"])));
        for member in facts["memberships"].as_array().into_iter().flatten() {
            series.push((text(&member["SeriesName"]), text(&member["SeriesNumber"])));
        }
        narrators = words(&facts["narrators"]);
    }
    Reference::new(&Facts {
        title: book["title"].as_str().unwrap_or_default(),
        subtitle: book["subtitle"].as_str(),
        authors: &words(&book["authors"]),
        narrators: &narrators,
        series,
        ..Facts::default()
    })
}

/// Only whether it is this book. Editions and languages were decided apart from these.
fn is_this(book: &Reference, name: &str, authors: &[String]) -> bool {
    let found = release::read(name, book, &names(authors));
    let supplied = names(authors);
    let is_same = supplied
        .iter()
        .any(|name| book.authors.iter().any(|author| same_person(author, name)));
    (supplied.is_empty() || book.authors.is_empty() || is_same)
        && found.complete
        && (found.credited || is_same)
}

#[test]
fn decides_like_the_c_sharp_version() {
    let releases = fixture("historical-releases.json");
    let releases = releases["cases"].as_array().unwrap();
    let facts = fixture("historical-reference-facts.json");
    let facts_of = |index: u64| {
        facts["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|facts| facts["index"] == index)
    };
    let revised = fixture("recall-adjudications-v6.json");
    let revised = revised["cases"].as_array().unwrap();
    let mut wrong = Vec::new();
    let mut compare = |release: &Value, facts: Option<&Value>, expected: bool, what: &str| {
        let name = release["releaseName"].as_str().unwrap();
        if is_this(&reference(&release["book"], facts), name, &[]) != expected {
            wrong.push(format!(
                "{what}: {name} for {} should be {expected}",
                release["book"]
            ));
        }
    };
    let mut count = 0;
    for case in fixture("historical-adjudications.json")["cases"]
        .as_array()
        .unwrap()
    {
        let index = case["index"].as_u64().unwrap();
        let change = revised
            .iter()
            .find(|change| change["index"] == index && change["context"] == "plain");
        let expected = change.unwrap_or(case)["expectedConfirmed"]
            .as_bool()
            .unwrap();
        compare(
            &releases[usize::try_from(index).unwrap()],
            None,
            expected,
            "plain",
        );
        count += 1;
    }
    for case in revised.iter().filter(|case| case["context"] == "full") {
        let index = case["index"].as_u64().unwrap();
        compare(
            &releases[usize::try_from(index).unwrap()],
            facts_of(index),
            case["expectedConfirmed"].as_bool().unwrap(),
            "full",
        );
    }
    // Wrong books that may never be taken, with everything that is known about the right one.
    for index in [
        4, 28, 35, 41, 46, 101, 115, 133, 163, 158, 430, 174, 292, 367, 378, 159, 306, 233, 3,
    ] {
        compare(
            &releases[usize::try_from(index).unwrap()],
            facts_of(index),
            false,
            "wrong book",
        );
    }
    for case in fixture("prowlarr-recall-pairs.json")["cases"]
        .as_array()
        .unwrap()
    {
        let facts = Some(&case["facts"]).filter(|facts| !facts.is_null());
        compare(
            case,
            facts,
            case["expectedConfirmed"].as_bool().unwrap(),
            "pair",
        );
    }
    assert!(count > 400);
    assert!(
        wrong.is_empty(),
        "{} are different:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn follows_the_policy() {
    let mut wrong = Vec::new();
    for case in fixture("identity-policy-v1.json")["cases"]
        .as_array()
        .unwrap()
    {
        let authors = words(&case["authors"]);
        let book = Reference::new(&Facts {
            title: case["title"].as_str().unwrap_or_default(),
            authors: &authors,
            ..Facts::default()
        });
        for result in case["results"].as_array().unwrap() {
            let name = result["title"].as_str().unwrap_or_default();
            let supplied = if result["origin"] == "ProviderSupplied" {
                words(&result["contributors"])
            } else {
                Vec::new()
            };
            let expected = result["expectedConfirmed"].as_bool().unwrap();
            if is_this(&book, name, &supplied) != expected {
                wrong.push(format!(
                    "{}: {name} by {supplied:?} should be {expected}",
                    case["id"]
                ));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} are different:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn looks_at_language_edition_and_narrator() {
    let authors = ["Ada Lowell".to_owned()];
    let narrators = ["Nora Reed".to_owned()];
    let facts = Facts {
        title: "A Quiet Harbor",
        authors: &authors,
        narrators: &narrators,
        language: Some("english"),
        ..Facts::default()
    };
    let book = Reference::new(&facts);
    let name = "Ada Lowell - A Quiet Harbor";
    let plain = Evidence {
        name,
        language_is_certain: true,
        ..Evidence::default()
    };
    assert_eq!(judge(&book, &plain), Verdict::Right);
    assert_eq!(
        judge(
            &book,
            &Evidence {
                language: Some("German"),
                ..plain.clone()
            }
        ),
        Verdict::Wrong("it is in german".into())
    );
    assert!(
        judge(
            &book,
            &Evidence {
                language: Some("en-US"),
                ..plain.clone()
            }
        )
        .is_right()
    );
    assert!(
        !judge(
            &book,
            &Evidence {
                narrator: Some("Someone Else"),
                ..plain.clone()
            }
        )
        .is_right()
    );
    assert!(
        judge(
            &book,
            &Evidence {
                narrator: Some("N. Reed"),
                ..plain.clone()
            }
        )
        .is_right()
    );
    assert!(
        !judge(
            &book,
            &Evidence {
                name: "Ada Lowell - A Quiet Harbor (Abridged)",
                ..plain.clone()
            }
        )
        .is_right()
    );
    assert!(
        judge(
            &book,
            &Evidence {
                name: "Ada Lowell - A Quiet Harbor (Unabridged) [MP3 64kbps]",
                ..plain.clone()
            }
        )
        .is_right()
    );
    assert!(matches!(
        judge(
            &book,
            &Evidence {
                name: "A Quiet Harbor",
                ..plain.clone()
            }
        ),
        Verdict::Maybe(_)
    ));
    assert!(matches!(
        judge(
            &book,
            &Evidence {
                name: "Ada Lowell - A Quiet Harbor Returns",
                ..plain
            }
        ),
        Verdict::Maybe(_)
    ));
}
