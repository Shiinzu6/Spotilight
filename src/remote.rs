//! Requêtes Spotify exécutées par le thread de la bibliothèque.
use crate::langue::{a_traduire, est, est_rempli, tr};
use crate::{
    account::{Method, Result, Session},
    catalog::{self, Collection},
    player::Item,
};
use serde_json::{json, Value};

pub enum Job {
    Next(String, u8, usize),
    Search(String, usize),
    Like(String, bool),
    Check(Vec<String>),
    Cover(String),
    Detail(String),
}

#[derive(Default, Clone)]
pub struct Detail {
    pub entity: Item,
    pub tracks: Collection,
    pub releases: Vec<Item>,
    pub credits: Vec<String>,
}

#[derive(Clone)]
pub enum Answer {
    Next(String, u8, usize, Result<(Vec<Item>, Option<usize>)>),
    Search(String, usize, Box<Collection>),
    Liked(String, bool),
    Checked(Vec<(String, bool)>),
    Cover(String, String),
    Detail(String, Box<Detail>),
    Error(String),
}

const BAD_REPLY: &str = a_traduire("Format de réponse Spotify inconnu.");
const MAX_RESULTS: usize = 1000;
const SEARCH_LIMIT: usize = 10;
pub(crate) const SEARCH_TTL: u64 = 300;
const CHECK_LIMIT: usize = 40;

impl Job {
    pub(crate) fn search_key(&self) -> Option<String> {
        let (q, kind, offset) = match self {
            Self::Search(q, offset) => (q, 0, *offset),
            Self::Next(q, kind @ 1..=4, offset) => (q, *kind, *offset),
            _ => return None,
        };
        let q = q.trim();
        if q.is_empty() || q.chars().count() > 250 || offset >= MAX_RESULTS {
            return None;
        }
        // Preserve operators, quoted phrases and case-sensitive Spotify IDs.
        let plain = q.chars().all(|c| c.is_alphanumeric() || c == ' ')
            && !q
                .split_whitespace()
                .any(|w| matches!(w, "OR" | "NOT" | "AND"));
        let text = if plain {
            q.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        } else {
            q.to_owned()
        };
        Some(format!("{kind}:{offset}:{text}"))
    }

    pub(crate) fn cached_answer(self, page: Collection) -> Answer {
        match self {
            Self::Search(q, offset) => Answer::Search(q, offset, Box::new(page)),
            Self::Next(q, k, offset) => {
                Answer::Next(q, k, offset, Ok((page.items, page.cursors[k as usize])))
            }
            _ => unreachable!("only search jobs have a search key"),
        }
    }
}

impl Answer {
    pub(crate) fn search_page(&self) -> Option<Collection> {
        match self {
            Self::Search(_, _, page) => Some((**page).clone()),
            Self::Next(_, k @ 1..=4, _, Ok((items, next))) => {
                let mut page = complete(items.clone());
                page.cursors[*k as usize] = *next;
                Some(page)
            }
            _ => None,
        }
    }
}

fn id<'a>(uri: &'a str, prefix: &str) -> Result<&'a str> {
    uri.strip_prefix(prefix)
        .filter(|s| s.len() == 22 && s.bytes().all(|c| c.is_ascii_alphanumeric()))
        .ok_or_else(|| tr("Identifiant Spotify invalide.").into())
}

fn track(uri: &str) -> Result<String> {
    let key = id(uri, "spotify:track:")?;
    Ok(format!("spotify%3Atrack%3A{key}"))
}

fn search_path(query: &str, offset: usize, combined: bool) -> Result<String> {
    typed_path(
        query,
        offset,
        if combined {
            "track,artist,album,playlist"
        } else {
            "track"
        },
    )
}
fn typed_path(query: &str, offset: usize, types: &str) -> Result<String> {
    let query = query.trim();
    if query.is_empty() || query.chars().count() > 250 {
        return Err(tr("La recherche doit contenir entre 1 et 250 caractères.").into());
    }
    if offset >= MAX_RESULTS {
        return Err(tr("Affine ta recherche pour afficher d’autres titres.").into());
    }
    let args = form_urlencoded::Serializer::new(String::new())
        .append_pair("q", query)
        .finish();
    let limit = SEARCH_LIMIT.min(MAX_RESULTS - offset);
    Ok(format!(
        "/v1/search?{args}&type={types}&limit={limit}&offset={offset}"
    ))
}

fn previews(section: &Value, prefix: &str) -> Vec<Item> {
    let mut result = Vec::new();
    for row in section["items"].as_array().into_iter().flatten() {
        let parsed = if prefix == "spotify:playlist:" {
            catalog::parse(row, true)
        } else {
            catalog::entity(row)
        };
        let Some(item) = parsed else { continue };
        if item.uri.starts_with(prefix) && !result.iter().any(|old: &Item| old.uri == item.uri) {
            result.push(item);
        }
    }
    result
}

const TYPES: [&str; 5] = ["", "track", "album", "artist", "playlist"];
fn cursor(page: &Value, offset: usize) -> Option<usize> {
    let raw = page["items"].as_array()?.len();
    let next = page["next"]
        .as_str()
        .and_then(|url| url.split_once('?'))
        .and_then(|(_, args)| form_urlencoded::parse(args.as_bytes()).find(|(k, _)| k == "offset"))
        .and_then(|(_, n)| n.parse::<usize>().ok())
        .filter(|&n| n > offset);
    let pos = next.unwrap_or(offset + raw);
    let total = page["total"].as_u64().map(|n| n as usize);
    (pos > offset
        && pos < MAX_RESULTS
        && (page["next"].is_string() || total.map_or(raw == SEARCH_LIMIT, |n| pos < n)))
    .then_some(pos)
}

fn next_page(
    query: &str,
    k: u8,
    offset: usize,
    mut request: impl FnMut(Method, &str) -> Result<Value>,
) -> Result<(Vec<Item>, Option<usize>)> {
    let kind = *TYPES
        .get(k as usize)
        .filter(|kind| !kind.is_empty())
        .ok_or(tr(BAD_REPLY))?;
    let response = request(Method::Get, &typed_path(query, offset, kind)?)?;
    let section = &response[format!("{kind}s")];
    let rows = section["items"].as_array().ok_or(tr(BAD_REPLY))?;
    let items = if k == 1 {
        rows.iter()
            .filter_map(catalog::entity)
            .filter(|t| t.uri.starts_with("spotify:track:"))
            .collect()
    } else {
        previews(section, &format!("spotify:{kind}:"))
    };
    Ok((items, cursor(section, offset)))
}
fn search_page(mut response: Value, offset: usize) -> Result<Collection> {
    let page = response.get_mut("tracks").ok_or(tr(BAD_REPLY))?;
    // La recherche renvoie directement les titres, sans l'enveloppe des favoris.
    for row in page
        .get_mut("items")
        .and_then(Value::as_array_mut)
        .ok_or(tr(BAD_REPLY))?
    {
        *row = json!({"track":row.take()});
    }
    let mut result = Collection::from_page(page, false)?;
    for (i, key) in ["tracks", "albums", "artists", "playlists"]
        .iter()
        .enumerate()
    {
        result.cursors[i + 1] = cursor(&response[*key], offset);
    }
    result.more = result.cursors[1].is_some();
    result.total = result.total.min(MAX_RESULTS);
    result.artists = previews(&response["artists"], "spotify:artist:");
    result.albums = previews(&response["albums"], "spotify:album:");
    result.playlists = previews(&response["playlists"], "spotify:playlist:");
    Ok(result)
}

fn search(
    query: &str,
    offset: usize,
    mut get: impl FnMut(&str) -> Result<Value>,
) -> Result<Collection> {
    if offset == 0 {
        let combined = search_path(query, offset, true)?;
        match get(&combined).and_then(|v| search_page(v, offset)) {
            Ok(page) => return Ok(page),
            // Seulement si les types combinés ne sont pas pris en charge.
            // Réessayer sur une erreur réseau, de session ou de quota double
            // inutilement le trafic et retarde la recherche suivante.
            Err(error)
                if est(&error, BAD_REPLY)
                    || est_rempli(&error, crate::account::HTTP, &[("code", &400)]) => {}
            Err(error) => return Err(error),
        }
    }
    search_page(get(&search_path(query, offset, false)?)?, offset)
}

fn complete(items: Vec<Item>) -> Collection {
    Collection {
        total: items.len(),
        fetched: items.len(),
        items,
        ..Default::default()
    }
}

fn credits(album: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    for credit in album["copyrights"].as_array().into_iter().flatten() {
        let text = credit["text"].as_str().unwrap_or_default().trim();
        if text.is_empty() {
            continue;
        }
        let line = match credit["type"].as_str() {
            Some("C") if !text.contains('©') && !text.to_lowercase().contains("(c)") => {
                format!("© {text}")
            }
            Some("P") if !text.contains('℗') && !text.to_lowercase().contains("(p)") => {
                format!("℗ {text}")
            }
            _ => text.to_owned(),
        };
        if !lines.contains(&line) {
            lines.push(line);
        }
    }
    // Le label est facultatif sur l'API personnelle et souvent déjà cité.
    if let Some(label) = album["label"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let lower = label.to_lowercase();
        if !lines
            .iter()
            .any(|line| line.to_lowercase().contains(&lower))
        {
            lines.push(format!("Label · {label}"));
        }
    }
    lines
}

fn artist_releases(
    artist: &str,
    exclude: Option<&str>,
    get: &mut impl FnMut(&str) -> Result<Value>,
) -> Result<Vec<Item>> {
    let key = id(artist, "spotify:artist:")?;
    let (groups, pages) = if exclude.is_some() {
        ("album,single", 1)
    } else {
        ("album,single,compilation", 3)
    };
    let base = format!("/v1/artists/{key}/albums?include_groups={groups}&limit=10");
    let mut items = Vec::new();
    let mut offset = 0;
    for _ in 0..pages {
        let path = if offset == 0 {
            base.clone()
        } else {
            format!("{base}&offset={offset}")
        };
        // Une page complémentaire indisponible ne doit pas annuler les
        // précédentes. Ne pas réessayer après une erreur ou une limite API.
        let page = match get(&path) {
            Ok(page) => page,
            Err(_) if offset > 0 => break,
            Err(error) => return Err(error),
        };
        let Some(rows) = page["items"].as_array() else {
            if offset > 0 {
                break;
            }
            return Err(tr(BAD_REPLY).into());
        };
        if rows.is_empty() || page["offset"].as_u64().is_some_and(|v| v != offset as u64) {
            break;
        }
        for item in rows.iter().filter_map(catalog::entity) {
            if item.uri.starts_with("spotify:album:")
                && Some(item.uri.as_str()) != exclude
                && !items.iter().any(|previous: &Item| previous.uri == item.uri)
            {
                items.push(item);
            }
        }
        offset += rows.len();
        if !page["next"].is_string() {
            break;
        }
    }
    Ok(items)
}

fn artist_detail(uri: &str, get: &mut impl FnMut(&str) -> Result<Value>) -> Result<Detail> {
    let key = id(uri, "spotify:artist:")?;
    let path = format!("/v1/artists/{key}");
    let entity = catalog::entity(&get(&path)?)
        .filter(|e| e.uri == uri && !e.name.is_empty())
        .ok_or(tr(BAD_REPLY))?;
    // L'API personnelle ne propose plus le classement top-tracks. Limiter la
    // recherche aux titres créditant vraiment cet artiste, même en duo.
    let query = format!("artist:\"{}\"", entity.name.replace('"', " "));
    let tracks = search_path(&query, 0, false)
        .and_then(|path| get(&path))
        .and_then(|response| {
            let rows = response["tracks"]["items"]
                .as_array()
                .ok_or(tr(BAD_REPLY))?;
            Ok(rows
                .iter()
                .filter(|row| {
                    row["artists"].as_array().is_some_and(|artists| {
                        artists.iter().any(|a| a["uri"] == uri || a["id"] == key)
                    })
                })
                .filter_map(catalog::entity)
                .filter(|item| item.uri.starts_with("spotify:track:"))
                .collect())
        });
    let releases = artist_releases(uri, None, get);
    // Conserver les données disponibles si l'autre section est inaccessible.
    let (items, releases) = match (tracks, releases) {
        (Err(error), Err(_)) => return Err(error),
        (tracks, releases) => (tracks.unwrap_or_default(), releases.unwrap_or_default()),
    };
    Ok(Detail {
        entity,
        tracks: complete(items),
        releases,
        credits: Vec::new(),
    })
}

fn album_detail(uri: &str, get: &mut impl FnMut(&str) -> Result<Value>) -> Result<Detail> {
    let key = id(uri, "spotify:album:")?;
    let path = format!("/v1/albums/{key}");
    let mut album = get(&path)?;
    let entity = catalog::entity(&album)
        .filter(|e| e.uri == uri)
        .ok_or(tr(BAD_REPLY))?;
    let mut items = Vec::new();
    // L'album comprend généralement une première page de titres simplifiés.
    // Les pages suivantes se demandent en avançant sur les entrées brutes.
    let mut page = album["tracks"].take();
    let mut offset = 0usize;
    if page.is_null() {
        page = get(&format!("{path}/tracks?limit=50&offset=0"))?;
    }
    loop {
        let rows = page["items"].as_array().ok_or(tr(BAD_REPLY))?;
        if page["offset"].as_u64().is_some_and(|n| n != offset as u64) {
            return Err(tr(BAD_REPLY).into());
        }
        for mut item in rows
            .iter()
            .filter_map(catalog::entity)
            .filter(|t| t.uri.starts_with("spotify:track:"))
        {
            item.album.clone_from(&entity.name);
            item.album_uri.clone_from(&entity.uri);
            item.cover.clone_from(&entity.cover);
            if item.artist.is_empty() {
                item.artist.clone_from(&entity.artist);
                item.artist_uri.clone_from(&entity.artist_uri);
            }
            items.push(item);
        }
        offset += rows.len();
        let more = page["total"]
            .as_u64()
            .or_else(|| album["total_tracks"].as_u64())
            .map_or_else(|| page["next"].is_string(), |n| n > offset as u64);
        if !more {
            break;
        }
        if rows.is_empty() {
            return Err(tr(BAD_REPLY).into());
        }
        page = get(&format!("{path}/tracks?limit=50&offset={offset}"))?;
    }
    let releases = artist_releases(&entity.artist_uri, Some(uri), get).unwrap_or_default();
    Ok(Detail {
        entity,
        tracks: complete(items),
        releases,
        credits: credits(&album),
    })
}

pub fn run(session: &mut Session, job: Job, current: impl Fn() -> bool) -> Answer {
    run_current(job, current, |method, path| session.api(method, path))
}

fn run_current(
    job: Job,
    current: impl Fn() -> bool,
    mut request: impl FnMut(Method, &str) -> Result<Value>,
) -> Answer {
    let result = execute(job, |method, path| {
        if !current() {
            return Err(String::new());
        }
        request(method, path)
    });
    // Les sections facultatives peuvent ignorer une erreur. Ne jamais mettre
    // en cache un album incomplet après un changement de page.
    if current() {
        result.unwrap_or_else(Answer::Error)
    } else {
        Answer::Error(String::new())
    }
}

fn execute(job: Job, mut request: impl FnMut(Method, &str) -> Result<Value>) -> Result<Answer> {
    match job {
        Job::Detail(uri) => {
            let mut get = |path: &str| request(Method::Get, path);
            let detail = if uri.starts_with("spotify:artist:") {
                artist_detail(&uri, &mut get)?
            } else {
                album_detail(&uri, &mut get)?
            };
            Ok(Answer::Detail(uri, Box::new(detail)))
        }
        Job::Next(query, k, offset) => {
            let result = next_page(&query, k, offset, request);
            Ok(Answer::Next(query, k, offset, result))
        }
        Job::Search(query, offset) => {
            let page = search(&query, offset, |path| request(Method::Get, path))?;
            Ok(Answer::Search(query, offset, Box::new(page)))
        }
        Job::Like(uri, saved) => {
            let path = format!("/v1/me/library?uris={}", track(&uri)?);
            request(if saved { Method::Put } else { Method::Delete }, &path)?;
            Ok(Answer::Liked(uri, saved))
        }
        Job::Check(uris) => {
            let mut states = Vec::with_capacity(uris.len());
            for group in uris.chunks(CHECK_LIMIT) {
                let keys = group
                    .iter()
                    .map(|uri| track(uri))
                    .collect::<Result<Vec<_>>>()?;
                let path = format!("/v1/me/library/contains?uris={}", keys.join(","));
                let response = request(Method::Get, &path)?;
                let flags = response
                    .as_array()
                    .filter(|v| v.len() == group.len())
                    .ok_or(tr(BAD_REPLY))?;
                for (uri, flag) in group.iter().zip(flags) {
                    states.push((uri.clone(), flag.as_bool().ok_or(tr(BAD_REPLY))?));
                }
            }
            Ok(Answer::Checked(states))
        }
        Job::Cover(uri) => {
            let key = id(&uri, "spotify:playlist:")?;
            let path = format!("/v1/playlists/{key}/items?limit=1&offset=0");
            let response = request(Method::Get, &path)?;
            let cover = response["items"]
                .as_array()
                .ok_or(tr(BAD_REPLY))?
                .first()
                .map(|row| {
                    let t = if row["item"].is_object() {
                        &row["item"]
                    } else {
                        &row["track"]
                    };
                    let cover = catalog::image(&t["album"]["images"]);
                    if cover.is_empty() {
                        catalog::image(&t["images"])
                    } else {
                        cover
                    }
                })
                .unwrap_or_default();
            let cover = if cover.is_empty() {
                catalog::image(&request(
                    Method::Get,
                    &format!("/v1/playlists/{key}/images"),
                )?)
            } else {
                cover
            };
            Ok(Answer::Cover(uri, cover))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const URI: &str = "spotify:track:1234567890123456789012";
    const ARTIST: &str = "spotify:artist:1234567890123456789012";
    const ALBUM: &str = "spotify:album:1234567890123456789012";

    #[test]
    fn artist_credits_filter_namesakes_and_include_duets() {
        let response=execute(Job::Detail(ARTIST.into()),|method,path|{
            assert_eq!(method,Method::Get);
            match path{
                "/v1/artists/1234567890123456789012"=>Ok(json!({
                    "uri":ARTIST,"name":"Été","images":[{"url":"portrait"}]
                })),
                "/v1/search?q=artist%3A%22%C3%89t%C3%A9%22&type=track&limit=10&offset=0"=>Ok(json!({
                    "tracks":{"items":[
                        {"uri":URI,"name":"Autre","artists":[{"name":"Été","uri":"spotify:artist:2234567890123456789012"}]},
                        {"uri":URI,"name":"Duo","artists":[{"name":"Ana","uri":"spotify:artist:2234567890123456789012"},{"name":"Été","uri":ARTIST}],"album":{"name":"Lumière","uri":ALBUM}}
                    ]}
                })),
                "/v1/artists/1234567890123456789012/albums?include_groups=album,single,compilation&limit=10"=>Ok(json!({"items":[
                    {"uri":ALBUM,"name":"Lumière","release_date":"2025-03","album_type":"single","artists":[{"name":"Été","uri":ARTIST}]}
                ]})),
                _=>panic!("Unexpected path {path}"),
            }
        }).unwrap();
        let Answer::Detail(uri, detail) = response else {
            panic!()
        };
        assert_eq!(uri, ARTIST);
        assert_eq!(detail.entity.artist, "Été");
        assert_eq!(detail.entity.cover, "portrait");
        assert_eq!(detail.tracks.total, 1);
        assert_eq!(detail.tracks.items[0].name, "Duo");
        assert_eq!(detail.tracks.items[0].album_uri, ALBUM);
        assert_eq!(detail.releases[0].artist_uri, ARTIST);
        assert_eq!(detail.releases[0].album, "Single");
        assert_eq!(detail.releases[0].added, "2025-03");
    }

    #[test]
    fn artist_view_keeps_either_section_without_retry() {
        for fail_search in [true, false] {
            let mut visits = Vec::new();
            let response=execute(Job::Detail(ARTIST.into()),|_,path|{
                visits.push(path.to_owned());
                if path.ends_with("1234567890123456789012"){
                    return Ok(json!({"uri":ARTIST,"name":"Été"}))
                }
                if path.starts_with("/v1/search")==fail_search{
                    return Err("Limite Spotify atteinte. Réessaie plus tard.".into())
                }
                Ok(json!({"items":[{"uri":ALBUM}],"tracks":{"items":[{"uri":URI,"artists":[{"uri":ARTIST}]}]}}))
            }).unwrap();
            assert_eq!(visits.len(), 3);
            let Answer::Detail(_, detail) = response else {
                panic!()
            };
            assert_eq!(detail.tracks.items.is_empty(), fail_search);
            assert_eq!(detail.releases.is_empty(), !fail_search);
        }
    }

    #[test]
    fn credits_preserve_existing_symbols_and_skip_repeated_labels() {
        assert_eq!(
            credits(&json!({"copyrights":[
            {"type":"C","text":"© 2025 Lune"},
            {"type":"C","text":"2025 Lune"},
            {"type":"P","text":"2025 Soleil"},
            {"type":"P","text":"(P) 2023 Étoile"},
            {"type":"P","text":"  "}
        ],"label":"SOLEIL"})),
            ["© 2025 Lune", "℗ 2025 Soleil", "(P) 2023 Étoile"]
        );
        assert_eq!(credits(&json!({"label":"  Indigo  "})), ["Label · Indigo"]);
        assert!(credits(&Value::Null).is_empty());
    }

    #[test]
    fn cancelled_reads_stop_before_the_next_request_and_do_not_cache_partial_details() {
        let current = std::cell::Cell::new(true);
        let mut calls = 0;
        let result = run_current(
            Job::Detail(ALBUM.into()),
            || current.get(),
            |_, _| {
                calls += 1;
                current.set(false);
                Ok(json!({
                    "uri":ALBUM,"name":"Hiver","artists":[{"name":"Lea","uri":ARTIST}],
                    "tracks":{"items":[]}
                }))
            },
        );
        assert_eq!(calls, 1);
        assert!(matches!(result, Answer::Error(_)));
        let result = run_current(Job::Search("a".into(), 0), || false, |_, _| panic!());
        assert!(matches!(result, Answer::Error(_)));
    }

    #[test]
    fn related_releases_exclude_the_current_album_and_duplicates() {
        let next = "spotify:album:2234567890123456789012";
        let detail = album_detail(ALBUM, &mut |path| {
            if path.starts_with("/v1/albums/") {
                return Ok(json!({
                    "uri":ALBUM,"name":"Hiver","artists":[{"name":"Léa","uri":ARTIST}],
                    "copyrights":[{"type":"P","text":"2025 Léa"}],
                    "tracks":{"items":[]}
                }));
            }
            assert_eq!(
                path,
                "/v1/artists/1234567890123456789012/albums?include_groups=album,single&limit=10"
            );
            Ok(json!({"items":[{"uri":ALBUM},{"uri":next},{"uri":next}],"next":"other"}))
        })
        .unwrap();
        assert_eq!(detail.credits, ["℗ 2025 Léa"]);
        assert_eq!(detail.releases.len(), 1);
        assert_eq!(detail.releases[0].uri, next);
    }

    #[test]
    fn discography_is_bounded_and_keeps_successful_pages() {
        for fail in [true, false] {
            let mut calls = 0usize;
            let releases = artist_releases(ARTIST, None, &mut |path| {
                let offset = calls * 10;
                calls += 1;
                if offset > 0 {
                    assert!(path.ends_with(&format!("&offset={offset}")));
                }
                if fail && calls == 2 {
                    return Err("429".into());
                }
                assert!(calls <= 3);
                let items = (offset..offset + 10)
                    .map(|i| json!({"uri":format!("spotify:album:{i:022}")}))
                    .collect::<Vec<_>>();
                Ok(json!({"items":items,"next":"next","offset":offset}))
            })
            .unwrap();
            assert_eq!(calls, if fail { 2 } else { 3 });
            assert_eq!(releases.len(), if fail { 10 } else { 30 });
        }
    }

    #[test]
    fn entire_album_in_disc_order_and_embedded_page_reused() {
        let titles = |start: usize, n: usize| {
            (start..start+n).map(|i|json!({
            "uri":format!("spotify:track:{i:022}"),"name":format!("Titre {i}"),"duration_ms":90000
        })).collect::<Vec<_>>()
        };
        let mut calls = 0;
        let response = execute(Job::Detail(ALBUM.into()), |method, path| {
            assert_eq!(method, Method::Get);
            calls += 1;
            match path {
                "/v1/albums/1234567890123456789012" => Ok(json!({
                    "uri":ALBUM,"name":"Hiver","artists":[{"name":"Léa","uri":ARTIST}],
                    "images":[{"url":"cover"}],"total_tracks":72,
                    "tracks":{"items":titles(0,20),"offset":0,"total":72,"next":"next"}
                })),
                "/v1/albums/1234567890123456789012/tracks?limit=50&offset=20" => {
                    Ok(json!({"items":titles(20,50),"offset":20,"total":72}))
                }
                "/v1/albums/1234567890123456789012/tracks?limit=50&offset=70" => {
                    Ok(json!({"items":titles(70,2),"offset":70,"total":72}))
                }
                "/v1/artists/1234567890123456789012/albums?include_groups=album,single&limit=10"=>Err("429".into()),
                _ => panic!("Unexpected path {path}"),
            }
        })
        .unwrap();
        let Answer::Detail(uri, detail) = response else {
            panic!()
        };
        assert_eq!(uri, ALBUM);
        assert_eq!(calls, 4);
        assert!(detail.releases.is_empty());
        assert_eq!(detail.tracks.fetched, 72);
        assert!(!detail.tracks.more);
        for (i, t) in detail.tracks.items.iter().enumerate() {
            assert_eq!(t.name, format!("Titre {i}"));
            assert_eq!(t.album, "Hiver");
            assert_eq!(t.album_uri, ALBUM);
            assert_eq!(t.artist_uri, ARTIST);
            assert_eq!(t.cover, "cover");
        }
    }

    #[test]
    fn detail_rejects_malformed_and_non_album_or_artist_uris() {
        for uri in [
            URI,
            "spotify:artist:../invalid",
            "spotify:album:1234567890123456789012?extra",
        ] {
            assert!(execute(Job::Detail(uri.into()), |_, _| panic!()).is_err());
        }
    }

    #[test]
    fn add_and_remove_only_the_requested_track() {
        for (saved, verb) in [(true, Method::Put), (false, Method::Delete)] {
            let answer = execute(Job::Like(URI.into(), saved), |method, path| {
                assert_eq!(method, verb);
                assert_eq!(
                    path,
                    "/v1/me/library?uris=spotify%3Atrack%3A1234567890123456789012"
                );
                Ok(Value::Null)
            })
            .unwrap();
            assert!(matches!(answer,Answer::Liked(u,b) if u==URI&&b==saved));
        }
        assert!(execute(Job::Like(format!("{URI}&extra"), true), |_, _| panic!()).is_err());
        assert!(execute(Job::Like(URI.into(), false), |_, _| Err("403".into())).is_err());
    }

    #[test]
    fn check_batches_and_validate_response_length() {
        let uris: Vec<_> = (0..41).map(|i| format!("spotify:track:{i:022}")).collect();
        let mut batches = Vec::new();
        let answer = execute(Job::Check(uris.clone()), |method, path| {
            assert_eq!(method, Method::Get);
            let n = path
                .strip_prefix("/v1/me/library/contains?uris=")
                .unwrap()
                .split(',')
                .count();
            batches.push(n);
            Ok(json!(vec![n == 1; n]))
        })
        .unwrap();
        assert_eq!(batches, [40, 1]);
        let Answer::Checked(pairs) = answer else {
            panic!()
        };
        assert_eq!(pairs[0], (uris[0].clone(), false));
        assert_eq!(pairs[40], (uris[40].clone(), true));
        assert!(execute(Job::Check(vec![URI.into()]), |_, _| Ok(json!([]))).is_err());
    }

    #[test]
    fn combined_search_keeps_optional_sections_while_paging_tracks() {
        let playlist = "spotify:playlist:1234567890123456789012";
        let mut page=search("Été & +",0,|path|{
            assert_eq!(path,"/v1/search?q=%C3%89t%C3%A9+%26+%2B&type=track,artist,album,playlist&limit=10&offset=0");
            Ok(json!({
                "tracks":{"items":[{"name":"Vent","uri":URI},null],"total":3,"next":"next"},
                "artists":{"items":[null,{"uri":ARTIST,"name":"Été","images":[{"url":"portrait"}]},{"uri":ARTIST,"name":"Été"}]},
                "albums":{"items":[{"uri":ALBUM,"name":"Lune","artists":[{"name":"Été","uri":ARTIST}],"release_date":"2025","album_type":"single"}]},
                "playlists":{"items":[null,{"uri":playlist,"name":"Plage","owner":{"display_name":"Léa"},"items":{"total":1}},{"uri":ARTIST}]}
            }))
        }).unwrap();
        assert_eq!(page.total, 3);
        assert_eq!(page.fetched, 2);
        assert!(page.more);
        let next = search("Été & +", page.fetched, |path| {
            assert!(path.ends_with("&type=track&limit=10&offset=2"));
            Ok(json!({"tracks":{"items":[{"name":"Pluie","uri":URI}],"total":3,"next":null}}))
        })
        .unwrap();
        page.append(next);
        assert_eq!(page.fetched, 3);
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.positions, [0, catalog::UNAVAILABLE, 1]);
        assert!(!page.more);
        assert_eq!(page.artists.len(), 1);
        assert_eq!(page.artists[0].artist_uri, ARTIST);
        assert_eq!(page.artists[0].cover, "portrait");
        assert_eq!(page.albums[0].album_uri, ALBUM);
        assert_eq!(page.albums[0].artist_uri, ARTIST);
        assert_eq!(page.albums[0].artist, "Été");
        assert_eq!(page.albums[0].album, "Single");
        assert_eq!(page.albums[0].added, "2025");
        assert_eq!(page.playlists.len(), 1);
        assert_eq!(page.playlists[0].artist, "Léa");
        assert_eq!(page.playlists[0].uri, playlist);
        assert_eq!(page.playlists[0].album, "1 titre");
    }

    #[test]
    fn combined_search_has_one_fallback_and_obeys_rate_limit() {
        let mut calls = 0;
        let page = search("Lune", 0, |path| {
            calls += 1;
            if calls == 1 {
                assert!(path.contains("type=track,artist,album,playlist"));
                return Err("Spotify a répondu avec une erreur 400.".into());
            }
            assert!(path.contains("type=track&"));
            Ok(json!({"tracks":{"items":[{"uri":URI}],"total":1}}))
        })
        .unwrap();
        assert_eq!(calls, 2);
        assert_eq!(page.fetched, 1);
        assert!(page.artists.is_empty() && page.albums.is_empty() && page.playlists.is_empty());
        for (offset, error) in [
            (0, "Limite Spotify atteinte. Réessaie plus tard."),
            (0, "Spotify ne répond pas. Vérifie ta connexion."),
            (0, "Reconnecte ta bibliothèque Spotify."),
            (0, "Spotify a répondu avec une erreur 503."),
            (10, "Erreur"),
        ] {
            let mut attempts = 0;
            assert!(search("Lune", offset, |_| {
                attempts += 1;
                Err(error.into())
            })
            .is_err());
            assert_eq!(attempts, 1);
        }
    }

    #[test]
    fn search_encodes_the_query_and_uses_raw_page_length() {
        let answer=execute(Job::Search("Été & +".into(),10),|method,path|{
            assert_eq!(method,Method::Get);
            assert_eq!(path,"/v1/search?q=%C3%89t%C3%A9+%26+%2B&type=track&limit=10&offset=10");
            Ok(json!({"tracks":{"total":23,"next":"next","items":[{"name":"Été","uri":URI,"artists":[{"name":"Léa"}]},null]}}))
        }).unwrap();
        let Answer::Search(_, 10, page) = answer else {
            panic!()
        };
        assert_eq!(page.items[0].artist, "Léa");
        assert_eq!(page.fetched, 2);
        assert!(page.more);
        assert!(search_path("x", 1000, false).is_err());
        assert!(search_path(&"x".repeat(251), 0, true).is_err());
        assert!(search_path("x", 998, false)
            .unwrap()
            .ends_with("limit=2&offset=998"));
    }

    #[test]
    fn search_keeps_raw_offsets_across_categories() {
        let rows =
            |kind: &str, start: usize| {
                (start..start+10).map(|i|{
            if kind=="playlist" && i<3 {Value::Null}
            else{json!({"name":format!("Test {i}"),"uri":format!("spotify:{kind}:{i:022}")})}
        }).collect::<Vec<_>>()
            };
        let mut c=search_page(json!({
            "tracks":{"items":rows("track",0),"total":230,"next":null},
            "playlists":{"items":rows("playlist",0),"next":"https://api.spotify.com/v1/search?offset=10&limit=10"}
        }),0).unwrap();
        assert_eq!(c.playlists.len(), 7);
        for offset in (10..230).step_by(10) {
            for k in [4u8, 1] {
                assert_eq!(c.cursors[k as usize], Some(offset));
                let kind = TYPES[k as usize];
                let (items, next) = next_page("test", k, offset, |_, path| {
                    assert!(path.ends_with(&format!("type={kind}&limit=10&offset={offset}")));
                    Ok(json!({format!("{kind}s"):{"items":rows(kind,offset),"total":230}}))
                })
                .unwrap();
                c.extend_search(k, items, next);
            }
        }
        assert_eq!(c.items.len(), 230);
        assert_eq!(c.playlists.len(), 227);
        assert_eq!(c.cursors, [None; 5]);
        assert_eq!(
            cursor(&json!({"items":[null],"next":"?offset=30"}), 20),
            Some(30)
        );
    }

    #[test]
    fn malformed_or_empty_search_responses() {
        assert!(search_page(json!([]), 0).is_err());
        assert!(search_page(json!({"tracks":null}), 0).is_err());
        let page = search_page(json!({"tracks":{"items":[],"total":0,"next":null}}), 0).unwrap();
        assert!(!page.more);
        assert_eq!(page.fetched, 0);
    }

    #[test]
    fn playlist_cover_uses_first_track() {
        let playlist = "spotify:playlist:1234567890123456789012";
        let answer=execute(Job::Cover(playlist.into()),|method,path|{
            assert_eq!(method,Method::Get);
            assert_eq!(path,"/v1/playlists/1234567890123456789012/items?limit=1&offset=0");
            Ok(json!({"items":[{"item":{"uri":URI,"album":{"images":[{"width":300,"url":"cover"}]}}}]}))
        }).unwrap();
        assert!(matches!(answer,Answer::Cover(u,c) if u==playlist&&c=="cover"));
    }
}
