//! The catalog that Audible gives to everybody. Listenarr says who it is when it asks.

use std::collections::HashMap;

use serde_json::Value;

use super::{Book, Catalog, Genre, InSeries, Person, array, string};
use crate::{edit::REGIONS, error::Result, text};

const BOOK: &str =
    "media,product_attrs,product_desc,product_extended_attrs,contributors,series,category_ladders";
const SIZES: &str = "500,1000";

/// The address of the shop of a region, without its `www.`.
pub fn shop(region: &str) -> &'static str {
    match region {
        "ca" => "audible.ca",
        "uk" => "audible.co.uk",
        "au" => "audible.com.au",
        "fr" => "audible.fr",
        "de" => "audible.de",
        "jp" => "audible.co.jp",
        "it" => "audible.it",
        "in" => "audible.in",
        "es" => "audible.es",
        "br" => "audible.com.br",
        _ => "audible.com",
    }
}

fn locale(region: &str) -> &'static str {
    match region {
        "ca" => "en-CA",
        "uk" => "en-GB",
        "au" => "en-AU",
        "fr" => "fr-FR",
        "de" => "de-DE",
        "jp" => "ja-JP",
        "it" => "it-IT",
        "in" => "en-IN",
        "es" => "es-ES",
        "br" => "pt-BR",
        _ => "en-US",
    }
}

pub fn region(text: &str) -> String {
    let text = text.trim().to_lowercase();
    let text = if text == "gb" { "uk".to_owned() } else { text };
    if REGIONS.iter().any(|(code, _)| *code == text) {
        text
    } else {
        "us".to_owned()
    }
}

fn address(catalog: &Catalog, region: &str, path: &str, values: &[(&str, &str)]) -> String {
    let base = catalog
        .audible
        .clone()
        .unwrap_or_else(|| format!("https://api.{}", shop(region)));
    let query: Vec<String> = values
        .iter()
        .filter(|(_, value)| !value.trim().is_empty())
        .map(|(name, value)| format!("{name}={}", urlencoding::encode(value.trim())))
        .collect();
    format!("{base}/1.0/catalog/{path}?{}", query.join("&"))
}

fn image(product: &Value) -> Option<String> {
    let images = product.get("product_images").and_then(Value::as_object);
    let best = images.and_then(|images| {
        images
            .iter()
            .max_by_key(|(size, _)| size.parse::<i64>().unwrap_or(0))
    });
    best.and_then(|(_, address)| address.as_str().map(str::to_owned))
        .or_else(|| string(product, "cover_art_url"))
}

fn people(product: &Value, name: &str) -> Vec<Person> {
    array(product, name)
        .filter_map(|person| {
            Some(Person {
                asin: string(person, "asin"),
                name: string(person, "name")?,
            })
        })
        .collect()
}

/// A book, or nothing when the shop of this region only knows its number.
pub fn read(product: &Value, region: &str) -> Option<Book> {
    let mut genres: Vec<Genre> = Vec::new();
    for ladder in array(product, "category_ladders") {
        for (step, genre) in array(ladder, "ladder").enumerate() {
            let Some(name) = string(genre, "name") else {
                continue;
            };
            let genre = Genre {
                asin: string(genre, "id"),
                name,
                kind: Some(if step == 0 { "Genres" } else { "Tags" }.to_owned()),
            };
            if !genres.contains(&genre) {
                genres.push(genre);
            }
        }
    }
    let summary = [
        "publisher_summary",
        "merchandising_summary",
        "extended_product_description",
        "merchandising_description",
    ];
    Some(Book {
        asin: string(product, "asin")?,
        title: string(product, "title")?,
        subtitle: string(product, "subtitle"),
        authors: people(product, "authors"),
        narrators: people(product, "narrators"),
        publisher: string(product, "publisher_name"),
        publish_date: string(product, "publication_datetime"),
        description: summary.iter().find_map(|name| string(product, name)),
        image: image(product),
        minutes: product.get("runtime_length_min").and_then(Value::as_i64),
        language: string(product, "language"),
        genres,
        series: array(product, "series")
            .filter_map(|series| {
                Some(InSeries {
                    asin: string(series, "asin"),
                    name: string(series, "title")?,
                    position: string(series, "sequence"),
                })
            })
            .collect(),
        explicit: product.get("is_adult_product").and_then(Value::as_bool),
        released: string(product, "release_date"),
        isbn: string(product, "isbn"),
        region: Some(region.to_owned()),
        format: string(product, "format_type"),
        content_type: string(product, "content_type"),
        content_delivery_type: string(product, "content_delivery_type"),
        episode_type: string(product, "episode_type"),
        sku: string(product, "sku"),
    })
}

pub async fn by_asin(catalog: &Catalog, asin: &str, region: &str) -> Result<Option<Book>> {
    let address = address(
        catalog,
        region,
        &format!("products/{}", urlencoding::encode(asin)),
        &[("response_groups", BOOK), ("image_sizes", SIZES)],
    );
    Ok(catalog
        .ask(&address)
        .await?
        .and_then(|answer| read(answer.get("product")?, region)))
}

/// Several at once, in the order they were asked for.
pub async fn by_asins(catalog: &Catalog, asins: &[String], region: &str) -> Result<Vec<Book>> {
    let mut books: HashMap<String, Book> = HashMap::new();
    for some in asins.chunks(50) {
        let address = address(
            catalog,
            region,
            "products/",
            &[
                ("asins", &some.join(",")),
                ("response_groups", BOOK),
                ("image_sizes", SIZES),
            ],
        );
        let answer = catalog.ask(&address).await?.unwrap_or_default();
        books.extend(
            array(&answer, "products")
                .filter_map(|product| read(product, region))
                .map(|book| (book.asin.to_uppercase(), book)),
        );
    }
    Ok(asins
        .iter()
        .filter_map(|asin| books.remove(&asin.to_uppercase()))
        .collect())
}

/// Returns the books of a page, and how many there are in all. Names with accents are tried without them too.
pub async fn search(
    catalog: &Catalog,
    fields: &[(&str, &str)],
    sort: &str,
    page: usize,
    most: usize,
    region: &str,
) -> Result<(Vec<Book>, usize)> {
    let found = search_once(catalog, fields, sort, page, most, region).await?;
    let plain: Vec<(&str, String)> = fields
        .iter()
        .map(|(name, value)| (*name, text::without_marks(value)))
        .collect();
    if !found.0.is_empty()
        || plain
            .iter()
            .zip(fields)
            .all(|((_, plain), (_, value))| plain == value)
    {
        return Ok(found);
    }
    let plain: Vec<(&str, &str)> = plain
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    search_once(catalog, &plain, sort, page, most, region).await
}

async fn search_once(
    catalog: &Catalog,
    fields: &[(&str, &str)],
    sort: &str,
    page: usize,
    most: usize,
    region: &str,
) -> Result<(Vec<Book>, usize)> {
    let (most, page) = (
        most.clamp(1, 50).to_string(),
        page.saturating_sub(1).to_string(),
    );
    let mut values = vec![
        ("num_results", most.as_str()),
        ("page", &page),
        ("products_sort_by", sort),
        ("response_groups", BOOK),
        ("image_sizes", SIZES),
    ];
    values.extend(fields);
    let answer = catalog
        .ask(&address(catalog, region, "products/", &values))
        .await?
        .unwrap_or_default();
    let books: Vec<Book> = array(&answer, "products")
        .filter_map(|product| read(product, region))
        .collect();
    let total = answer
        .get("total_results")
        .and_then(Value::as_u64)
        .and_then(|total| usize::try_from(total).ok())
        .unwrap_or(books.len());
    Ok((books, total))
}

/// An author or a series.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub asin: Option<String>,
    pub name: String,
    pub image: Option<String>,
    pub description: Option<String>,
    pub position: Option<String>,
}

/// The same name first, then names that hold it.
fn best_first(mut entries: Vec<Entry>, name: &str) -> Vec<Entry> {
    let wanted = text::sort_key(name);
    let mut known = Vec::new();
    entries.retain(|entry| {
        let key = text::sort_key(&entry.name);
        let is_new = !known.contains(&(entry.asin.clone(), key.clone()));
        known.push((entry.asin.clone(), key.clone()));
        is_new && !key.is_empty() && (key.contains(&wanted) || wanted.contains(&key))
    });
    entries.sort_by_key(|entry| (text::sort_key(&entry.name) != wanted, entry.asin.is_none()));
    entries
}

pub async fn authors(catalog: &Catalog, name: &str, region: &str) -> Result<Vec<Entry>> {
    let (books, _) = search(catalog, &[("author", name)], "Relevance", 1, 10, region).await?;
    let all = books
        .into_iter()
        .flat_map(|book| book.authors)
        .map(|author| Entry {
            asin: author.asin,
            name: author.name,
            ..Entry::default()
        })
        .collect();
    Ok(best_first(all, name))
}

pub async fn author(catalog: &Catalog, asin: &str, region: &str) -> Result<Option<Entry>> {
    let address = address(
        catalog,
        region,
        &format!("contributors/{}", urlencoding::encode(asin)),
        &[("locale", locale(region))],
    );
    Ok(catalog.ask(&address).await?.and_then(|answer| {
        let found = answer.get("contributor")?;
        Some(Entry {
            asin: string(found, "contributor_id").or_else(|| Some(asin.to_owned())),
            name: string(found, "name")?,
            image: string(found, "profile_image_url"),
            description: string(found, "bio"),
            position: None,
        })
    }))
}

pub async fn all_series(catalog: &Catalog, name: &str, region: &str) -> Result<Vec<Entry>> {
    let mut all = Vec::new();
    for (field, sort) in [("title", "Title"), ("keywords", "Relevance")] {
        let (books, _) = search(catalog, &[(field, name)], sort, 1, 25, region).await?;
        all.extend(books.into_iter().flat_map(|book| {
            let image = book.image;
            book.series.into_iter().map(move |series| Entry {
                asin: series.asin,
                name: series.name,
                image: image.clone(),
                description: None,
                position: series.position,
            })
        }));
    }
    Ok(best_first(all, name))
}

/// A series with its books, in their order.
pub async fn series(
    catalog: &Catalog,
    asin: &str,
    region: &str,
) -> Result<Option<(Entry, Vec<Book>)>> {
    let groups = "relationships,product_attrs,product_desc,product_extended_attrs,media";
    let address = address(
        catalog,
        region,
        &format!("products/{}", urlencoding::encode(asin)),
        &[("response_groups", groups), ("image_sizes", SIZES)],
    );
    let Some(answer) = catalog.ask(&address).await? else {
        return Ok(None);
    };
    let Some(product) = answer.get("product") else {
        return Ok(None);
    };
    let mut places: Vec<(String, Option<String>)> = Vec::new();
    for item in array(product, "relationships") {
        // Its own parts only. A book also names the series that it is in.
        if string(item, "relationship_to_product").is_some_and(|direction| direction == "parent") {
            continue;
        }
        if let Some(asin) = string(item, "asin").filter(|asin| {
            !places
                .iter()
                .any(|(known, _)| known.eq_ignore_ascii_case(asin))
        }) {
            places.push((
                asin,
                string(item, "sequence").or_else(|| string(item, "sort")),
            ));
        }
    }
    places.sort_by(|a, b| {
        let number = |place: &Option<String>| {
            place
                .as_deref()
                .and_then(|place| place.parse::<f64>().ok())
                .unwrap_or(f64::MAX)
        };
        number(&a.1).total_cmp(&number(&b.1))
    });
    let asins: Vec<String> = places.iter().map(|(asin, _)| asin.clone()).collect();
    let mut books = by_asins(catalog, &asins, region).await?;
    for book in &mut books {
        let place = places
            .iter()
            .find(|(asin, _)| asin.eq_ignore_ascii_case(&book.asin))
            .and_then(|(_, place)| place.clone());
        for series in book.series.iter_mut().filter(|series| {
            series
                .asin
                .as_deref()
                .is_some_and(|known| known.eq_ignore_ascii_case(asin))
        }) {
            series.position = series.position.take().or_else(|| place.clone());
        }
    }
    let entry = Entry {
        asin: string(product, "asin").or_else(|| Some(asin.to_owned())),
        name: string(product, "title").unwrap_or_default(),
        image: image(product),
        description: string(product, "publisher_summary")
            .or_else(|| string(product, "extended_product_description")),
        position: None,
    };
    Ok(Some((entry, books)))
}
