//! The addresses for other programs.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{
    Book,
    add::{self, Added, Metadata, Request},
    audible, by_asin,
    follow::{self, Followed, Wish},
    region, search,
    shelf::{self, Kind, Shelf},
};
use crate::{
    Shared,
    error::{Error, Result},
    library,
    search::{Who, choose::Candidate},
};

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Asked {
    query: String,
    name: String,
    asin: Option<String>,
    region: Option<String>,
    language: Option<String>,
    limit: Option<usize>,
    return_limit: Option<usize>,
}

fn needs(text: &str, name: &str) -> Result<()> {
    if text.trim().is_empty() {
        Err(Error::bad(format!("{name} is required")))
    } else {
        Ok(())
    }
}

fn value(book: &Book) -> Value {
    serde_json::to_value(book).unwrap_or_default()
}

/// A book as `AudibleSearchResult`.
fn result(book: &Book) -> Value {
    let mut answer = value(book);
    answer["runtimeLengthMin"] = book.minutes.into();
    answer["runtimeMinutes"] = book.minutes.into();
    answer["link"] = book.link().into();
    answer
}

/// A book as `AuthorCatalogBookItem`.
fn item(book: &Book) -> Value {
    let main = book.series.first();
    json!({
        "asin": book.asin,
        "title": book.title,
        "subtitle": book.subtitle,
        "authors": book.authors.iter().map(|author| &author.name).collect::<Vec<_>>(),
        "imageUrl": book.image,
        "runtime": book.minutes,
        "language": book.language,
        "publisher": book.publisher,
        "narrators": book.narrators.iter().map(|narrator| &narrator.name).collect::<Vec<_>>(),
        "genres": book.genres.iter().map(|genre| &genre.name).collect::<Vec<_>>(),
        "series": main.map(|series| &series.name),
        "seriesNumber": main.and_then(|series| series.position.as_ref()),
        "publishedDate": book.released,
        "isbn": book.isbn,
        "link": book.link(),
        "metadataSource": "Audible",
    })
}

/// A book as `MetadataSearchResult`.
fn found(book: &Book) -> Value {
    let main = book.series.first();
    let genres: Vec<_> = book
        .genres
        .iter()
        .map(|genre| genre.name.as_str())
        .collect();
    json!({
        "id": book.asin,
        "title": book.title,
        "subtitle": book.subtitle,
        "artist": book.author(),
        "author": book.author(),
        "album": main.map_or(&book.title, |series| &series.name),
        "category": if genres.is_empty() { "Audiobook".to_owned() } else { genres.join(", ") },
        "source": "Audible",
        "sourceLink": book.link(),
        "productUrl": book.link(),
        "publishedDate": book.released.as_deref().unwrap_or("1970-01-01"),
        "format": "Audiobook",
        "score": 0,
        "description": book.description,
        "publisher": book.publisher,
        "language": book.language,
        "runtime": book.minutes,
        "narrator": book.narrators.iter().map(|narrator| narrator.name.as_str()).collect::<Vec<_>>().join(", "),
        "series": main.map(|series| &series.name),
        "seriesNumber": main.and_then(|series| series.position.as_ref()),
        "seriesList": book.series.iter().map(|series| &series.name).collect::<Vec<_>>(),
        "imageUrl": book.image,
        "asin": book.asin,
        "isbn": book.isbn.iter().collect::<Vec<_>>(),
        "genres": genres,
        "isEnriched": true,
        "metadataSource": "Audible",
    })
}

pub async fn search_audible(
    State(app): State<Shared>,
    Query(asked): Query<Asked>,
) -> Result<Json<Value>> {
    needs(&asked.query, "Query parameter")?;
    let books = search(
        &app,
        &asked.query,
        &region(&app, asked.region.as_deref()).await?,
        asked.language.as_deref(),
    )
    .await?;
    Ok(Json(
        json!({ "results": books.iter().map(result).collect::<Vec<_>>(), "totalResults": books.len(), "providerUnavailable": false }),
    ))
}

pub async fn search_intelligent(
    State(app): State<Shared>,
    Query(asked): Query<Asked>,
) -> Result<Json<Vec<Value>>> {
    needs(&asked.query, "Query parameter")?;
    let books = search(
        &app,
        &asked.query,
        &region(&app, asked.region.as_deref()).await?,
        asked.language.as_deref(),
    )
    .await?;
    Ok(Json(
        books
            .iter()
            .take(asked.return_limit.unwrap_or(50))
            .map(found)
            .collect(),
    ))
}

pub async fn search_title(
    State(app): State<Shared>,
    Query(asked): Query<Asked>,
) -> Result<Json<Vec<Value>>> {
    needs(&asked.query, "Query parameter")?;
    let region = region(&app, asked.region.as_deref()).await?;
    let books = search(&app, &asked.query, &region, None).await?;
    let from = format!("https://www.{}", audible::shop(&region));
    Ok(Json(
        books
            .iter()
            .take(asked.limit.unwrap_or(10))
            .map(|book| json!({ "metadata": value(book), "source": "Audible", "sourceUrl": from }))
            .collect(),
    ))
}

pub async fn search_series(
    State(app): State<Shared>,
    Query(asked): Query<Asked>,
) -> Result<Json<Vec<Value>>> {
    needs(&asked.name, "name query parameter")?;
    let region = region(&app, asked.region.as_deref()).await?;
    let all = audible::all_series(&app.catalog, &asked.name, &region).await?;
    Ok(Json(all.iter().map(|series| json!({ "asin": series.asin, "name": series.name, "region": region, "position": series.position, "image": series.image })).collect()))
}

pub async fn series_by_asin(
    State(app): State<Shared>,
    Path(asin): Path<String>,
    Query(asked): Query<Asked>,
) -> Result<Json<Vec<Value>>> {
    let region = region(&app, asked.region.as_deref()).await?;
    let (_, books) = audible::series(&app.catalog, &asin, &region)
        .await?
        .ok_or_else(|| Error::not_found("Series not found"))?;
    Ok(Json(books.iter().map(result).collect()))
}

/// A release for other programs, without its addresses, which can have keys in them. `id` starts its download.
fn release(id: &str, candidate: &Candidate) -> Value {
    let release = &candidate.release;
    json!({
        "id": id,
        "downloadReference": id,
        "title": release.title,
        "artist": release.author,
        "size": release.size,
        "seeders": release.seeders,
        "leechers": release.leechers,
        "source": release.indexer_name,
        "indexerId": release.indexer,
        "downloadType": release.kind.name(),
        "quality": release.quality,
        "language": release.language,
        "narrator": release.narrator,
        "publishedDate": release.published.map(|at| crate::json::utc_date(&crate::dates::stored(at))),
        "score": candidate.score.points,
        "rejections": candidate.problems(),
    })
}

/// Releases for any words, as they are.
pub async fn search_indexers(
    State(app): State<Shared>,
    Query(asked): Query<Asked>,
) -> Result<Json<Vec<Value>>> {
    needs(&asked.query, "Query parameter")?;
    let found = crate::search::everywhere(&app, &asked.query, Who::Person).await?;
    let ids = app.shown.keep(found.releases.iter().cloned());
    Ok(Json(
        ids.iter()
            .zip(&found.releases)
            .map(|(id, release)| {
                json!({
                    "id": id,
                    "downloadReference": id,
                    "title": release.title,
                    "artist": release.author,
                    "size": release.size,
                    "seeders": release.seeders,
                    "leechers": release.leechers,
                    "source": release.indexer_name,
                    "indexerId": release.indexer,
                    "downloadType": release.kind.name(),
                    "quality": release.quality,
                    "language": release.language,
                })
            })
            .collect(),
    ))
}

/// Releases for a book of the library, with what speaks for and against each.
pub async fn releases(State(app): State<Shared>, Path(id): Path<i64>) -> Result<Json<Value>> {
    let wanted = crate::search::wanted::load(&app.db, id).await?;
    let search = crate::search::for_book(&app, &wanted, Who::Person).await?;
    let ids = app.shown.keep(
        search
            .candidates
            .iter()
            .map(|candidate| candidate.release.clone()),
    );
    let all: Vec<Value> = ids
        .iter()
        .zip(&search.candidates)
        .map(|(id, candidate)| release(id, candidate))
        .collect();
    Ok(Json(
        json!({ "query": search.query, "problems": search.problems, "releases": all }),
    ))
}

pub async fn metadata(
    State(app): State<Shared>,
    Path(asin): Path<String>,
    Query(asked): Query<Asked>,
) -> Result<Json<Value>> {
    let region = region(&app, asked.region.as_deref()).await?;
    let (book, source) = by_asin(&app, &asin, &region)
        .await?
        .ok_or_else(|| Error::not_found(format!("No metadata found for ASIN: {asin}")))?;
    let from = if source == "Audible" {
        format!("https://api.{}", audible::shop(&region))
    } else {
        "https://api.audnex.us".to_owned()
    };
    Ok(Json(
        json!({ "metadata": value(&book), "source": source, "sourceUrl": from }),
    ))
}

pub async fn metadata_audible(
    State(app): State<Shared>,
    Path(asin): Path<String>,
    Query(asked): Query<Asked>,
) -> Result<Json<Value>> {
    let region = region(&app, asked.region.as_deref()).await?;
    let book = audible::by_asin(&app.catalog, &asin, &region)
        .await?
        .ok_or_else(|| Error::not_found(format!("No metadata found for ASIN: {asin}")))?;
    Ok(Json(value(&book)))
}

pub async fn asin_from_isbn(
    State(app): State<Shared>,
    Path(isbn): Path<String>,
    Query(asked): Query<Asked>,
) -> Result<Response> {
    let region = region(&app, asked.region.as_deref()).await?;
    let wanted =
        library::normalize("Isbn", &isbn).ok_or_else(|| Error::bad("This is not an ISBN."))?;
    let books = search(&app, &wanted, &region, None).await?;
    let found = books.iter().find(|book| {
        book.isbn
            .as_deref()
            .and_then(|known| library::normalize("Isbn", known))
            .as_ref()
            == Some(&wanted)
    });
    Ok(match found {
        Some(book) => Json(json!({ "success": true, "asin": book.asin })).into_response(),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({ "success": false, "error": "ASIN not found" })),
        )
            .into_response(),
    })
}

async fn load(app: &Shared, kind: Kind, asked: &Asked, is_fresh: bool) -> Result<Shelf> {
    needs(&asked.name, &format!("{} name", kind.word()))?;
    let region = region(app, asked.region.as_deref()).await?;
    let shelf = shelf::load(
        app,
        kind,
        &asked.name,
        &region,
        asked.asin.clone(),
        is_fresh,
    )
    .await?;
    shelf.ok_or_else(|| Error::not_found(format!("{} not found", kind.word())))
}

async fn about(app: &Shared, kind: Kind, asked: &Asked, is_fresh: bool) -> Result<Json<Value>> {
    let shelf = load(app, kind, asked, is_fresh).await?;
    let mut answer = json!({ "asin": shelf.entry.asin, "name": shelf.entry.name, "image": shelf.entry.image, "description": shelf.entry.description });
    match kind {
        Kind::Author => answer["similarAuthors"] = json!([]),
        Kind::Series => answer["totalBooks"] = shelf.books.len().into(),
    }
    Ok(Json(answer))
}

async fn books(app: &Shared, kind: Kind, asked: &Asked, is_fresh: bool) -> Result<Json<Value>> {
    let shelf = load(app, kind, asked, is_fresh).await?;
    let books = shelf::clean(app, shelf.books, None).await?;
    let word = if kind == Kind::Author {
        "author"
    } else {
        "series"
    };
    let mut answer = json!({ "books": books.iter().take(asked.limit.unwrap_or(250)).map(item).collect::<Vec<_>>(), "totalBooks": books.len() });
    answer[word] = json!({ "asin": shelf.entry.asin, "name": shelf.entry.name, "image": shelf.entry.image, "description": shelf.entry.description });
    Ok(Json(answer))
}

pub async fn author(State(app): State<Shared>, Query(asked): Query<Asked>) -> Result<Json<Value>> {
    about(&app, Kind::Author, &asked, false).await
}

pub async fn author_again(
    State(app): State<Shared>,
    Json(asked): Json<Asked>,
) -> Result<Json<Value>> {
    about(&app, Kind::Author, &asked, true).await
}

pub async fn author_books(
    State(app): State<Shared>,
    Query(asked): Query<Asked>,
) -> Result<Json<Value>> {
    books(&app, Kind::Author, &asked, false).await
}

pub async fn author_books_again(
    State(app): State<Shared>,
    Json(asked): Json<Asked>,
) -> Result<Json<Value>> {
    books(&app, Kind::Author, &asked, true).await
}

pub async fn series(State(app): State<Shared>, Query(asked): Query<Asked>) -> Result<Json<Value>> {
    about(&app, Kind::Series, &asked, false).await
}

pub async fn series_again(
    State(app): State<Shared>,
    Json(asked): Json<Asked>,
) -> Result<Json<Value>> {
    about(&app, Kind::Series, &asked, true).await
}

pub async fn series_books(
    State(app): State<Shared>,
    Query(asked): Query<Asked>,
) -> Result<Json<Value>> {
    books(&app, Kind::Series, &asked, false).await
}

pub async fn series_books_again(
    State(app): State<Shared>,
    Json(asked): Json<Asked>,
) -> Result<Json<Value>> {
    books(&app, Kind::Series, &asked, true).await
}

pub async fn add_book(State(app): State<Shared>, Json(request): Json<Request>) -> Result<Response> {
    let (status, message, id) = match add::add(&app, &request).await? {
        Added::New(id) => (
            StatusCode::OK,
            "Audiobook added to library successfully",
            id,
        ),
        Added::Known(id) => (
            StatusCode::CONFLICT,
            "Audiobook already exists in library",
            id,
        ),
    };
    let book = library::details(&app.db, id)
        .await?
        .ok_or_else(|| Error::not_found("Audiobook not found"))?;
    Ok((
        status,
        Json(json!({ "message": message, "audiobook": library::plain_answer(id, &book) })),
    )
        .into_response())
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Preview {
    metadata: Metadata,
    destination_root: Option<String>,
}

pub async fn preview_path(
    State(app): State<Shared>,
    Json(preview): Json<Preview>,
) -> Result<Json<Value>> {
    let folder = add::destination(
        &app,
        &preview.metadata,
        None,
        preview.destination_root.as_deref(),
    )
    .await?;
    let roots = crate::folders::all(&app.db).await?;
    let root = crate::folders::of(&roots, &folder)
        .map(|root| root.folder().to_path_buf())
        .unwrap_or_default();
    let relative = folder
        .strip_prefix(&root)
        .map(std::path::Path::to_path_buf)
        .unwrap_or_default();
    Ok(Json(
        json!({ "fullPath": folder, "relativePath": relative, "rootPath": root }),
    ))
}

async fn by_number(app: &Shared, asin: Option<&str>, isbn: Option<String>) -> Result<Json<Value>> {
    let id = add::known(app, asin, &isbn.into_iter().collect::<Vec<_>>())
        .await?
        .ok_or_else(|| Error::not_found("Audiobook not found"))?;
    let book = library::details(&app.db, id)
        .await?
        .ok_or_else(|| Error::not_found("Audiobook not found"))?;
    Ok(Json(library::plain_answer(id, &book)))
}

pub async fn book_by_asin(
    State(app): State<Shared>,
    Path(asin): Path<String>,
) -> Result<Json<Value>> {
    by_number(&app, Some(&asin), None).await
}

pub async fn book_by_isbn(
    State(app): State<Shared>,
    Path(isbn): Path<String>,
) -> Result<Json<Value>> {
    by_number(&app, None, Some(isbn)).await
}

pub async fn refresh(State(app): State<Shared>, Path(id): Path<i64>) -> Result<Json<Value>> {
    let (book, source) = add::refresh(&app, id).await?;
    Ok(Json(
        json!({ "message": "Metadata rescanned successfully", "audiobookId": id, "source": source, "asin": book.asin, "region": book.region }),
    ))
}

fn status(kind: Kind, followed: Option<&Followed>) -> Json<Value> {
    let word = if kind == Kind::Author {
        "monitoredAuthor"
    } else {
        "monitoredSeries"
    };
    let mut answer = json!({ "isMonitored": followed.is_some() });
    if let Some(followed) = followed {
        answer[word] = followed.answer();
    }
    Json(answer)
}

async fn is_followed(app: &Shared, kind: Kind, asked: &Asked) -> Result<Json<Value>> {
    needs(&asked.name, &format!("{} name", kind.word()))?;
    let region = asked.region.as_deref().map(audible::region);
    let language = asked
        .language
        .as_deref()
        .map(|language| follow::clean_language(Some(language), "english"));
    Ok(status(
        kind,
        follow::find(
            app,
            kind,
            &asked.name,
            region.as_deref(),
            language.as_deref(),
        )
        .await?
        .as_ref(),
    ))
}

async fn start(app: &Shared, kind: Kind, wish: &Wish) -> Result<Json<Value>> {
    let followed = follow::start(app, kind, wish).await?;
    let sync = follow::sync(app, &followed).await?;
    let mut answer = serde_json::to_value(&sync)?;
    answer["message"] = format!("{} monitoring enabled", kind.word()).into();
    answer[if kind == Kind::Author {
        "monitoredAuthor"
    } else {
        "monitoredSeries"
    }] = follow::one(app, kind, followed.id).await?.answer();
    Ok(Json(answer))
}

pub async fn author_followed(
    State(app): State<Shared>,
    Query(asked): Query<Asked>,
) -> Result<Json<Value>> {
    is_followed(&app, Kind::Author, &asked).await
}

pub async fn series_followed(
    State(app): State<Shared>,
    Query(asked): Query<Asked>,
) -> Result<Json<Value>> {
    is_followed(&app, Kind::Series, &asked).await
}

pub async fn follow_author(
    State(app): State<Shared>,
    Json(wish): Json<Wish>,
) -> Result<Json<Value>> {
    start(&app, Kind::Author, &wish).await
}

pub async fn follow_series(
    State(app): State<Shared>,
    Json(wish): Json<Wish>,
) -> Result<Json<Value>> {
    start(&app, Kind::Series, &wish).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewProfile {
    quality_profile_id: i64,
}

pub async fn author_profile(
    State(app): State<Shared>,
    Path(id): Path<i64>,
    Json(new): Json<NewProfile>,
) -> Result<Json<Value>> {
    Ok(Json(
        follow::set_profile(&app, Kind::Author, id, new.quality_profile_id)
            .await?
            .answer(),
    ))
}

pub async fn series_profile(
    State(app): State<Shared>,
    Path(id): Path<i64>,
    Json(new): Json<NewProfile>,
) -> Result<Json<Value>> {
    Ok(Json(
        follow::set_profile(&app, Kind::Series, id, new.quality_profile_id)
            .await?
            .answer(),
    ))
}

pub async fn unfollow_author(
    State(app): State<Shared>,
    Path(id): Path<i64>,
) -> Result<Json<Value>> {
    follow::stop(&app, Kind::Author, id).await?;
    Ok(Json(json!({ "message": "Author monitoring disabled" })))
}

pub async fn unfollow_series(
    State(app): State<Shared>,
    Path(id): Path<i64>,
) -> Result<Json<Value>> {
    follow::stop(&app, Kind::Series, id).await?;
    Ok(Json(json!({ "message": "Series monitoring disabled" })))
}
