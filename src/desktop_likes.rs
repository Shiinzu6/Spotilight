//! Spotify Desktop's saved tracks. Only !col#col# membership decides a like.
//! !col#col.trk# and !xmeta#cache# are independent metadata sources.
use super::{field, fields, scan, text, track, var, Item, SONG};
use crate::account::Result;
use crate::langue::{a_traduire, tr};
use std::{
    collections::{BTreeSet, HashMap},
    fs,
    path::{Path, PathBuf},
};

const SAVED: &[u8] = b"!col#col#$";
const DETAILS: &[u8] = b"!col#col.trk#$";
const RETRY: &str =
    a_traduire("Cache Spotify incomplet ou en cours de modification. Réessaie dans un instant.");
const MISSING: &str = crate::os!(
    a_traduire("Ouvre les Titres likés dans Spotify sur ce PC puis actualise Spotilight."),
    a_traduire("Ouvre les Titres likés dans Spotify sur ce Mac puis actualise Spotilight.")
);

pub(crate) fn profile(owner: &str) -> Result<(String, PathBuf)> {
    let users = crate::platform::process::spotify_users().ok_or(tr(MISSING))?;
    let owner = owner.trim_start_matches("spotify:user:");
    let mut found = None;
    for entry in fs::read_dir(users).map_err(|_| tr(MISSING))?.flatten() {
        if !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let filename = entry.file_name();
        let Some(id) = filename
            .to_str()
            .and_then(|s| s.strip_suffix("-user"))
            .filter(|id| !id.is_empty() && (owner.is_empty() || owner == *id))
        else {
            continue;
        };
        let path = entry.path().join("primary.ldb");
        if !path.is_dir() {
            continue;
        }
        if found.is_some() {
            return Err(tr(
                "Plusieurs profils Spotify détectés. Connecte ton compte pour choisir le bon.",
            )
            .into());
        }
        found = Some((id.to_owned(), path));
    }
    found.ok_or_else(|| tr(MISSING).into())
}

// UTC like the Web API, for the existing date formatter and sorting.
pub(crate) fn iso(t: u64) -> String {
    let z = t / 86400 + 719468;
    let era = z / 146097;
    let day = z % 146097;
    let year = (day - day / 1460 + day / 36524 - day / 146096) / 365;
    let doy = day - (365 * year + year / 4 - year / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = (mp + 2) % 12 + 1;
    let y = year + era * 400 + u64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        t / 3600 % 24,
        t / 60 % 60,
        t % 60
    )
}

#[derive(Default)]
struct Record {
    saved: usize,
    timestamp: Option<u64>,
    details: usize,
    info: Vec<u8>,
}
#[derive(Default)]
struct Snapshot {
    entries: HashMap<String, Record>,
    invalid: bool,
}
impl Snapshot {
    fn visit(&mut self, key: &[u8], seq: usize, data: &[u8]) {
        let saved = key.starts_with(SAVED);
        let prefix = if saved { SAVED } else { DETAILS };
        let Some(bytes) = key.strip_prefix(prefix).and_then(|b| b.strip_suffix(b"#")) else {
            return;
        };
        if !bytes.starts_with(b"spotify:track:") {
            return;
        }
        let uri = text(bytes);
        if bytes.len() != 36
            || !bytes[14..].iter().all(u8::is_ascii_alphanumeric)
            || data.len() > 65536
            || self.entries.len() > 1_000_000
        {
            self.invalid = true;
            return;
        }
        let row = self.entries.entry(uri.to_owned()).or_default();
        if saved && seq > row.saved {
            row.saved = seq;
            row.timestamp = if seq & 255 == 0 {
                None
            } else {
                let mut rest = data;
                let stamp = (|| {
                    if var(&mut rest)? != 10
                        || var(&mut rest)? != 36
                        || super::take(&mut rest, 36)? != bytes
                        || var(&mut rest)? != 16
                    {
                        return None;
                    }
                    Some(var(&mut rest)? as u64)
                })();
                if stamp.is_none() {
                    self.invalid = true
                }
                stamp
            };
        } else if !saved && seq > row.details {
            row.details = seq;
            row.info = if seq & 255 == 1 && field(data, 1) == bytes {
                data.to_vec()
            } else {
                vec![]
            };
        }
    }
}

#[derive(Default)]
pub(crate) struct Desktop {
    previous: Vec<(String, u64, usize)>,
}
impl Desktop {
    pub(crate) fn read(&mut self, dir: &Path, force: bool) -> Result<Option<Vec<Item>>> {
        let mut files = vec![];
        for e in fs::read_dir(dir).map_err(|_| tr(MISSING))? {
            let e = e.map_err(|_| tr(RETRY))?;
            if e.file_type().is_ok_and(|t| t.is_file())
                && e.path().extension().is_some_and(|s| s == "ldb")
            {
                files.push(e.path())
            }
        }
        if files.is_empty() {
            return Err(tr(MISSING).into());
        }
        let mut snapshot = Snapshot::default();
        if !scan(&files, &BTreeSet::new(), b"!col#col", |k, n, v| {
            snapshot.visit(k, n, v)
        }) || !super::journal::scan_logs(dir, |k, n, v| snapshot.visit(k, n, v))
            || snapshot.invalid
        {
            return Err(tr(RETRY).into());
        }
        let mut saved: Vec<_> = snapshot
            .entries
            .iter()
            .filter_map(|(id, r)| Some((id.clone(), r.timestamp?, r.details)))
            .collect();
        if saved.is_empty() {
            return Err(tr(MISSING).into());
        }
        saved.sort_unstable_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        if !force && saved == self.previous {
            return Ok(None);
        }
        let targets: BTreeSet<_> = saved
            .iter()
            .map(|(id, _, _)| [SONG, id.as_bytes()].concat())
            .collect();
        let mut metadata = HashMap::new();
        // Missing enrichment is OK: the collection stores its own names.
        scan(&files, &targets, SONG, |k, n, v| {
            let Some(key) = k.get(..SONG.len() + 36).filter(|k| targets.contains(*k)) else {
                return;
            };
            let id = text(&key[SONG.len()..]);
            let current = metadata.entry(id.to_owned()).or_insert((0, None));
            if n > current.0 {
                *current = (n, track(v).filter(|t| t.uri == id));
            }
        });
        let mut items = Vec::with_capacity(saved.len());
        let mut complete = true;
        for (uri, time, _) in &saved {
            let info = &snapshot.entries[uri].info;
            let mut item = metadata.remove(uri).and_then(|m| m.1).unwrap_or_default();
            item.uri = uri.clone();
            item.added = iso(*time);
            if item.name.is_empty() {
                item.name = text(field(info, 2)).into();
                item.artist = fields(info, 8).map(text).collect::<Vec<_>>().join(", ");
                item.artist_uri = text(field(info, 10)).into();
                item.album_uri = text(field(info, 3)).into();
                item.album = text(field(info, 4)).into();
            }
            if item.name.is_empty() {
                return Err(tr(RETRY).into());
            }
            complete &= item.duration > 0 && !item.cover.is_empty();
            items.push(item);
        }
        self.previous = if complete { saved } else { vec![] };
        Ok(Some(items))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn membership_beats_stale_metadata_and_reordered_tables() {
        let id = "spotify:track:003vvx7Niy0yvhvHt4a68B";
        let key = format!("!col#col#${id}#");
        let value = [b"\x0a\x24".as_slice(), id.as_bytes(), b"\x10\x02"].concat();
        let mut s = Snapshot::default();
        s.visit(key.as_bytes(), 1024, &[]);
        s.visit(key.as_bytes(), 513, &value);
        assert!(s.entries[id].timestamp.is_none());
        s.visit(key.as_bytes(), 1281, &value);
        assert_eq!(s.entries[id].timestamp, Some(2));
        s.visit(
            b"!col#ban#$spotify:track:003vvx7Niy0yvhvHt4a68B#",
            2048,
            &[],
        );
        assert_eq!(s.entries[id].timestamp, Some(2));
        assert_eq!(iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso(951782400), "2000-02-29T00:00:00Z");
    }
}
