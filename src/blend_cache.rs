//! Read-only, best-effort import of Spotify Desktop's cached Blend snapshots.
//! Only immutable SSTables, never open the live database or read audio files.
use super::{is, now, Blend, Credits, Member};
use crate::player::Item;
use std::{
    collections::{BTreeSet, HashMap},
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::PathBuf,
};

fn take<'a>(s: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (a, b) = s.split_at_checked(n)?;
    *s = b;
    Some(a)
}
fn le(b: &[u8]) -> usize {
    b.iter().rev().fold(0, |n, &x| (n << 8) | x as usize)
}
fn var(s: &mut &[u8]) -> Option<usize> {
    let mut n = 0;
    for i in 0..10 {
        let x = take(s, 1)?[0];
        n |= ((x & 127) as usize).checked_shl(i * 7)?;
        if x < 128 {
            return Some(n);
        }
    }
    None
}
fn unpack(mut s: &[u8]) -> Option<Vec<u8>> {
    let size = var(&mut s)?;
    if size > 4_194_304 {
        return None;
    }
    let mut out = Vec::with_capacity(size);
    while !s.is_empty() {
        let t = take(&mut s, 1)?[0] as usize;
        let n = t >> 2;
        if t & 3 == 0 {
            let len = if n < 60 { n } else { le(take(&mut s, n - 59)?) }.checked_add(1)?;
            if len > size - out.len() {
                return None;
            }
            out.extend_from_slice(take(&mut s, len)?);
        } else {
            let (len, d) = match t & 3 {
                1 => (4 + (n & 7), ((n & 56) << 5) + le(take(&mut s, 1)?)),
                2 => (n + 1, le(take(&mut s, 2)?)),
                _ => (n + 1, le(take(&mut s, 4)?)),
            };
            if d == 0 || d > out.len() || len > size - out.len() {
                return None;
            }
            for _ in 0..len {
                out.push(out[out.len() - d])
            }
        }
    }
    (out.len() == size).then_some(out)
}
fn block(f: &mut File, mut h: &[u8]) -> Option<Vec<u8>> {
    let off = var(&mut h)?;
    let len = var(&mut h)?;
    if len > 4_194_304 {
        return None;
    }
    f.seek(SeekFrom::Start(off as u64)).ok()?;
    let mut buf = vec![0; len + 1];
    f.read_exact(&mut buf).ok()?;
    match buf.pop()? {
        0 => Some(buf),
        1 => unpack(&buf),
        _ => None,
    }
}
fn rows(b: &[u8], mut visit: impl FnMut(&[u8], &[u8])) -> Option<()> {
    let restarts = le(b.get(b.len().checked_sub(4)?..)?);
    let mut s = &b[..b.len().checked_sub((restarts + 1) * 4)?];
    let mut key = Vec::new();
    while !s.is_empty() {
        let shared = var(&mut s)?;
        let tail = var(&mut s)?;
        let len = var(&mut s)?;
        if shared > key.len() || tail > 8192 || shared + tail > 8192 {
            return None;
        }
        key.truncate(shared);
        key.extend_from_slice(take(&mut s, tail)?);
        visit(&key, take(&mut s, len)?);
    }
    Some(())
}
fn scan(
    files: &[PathBuf],
    targets: &BTreeSet<Vec<u8>>,
    prefix: &[u8],
    mut visit: impl FnMut(&[u8], usize, &[u8]),
) -> bool {
    let mut valid = true;
    for path in files {
        let Ok(mut f) = File::open(path) else {
            valid = false;
            continue;
        };
        let mut footer = [0; 48];
        if f.seek(SeekFrom::End(-48))
            .and_then(|_| f.read_exact(&mut footer))
            .is_err()
            || footer[40..] != 0xdb4775248b80fb57u64.to_le_bytes()
        {
            valid = false;
            continue;
        }
        let mut h = &footer[..40];
        if var(&mut h).is_none() || var(&mut h).is_none() {
            valid = false;
            continue;
        }
        let Some(idx) = block(&mut f, h) else {
            valid = false;
            continue;
        };
        let mut lower = Vec::new();
        if rows(&idx, |key, handle| {
            let Some(upper) = key.get(..key.len().saturating_sub(8)) else {
                return;
            };
            let hit = if targets.is_empty() {
                upper >= prefix && (lower.as_slice() <= prefix || lower.starts_with(prefix))
            } else {
                targets
                    .range::<[u8], _>((
                        std::ops::Bound::Included(lower.as_slice()),
                        std::ops::Bound::Unbounded,
                    ))
                    .next()
                    .is_some_and(|x| x.as_slice() <= upper || upper.starts_with(x))
            };
            lower.clear();
            lower.extend_from_slice(upper);
            if !hit {
                return;
            }
            if let Some(data) = block(&mut f, handle) {
                if rows(&data, |k, v| {
                    if k.starts_with(prefix) && k.len() >= 8 {
                        let (k, seq) = k.split_at(k.len() - 8);
                        visit(k, le(seq), v)
                    }
                })
                .is_none()
                {
                    valid = false;
                }
            } else {
                valid = false;
            }
        })
        .is_none()
        {
            valid = false;
        }
    }
    valid
}
fn fields(mut s: &[u8], tag: usize) -> impl Iterator<Item = &[u8]> {
    std::iter::from_fn(move || loop {
        let t = var(&mut s)?;
        let v = match t & 7 {
            0 => {
                var(&mut s)?;
                continue;
            }
            1 => take(&mut s, 8)?,
            2 => {
                let n = var(&mut s)?;
                take(&mut s, n)?
            }
            5 => take(&mut s, 4)?,
            _ => return None,
        };
        if t == tag * 8 + 2 {
            return Some(v);
        }
    })
}
fn field(s: &[u8], t: usize) -> &[u8] {
    fields(s, t).next().unwrap_or_default()
}
fn text(s: &[u8]) -> &str {
    std::str::from_utf8(s).unwrap_or_default()
}
fn uri(kind: &str, s: &[u8]) -> String {
    let Ok(id) = s.try_into() else {
        return String::new();
    };
    let mut n = u128::from_be_bytes(id);
    let mut buf = [0; 22];
    for c in buf.iter_mut().rev() {
        *c = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ"[(n % 62) as usize];
        n /= 62
    }
    format!("spotify:{kind}:{}", text(&buf))
}
fn track(v: &[u8]) -> Option<Item> {
    let envelope = field(v, 2);
    if !field(envelope, 1).ends_with(b"spotify.metadata.Track") {
        return None;
    }
    let t = field(envelope, 2);
    let mut data = t;
    let mut duration = 0;
    while let Some(key) = var(&mut data) {
        match key & 7 {
            0 => {
                let val = var(&mut data)?;
                if key == 56 {
                    duration = (val / 2) as u64;
                    break;
                }
            }
            2 => {
                let n = var(&mut data)?;
                take(&mut data, n)?;
            }
            _ => break,
        }
    }
    let album = field(t, 3);
    let cover = fields(field(album, 17), 1)
        .map(|a| field(a, 1))
        .find(|id| id.len() == 20)
        .map(|id| {
            use std::fmt::Write;
            let mut url = String::from("https://i.scdn.co/image/");
            for c in id {
                let _ = write!(url, "{c:02x}");
            }
            url
        })
        .unwrap_or_default();
    let name = text(field(t, 2));
    if name.is_empty() {
        return None;
    }
    Some(Item {
        name: name.into(),
        uri: uri("track", field(t, 1)),
        artist: fields(t, 4)
            .map(|a| text(field(a, 2)))
            .collect::<Vec<_>>()
            .join(", "),
        artist_uri: uri("artist", field(field(t, 4), 1)),
        album: text(field(album, 2)).into(),
        album_uri: uri("album", field(album, 1)),
        duration,
        cover,
        ..Default::default()
    })
}
const LIST: &[u8] = b"!pl#slc#'spotify:playlist:37i9dQZF1EJ";
const SONG: &[u8] = b"!xmeta#cache#\x01*#$";
fn add_credits(raw: &[u8], username: &str, song: &str, credits: &mut Credits) -> Option<String> {
    let metadata: serde_json::Value = serde_json::from_slice(raw).ok()?;
    let mut avatar = None;
    let mut ids = Vec::new();
    for person in metadata["attributed_users"].as_array()?.iter().take(10) {
        let image = person["image_url"]
            .as_str()
            .filter(|url| crate::art::profile_url(url))
            .unwrap_or_default();
        if !username.is_empty() && !image.is_empty() && person["username"] == username {
            avatar = Some(image.to_owned());
        }
        let initial = person["display_name"]
            .as_str()
            .and_then(|s| s.trim().chars().next())
            .map(|c| c.to_uppercase().collect::<String>())
            .unwrap_or_default();
        if image.is_empty() && initial.is_empty() {
            continue;
        }
        let member = Member {
            image: image.to_owned(),
            initial,
        };
        let index = credits
            .members
            .iter()
            .position(|m| *m == member)
            .unwrap_or_else(|| {
                credits.members.push(member);
                credits.members.len() - 1
            });
        if !ids.contains(&index) {
            ids.push(index);
        }
    }
    if !ids.is_empty() {
        credits.tracks.insert(song.to_owned(), ids);
    }
    avatar
}

fn read(files: &[PathBuf], username: &str) -> Vec<Blend> {
    let mut lists = HashMap::new();
    scan(files, &BTreeSet::new(), LIST, |k, seq, v| {
        let Some(id) = k.get(9..48).map(text).filter(|id| is(id)) else {
            return;
        };
        let prev = lists.entry(id.to_owned()).or_insert((0, None));
        if seq <= prev.0 {
            return;
        }
        *prev = (seq, None);
        let meta = field(v, 3);
        let Some(cover) = fields(meta, 13)
            .map(|c| text(field(c, 2)))
            .find(|s| s.starts_with("https://blend-playlist-covers.spotifycdn.com/"))
        else {
            return;
        };
        let name = text(field(meta, 1));
        if name.is_empty() {
            return;
        }
        let mut avatar = None;
        let mut credits = Credits::default();
        let mut ids = Vec::new();
        for row in fields(field(v, 5), 3).take(200) {
            let id = text(field(row, 1));
            if !id.starts_with("spotify:track:") || id.len() != 36 {
                continue;
            }
            ids.push(id.to_owned());
            for attr in fields(field(row, 2), 11)
                .filter(|attr| field(attr, 1) == b"multiUserAttributionMetadata")
            {
                if let Some(url) = add_credits(field(attr, 2), username, id, &mut credits) {
                    avatar = Some((format!("spotify:user:{username}"), url));
                }
            }
        }
        prev.1 = Some((
            Item {
                uri: id.into(),
                name: name.into(),
                cover: cover.into(),
                artist: "Spotify".into(),
                ..Default::default()
            },
            ids,
            field(v, 1).to_vec(),
            avatar,
            credits,
        ));
    });
    let mut lists = lists
        .into_values()
        .filter_map(|(_, l)| l)
        .collect::<Vec<_>>();
    lists.sort_by(|a, b| a.0.name.cmp(&b.0.name));
    let targets = lists
        .iter()
        .flat_map(|(_, ids, _, _, _)| ids)
        .map(|id| [SONG, id.as_bytes()].concat())
        .collect::<BTreeSet<_>>();
    if targets.is_empty() {
        return vec![];
    }
    let mut songs = HashMap::new();
    scan(files, &targets, SONG, |k, seq, v| {
        let Some(key) = k.get(..SONG.len() + 36).filter(|k| targets.contains(*k)) else {
            return;
        };
        let id = text(&key[SONG.len()..]);
        let prev = songs.entry(id.to_owned()).or_insert((0, None));
        if seq > prev.0 {
            *prev = (seq, track(v).filter(|t| t.uri == id));
        }
    });
    lists
        .into_iter()
        .map(|(info, ids, revision, avatar, credits)| {
            let tracks = ids
                .iter()
                .filter_map(|id| songs.get(id)?.1.clone())
                .collect();
            Blend {
                info,
                tracks,
                revision,
                avatar,
                credits,
                updated: now(),
            }
        })
        .collect()
}
pub(super) fn discover(owner: &str) -> Vec<Blend> {
    let Some(root) = crate::platform::process::spotify_users() else {
        return vec![];
    };
    let dirs = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| e.file_name().to_string_lossy().ends_with("-user"))
        .collect::<Vec<_>>();
    let Some(dir) = dirs.iter().find(|e| {
        if owner.is_empty() {
            dirs.len() == 1
        } else {
            e.file_name().to_string_lossy()
                == format!("{}-user", owner.trim_start_matches("spotify:user:"))
        }
    }) else {
        return vec![];
    };
    let files = std::fs::read_dir(dir.path().join("primary.ldb"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "ldb"))
        .collect::<Vec<_>>();
    let folder = dir.file_name();
    let folder = folder.to_string_lossy();
    read(&files, folder.trim_end_matches("-user"))
}
#[test]
fn profile_photo_only_matches_local_username() {
    let profile_image =
        |raw: &[u8], username: &str| add_credits(raw, username, "song", &mut Credits::default());
    let data=br#"{"attributed_users":[{"username":"guest","image_url":"https://i.scdn.co/image/bbbbbbbbbbbbbbbb"},{"username":"me","image_url":"https://i.scdn.co/image/aaaaaaaaaaaaaaaa"}]}"#;
    let mut credits = Credits::default();
    add_credits(data, "me", "song", &mut credits);
    assert_eq!(credits.tracks["song"], vec![0, 1]);
    assert!(credits.members[0].image.ends_with("bbbbbbbbbbbbbbbb"));
    assert_eq!(
        profile_image(data, "me").as_deref(),
        Some("https://i.scdn.co/image/aaaaaaaaaaaaaaaa")
    );
    assert!(profile_image(data, "").is_none());
    assert!(profile_image(data, "unknown").is_none());
    assert!(profile_image(br#"{"attributed_users":[{"username":"me","image_url":"https://fake.com/image/bbbbbbbbbbbbbbbb"}]}"#,"me").is_none());
}
#[test]
#[ignore]
fn local_snapshot() {
    let start = std::time::Instant::now();
    let results = discover("");
    println!(
        "{} blends in {:?}, counts {:?}",
        results.len(),
        start.elapsed(),
        results.iter().map(|b| b.tracks.len()).collect::<Vec<_>>()
    );
    println!(
        "Local profile photos matched: {}",
        results.iter().filter(|b| b.avatar.is_some()).count()
    );
    println!(
        "Blends: {} rows attributed, {} with multiple listeners",
        results
            .iter()
            .map(|b| b.credits.tracks.len())
            .sum::<usize>(),
        results
            .iter()
            .flat_map(|b| b.credits.tracks.values())
            .filter(|ids| ids.len() > 1)
            .count()
    );
    assert!(!results.is_empty());
    let mut shelf = super::Shelf::default();
    let n = results.len();
    assert!(shelf.apply(results));
    let bytes = serde_json::to_vec(&shelf.entries).unwrap();
    let mut restored = super::Shelf {
        entries: serde_json::from_slice(&bytes).unwrap(),
        ..Default::default()
    };
    let mut library = vec![];
    restored.merge(&mut library);
    restored.merge(&mut library);
    assert_eq!(library.len(), n);
    for b in library {
        let tracks = restored.tracks(&b.uri);
        assert!(!tracks.is_empty());
        assert!(tracks.iter().all(|t| !t.name.is_empty()
            && !t.artist.is_empty()
            && !t.cover.is_empty()
            && t.duration > 0));
    }
    assert!(!restored.apply(discover("")));
}
#[test]
fn rejects_broken_blocks() {
    assert!(unpack(&[5, 1, 0]).is_none());
    assert!(unpack(&[3, 8, 1, 2]).is_none());
    assert_eq!(unpack(&[6, 4, 1, 2, 1, 2]), Some(vec![1, 2, 1, 2, 1, 2]));
    assert!(rows(&[0, 255, 255, 255, 255], |_, _| panic!()).is_none());
}

#[path = "desktop_likes.rs"]
pub(crate) mod desktop;
#[path = "likes_journal.rs"]
mod journal;
