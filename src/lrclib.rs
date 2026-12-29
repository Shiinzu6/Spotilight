//! Text-only LRCLIB lookup for the current song, on the lyrics worker.
use super::{local, lrc, read, track_id, Item, Line, Sheet, Value, MAX};
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Failure {
    Missing,
    Busy,
    Offline,
}
pub(super) type Reply = Result<Sheet, Failure>;

fn clean(name: &str) -> &str {
    let lower = name.to_ascii_lowercase();
    let end = [
        " feat. ",
        " ft. ",
        " (feat",
        " [feat",
        " (ft.",
        " (with ",
        " - remaster",
        " (remaster",
    ]
    .iter()
    .filter_map(|s| lower.find(s))
    .min()
    .unwrap_or(name.len());
    name[..end].trim()
}
fn normalized(s: &str) -> String {
    clean(s)
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .map(|c| match c {
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'â' | 'à' | 'á' | 'ä' | 'ã' => 'a',
            'ó' | 'ô' | 'ò' | 'ö' | 'õ' => 'o',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            _ => c,
        })
        .collect()
}
fn record(data: &Value) -> Option<Sheet> {
    if let Some(mut sheet) = data["syncedLyrics"].as_str().and_then(lrc) {
        sheet.source = "LRCLIB";
        return Some(sheet);
    }
    let mut sheet = Sheet {
        source: "LRCLIB",
        instrumental: data["instrumental"] == true,
        ..Default::default()
    };
    if let Some(plain) = data["plainLyrics"]
        .as_str()
        .filter(|s| s.len() <= MAX as usize)
    {
        sheet.lines = plain
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .take(4000)
            .map(|s| Line {
                text: s.chars().take(1024).collect(),
                ..Default::default()
            })
            .collect();
    }
    (sheet.instrumental || !sheet.lines.is_empty()).then_some(sheet)
}

fn find(item: &Item, mut get: impl FnMut(&str) -> Result<(u32, Value), Failure>) -> Reply {
    use Failure::*;
    let artist = clean(item.artist.split([',', ';']).next().unwrap_or_default());
    let title = clean(&item.name);
    if title.starts_with("spotify:") || title.is_empty() || artist.is_empty() {
        return Err(Missing);
    }
    let mut query = form_urlencoded::Serializer::new(String::new());
    query
        .append_pair("artist_name", artist)
        .append_pair("track_name", title);
    let base = query.finish();
    let mut details = form_urlencoded::Serializer::new(String::new());
    if !item.album.trim().is_empty() {
        details.append_pair("album_name", item.album.trim());
    }
    if item.duration > 0 {
        details.append_pair("duration", &(item.duration / 1000).to_string());
    }
    let exact = get(&format!("/api/get?{base}&{}", details.finish()));
    let mut miss = Missing;
    match exact {
        Ok((200, data)) => {
            if let Some(sheet) = record(&data) {
                return Ok(sheet);
            }
            if !data.is_object() {
                miss = Offline;
            }
        }
        Ok((429, _)) | Err(Busy) => return Err(Busy),
        Ok((404, _)) => {}
        _ => miss = Offline,
    }
    let records = match get(&format!("/api/search?{base}"))? {
        (200, v) => v,
        (429, _) => return Err(Busy),
        (404, _) => return Err(miss),
        _ => return Err(Offline),
    };
    let title = normalized(title);
    let artist = normalized(artist);
    let mut candidates = Vec::new();
    for r in records.as_array().ok_or(Offline)?.iter().take(100) {
        let t = normalized(r["trackName"].as_str().unwrap_or_default());
        let a = normalized(r["artistName"].as_str().unwrap_or_default());
        if title.starts_with("spotify:")
            || title.is_empty()
            || artist.is_empty()
            || t != title
            || !a.contains(&artist)
        {
            continue;
        }
        let drift = match r["duration"].as_f64() {
            Some(s) if item.duration > 0 && s > 0. => (s - item.duration as f64 / 1000.).abs(),
            _ => 15.,
        };
        if drift > 30. {
            continue;
        }
        let timed = r["syncedLyrics"]
            .as_str()
            .is_some_and(|s| !s.trim().is_empty());
        let score =
            (drift * 10.) as i32 + if timed { 0 } else { 150 } + if a == artist { 0 } else { 10 };
        candidates.push((score, r));
    }
    candidates.sort_by_key(|(score, _)| *score);
    candidates
        .into_iter()
        .find_map(|(_, r)| record(r))
        .ok_or(miss)
}

pub(super) fn lookup(item: &Item) -> Reply {
    let id = track_id(&item.uri).ok_or(Failure::Missing)?;
    if let Some(sheet) = read(&local(id)).and_then(|s| lrc(&s)) {
        return Ok(sheet);
    }
    // Limit requests left running when skipping many songs in quick succession.
    static ACTIVE: AtomicUsize = AtomicUsize::new(0);
    if ACTIVE
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
            (n < 3).then_some(n + 1)
        })
        .is_err()
    {
        return Err(Failure::Offline);
    }
    let result = find(item, |path| {
        crate::account::lrclib_get(path).map_err(|_| Failure::Offline)
    });
    ACTIVE.fetch_sub(1, Ordering::Relaxed);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn example() -> Item {
        Item {
            name: "Test & A (feat. B)".into(),
            artist: "Équipe, B".into(),
            album: "A/B".into(),
            duration: 178000,
            ..Default::default()
        }
    }
    #[test]
    #[ignore = "HTTPS avec un identifiant synthétique sans correspondance"]
    fn lrclib_empty_probe() {
        let (status, json) = crate::account::lrclib_get(
            "/api/search?artist_name=sillage_test_42a65efb0&track_name=sillage_test_62acc0fc00",
        )
        .unwrap();
        assert_eq!(status, 200);
        assert!(json.as_array().is_some_and(|v| v.is_empty()));
    }
    #[test]
    fn exact_match_uses_metadata_only() {
        let sheet=find(&example(),|path|{
            assert_eq!(path,"/api/get?artist_name=%C3%89quipe&track_name=Test+%26+A&album_name=A%2FB&duration=178");
            Ok((200,json!({"syncedLyrics":"[00:02.30]Exemple"})))
        }).unwrap();
        assert_eq!(sheet.current(2300), Some(0));
    }
    #[test]
    fn search_recovers_and_selects_timed_version() {
        let sheet=find(&example(),|path|{
            if path.starts_with("/api/get"){return Ok((503,Value::Null));}
            assert!(!path.contains("album_name"));
            Ok((200,json!([
                {"trackName":"Test A","artistName":"Equipe","duration":178,"plainLyrics":"Texte"},
                {"trackName":"Test A","artistName":"Equipe","duration":280,"syncedLyrics":"[00:09]Erreur"},
                {"trackName":"Test A","artistName":"Equipe","duration":179,"syncedLyrics":"[00:03]Exemple"}
            ])))
        }).unwrap();
        assert_eq!(sheet.current(3000), Some(0));
    }
    #[test]
    fn distinguish_failures() {
        for (code, error) in [
            (429, Failure::Busy),
            (503, Failure::Offline),
            (404, Failure::Missing),
        ] {
            assert_eq!(
                find(&example(), |_| Ok((code, Value::Null))).err(),
                Some(error)
            );
        }
    }
}
