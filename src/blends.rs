#[path = "blend_cache.rs"]
mod cache;
use crate::player::Item;
pub(crate) use cache::desktop;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;

pub fn is(uri: &str) -> bool {
    uri.starts_with("spotify:playlist:37i9dQZF1EJ")
        && uri.len() == 39
        && uri[17..].bytes().all(|b| b.is_ascii_alphanumeric())
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Member {
    pub image: String,
    pub initial: String,
}

// Attribution is scoped to a playlist and bound to URIs, never to queue indices.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Credits {
    members: Vec<Member>,
    tracks: std::collections::HashMap<String, Vec<usize>>,
}
#[derive(Default, Serialize, Deserialize)]
struct Blend {
    #[serde(default)]
    credits: Credits,
    info: Item,
    tracks: Vec<Item>,
    updated: u64,
    #[serde(default)]
    revision: Vec<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    avatar: Option<(String, String)>,
}
#[derive(Default)]
pub struct Shelf {
    path: Option<PathBuf>,
    entries: Vec<Blend>,
    manual: HashSet<String>,
    active: String,
    scan: Option<std::sync::mpsc::Receiver<Vec<Blend>>>,
    next: Option<std::time::Instant>,
    profile: String,
}
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
impl Shelf {
    #[cfg(test)]
    pub(crate) fn with_photo(owner: &str, url: &str) -> Self {
        let blend = Blend {
            avatar: Some((owner.into(), url.into())),
            ..Default::default()
        };
        Self {
            entries: vec![blend],
            ..Default::default()
        }
    }
    fn credits(&self, blend: &str) -> Option<&Credits> {
        if !is(blend) {
            return None;
        }
        self.entries
            .iter()
            .find(|e| e.info.uri == blend)
            .map(|e| &e.credits)
    }
    pub fn photos(&self, blend: &str) -> impl Iterator<Item = &str> {
        self.credits(blend)
            .into_iter()
            .flat_map(|c| &c.members)
            .map(|m| m.image.as_str())
            .filter(|url| !url.is_empty())
    }
    pub(crate) fn contributors(&self, blend: &str, song: &str) -> impl Iterator<Item = &Member> {
        self.credits(blend)
            .and_then(|c| c.tracks.get(song).map(|ids| (c, ids)))
            .into_iter()
            .flat_map(|(c, ids)| ids.iter().filter_map(|&i| c.members.get(i)))
    }

    pub fn profile_image(&self, owner: &str, lists: &[Item]) -> &str {
        self.entries
            .iter()
            .filter_map(|b| b.avatar.as_ref())
            .find_map(|(id, url)| {
                // If /me is rate limited the desktop scan already required one local Spotify profile.
                // Also require that profile to appear as owner in the connected library.
                let matches = if owner.is_empty() {
                    lists.iter().any(|l| &l.artist_uri == id)
                } else {
                    owner == id
                };
                (matches && crate::art::profile_url(url)).then_some(url.as_str())
            })
            .unwrap_or_default()
    }
    pub fn refresh(&mut self) {
        self.next = None;
    }
    pub fn poll(&mut self, owner: &str) -> bool {
        if self.path.is_none() {
            return false;
        }
        if let Some(rx) = &self.scan {
            let batch = match rx.try_recv() {
                Err(std::sync::mpsc::TryRecvError::Empty) => return false,
                result => result.unwrap_or_default(),
            };
            self.scan = None;
            if owner != self.profile && !owner.is_empty() {
                self.refresh();
                return false;
            }
            return self.apply(batch);
        }
        if self.next.is_none_or(|t| t <= std::time::Instant::now()) || self.profile != owner {
            self.profile = owner.to_owned();
            let profile = self.profile.clone();
            self.next = Some(std::time::Instant::now() + std::time::Duration::from_secs(1800));
            let (tx, rx) = std::sync::mpsc::channel();
            self.scan = Some(rx);
            std::thread::spawn(move || {
                let _ = tx.send(cache::discover(&profile));
            });
        }
        false
    }
    fn apply(&mut self, batch: Vec<Blend>) -> bool {
        let mut changed = false;
        for b in batch {
            if let Some(old) = self.entries.iter_mut().find(|e| e.info.uri == b.info.uri) {
                if b.avatar.is_some() && old.avatar != b.avatar {
                    old.avatar.clone_from(&b.avatar);
                    changed = true;
                }
                // Also hydrate snapshots written before credits existed, even without a new revision.
                if !b.credits.tracks.is_empty()
                    && old.credits != b.credits
                    && (old.credits.tracks.is_empty() || b.tracks.len() >= old.tracks.len())
                {
                    old.credits.clone_from(&b.credits);
                    changed = true;
                }
                if b.revision == old.revision && b.tracks.len() <= old.tracks.len() {
                    continue;
                }
                if b.tracks.len() < old.tracks.len() {
                    continue;
                }
                // Keep a fresh Soloist snapshot ahead of a previously unseen disk revision.
                if old.revision.is_empty()
                    && !old.tracks.is_empty()
                    && now().saturating_sub(old.updated) < 86400
                {
                    old.revision = b.revision;
                    old.info = b.info;
                } else {
                    *old = b;
                }
            } else {
                self.entries.push(b);
            }
            changed = true;
        }
        if changed {
            self.save()
        }
        changed
    }
    pub fn open() -> Self {
        let path = crate::engine::home().join("blends.json");
        let mut entries: Vec<Blend> = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        entries.retain(|e| is(&e.info.uri));
        Self {
            path: Some(path),
            entries,
            ..Default::default()
        }
    }
    fn save(&self) {
        if let Some(path) = &self.path {
            let tmp = path.with_extension("tmp");
            if let Ok(bytes) = serde_json::to_vec(&self.entries) {
                if std::fs::write(&tmp, bytes).is_ok() {
                    let _ = std::fs::rename(tmp, path);
                }
            }
        }
    }
    pub fn register(&mut self, mut item: Item) {
        if !is(&item.uri) {
            return;
        }
        if item.name == item.uri {
            item.name.clear()
        }
        if let Some(b) = self.entries.iter_mut().find(|e| e.info.uri == item.uri) {
            let old = &mut b.info;
            let mut dirty = false;
            if !item.name.is_empty() && old.name != item.name {
                old.name = item.name;
                dirty = true
            }
            if !item.cover.is_empty() && old.cover != item.cover {
                old.cover = item.cover;
                dirty = true
            }
            if !dirty {
                return;
            }
        } else {
            if item.name.is_empty() {
                item.name = "Blend".into()
            }
            item.artist = "Spotify".into();
            self.entries.push(Blend {
                info: item,
                ..Default::default()
            });
        }
        self.save()
    }
    pub fn merge(&self, lists: &mut Vec<Item>) {
        for e in &self.entries {
            if let Some(old) = lists.iter_mut().find(|l| l.uri == e.info.uri) {
                if e.info.name != "Blend" {
                    old.name.clone_from(&e.info.name);
                }
                if !e.info.cover.is_empty() {
                    old.cover.clone_from(&e.info.cover);
                }
            } else {
                lists.push(e.info.clone());
            }
        }
    }
    pub fn tracks(&self, uri: &str) -> Vec<Item> {
        self.entries
            .iter()
            .find(|e| e.info.uri == uri)
            .map(|e| e.tracks.clone())
            .unwrap_or_default()
    }
    pub fn activate(&mut self, item: &Item) -> bool {
        if self.path.is_none() || self.active == item.uri {
            return false;
        }
        self.active.clone_from(&item.uri);
        self.manual.clear();
        if !is(&item.uri) {
            return false;
        }
        self.register(item.clone());
        true
    }
    pub fn capture(&mut self, uri: &str, current: &Item, event: &serde_json::Value) -> bool {
        if uri != self.active {
            return false;
        }
        let Some(b) = self.entries.iter_mut().find(|b| b.info.uri == uri) else {
            return false;
        };
        let (Some(prev), Some(next)) = (event["previous"].as_array(), event["upcoming"].as_array())
        else {
            return false;
        };
        let mut seen = HashSet::new();
        let mut tracks = Vec::new();
        let mut manual = HashSet::new();
        for row in prev.iter().rev().chain(next) {
            let item = &row["item"];
            let Some(id) = item["uri"]
                .as_str()
                .filter(|s| s.starts_with("spotify:track:"))
            else {
                continue;
            };
            if row["source"] != "context" {
                manual.insert(id.to_owned());
                continue;
            }
            if seen.insert(id.to_owned()) {
                tracks.push(Item::parse(item))
            }
        }
        if tracks.is_empty() {
            return false;
        }
        if current.uri.starts_with("spotify:track:")
            && !self.manual.contains(&current.uri)
            && !manual.contains(&current.uri)
            && seen.insert(current.uri.clone())
        {
            tracks.insert(0, current.clone())
        }
        self.manual = manual;
        if tracks.len() < b.tracks.len() && now().saturating_sub(b.updated) < 86400 {
            return false;
        }
        if tracks.len() == b.tracks.len() && b.tracks.iter().all(|t| seen.contains(&t.uri)) {
            return false;
        }
        b.tracks = tracks;
        b.updated = now();
        self.save();
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hydrate_existing_snapshot_and_keep_attribution_when_shuffled() {
        let id = "spotify:playlist:37i9dQZF1EJ12345678901";
        let info = Item {
            uri: id.into(),
            ..Default::default()
        };
        let mut shelf = Shelf {
            active: id.into(),
            ..Default::default()
        };
        shelf.entries = serde_json::from_value(
            serde_json::json!([{"info":info,"revision":[1],"updated":0,"tracks":[]}]),
        )
        .unwrap();
        let mut credits = Credits::default();
        credits.members.push(Member {
            image: "https://i.scdn.co/image/aaaaaaaaaaaaaaaa".into(),
            initial: "A".into(),
        });
        credits.tracks.insert("spotify:track:x".into(), vec![0]);
        assert!(shelf.apply(vec![Blend {
            info,
            revision: vec![1],
            credits,
            ..Default::default()
        }]));
        assert_eq!(shelf.photos(id).count(), 1);
        let ev = serde_json::json!({"previous":[],"upcoming":[{"source":"context","item":{"uri":"spotify:track:y"}},{"source":"context","item":{"uri":"spotify:track:x"}}]});
        assert!(shelf.capture(id, &Item::default(), &ev));
        assert_eq!(
            shelf
                .contributors(id, "spotify:track:x")
                .next()
                .unwrap()
                .initial,
            "A"
        );
        assert_eq!(shelf.contributors(id, "spotify:track:y").count(), 0);
        assert_eq!(
            shelf
                .contributors("spotify:playlist:37i9dQZF1EJ12345678902", "spotify:track:x")
                .count(),
            0
        );
    }
    #[test]
    fn separates_queue_and_preserves_order() {
        let uri = "spotify:playlist:37i9dQZF1EJ12345678901";
        let mut shelf = Shelf {
            active: uri.into(),
            ..Default::default()
        };
        let item = Item {
            uri: uri.into(),
            ..Default::default()
        };
        shelf.register(item.clone());
        shelf.register(item);
        assert_eq!(shelf.entries.len(), 1);
        let row = |id: &str, src: &str| serde_json::json!({"source":src,"item":{"uri":format!("spotify:track:{id}")}});
        let ev = serde_json::json!({"previous":[row("x","context")],"upcoming":[row("x","context"),row("y","context"),row("z","queue"),row("w","autoplay")]});
        assert!(shelf.capture(uri, &Item::default(), &ev));
        assert_eq!(shelf.tracks(uri).len(), 2);
        assert!(!shelf.capture(
            uri,
            &Item {
                uri: "spotify:track:z".into(),
                ..Default::default()
            },
            &ev
        ));
        assert!(!shelf.capture("other", &Item::default(), &ev));
    }

    #[test]
    fn full_blend_in_library() {
        let uri = "spotify:playlist:37i9dQZF1EJ12345678901";
        let mut catalog = crate::catalog::Catalog::new();
        catalog.connected = true;
        let shelf = &mut catalog.blends;
        shelf.active = uri.into();
        shelf.register(Item {
            uri: uri.into(),
            name: "Test".into(),
            ..Default::default()
        });
        let row = |i: usize| serde_json::json!({"source":if i<50{"context"}else{"queue"},"item":{"uri":format!("spotify:track:{i:022}")}});
        let snapshot = |n: usize| serde_json::json!({"previous":[row(1),row(0)],"upcoming":(3..n).map(row).collect::<Vec<_>>()});
        let current = Item {
            uri: format!("spotify:track:{:022}", 2),
            ..Default::default()
        };
        assert!(shelf.capture(uri, &current, &snapshot(53)));
        assert!(!shelf.capture(uri, &current, &snapshot(13)));
        catalog.merge_blends();
        catalog.merge_blends();
        assert_eq!(catalog.lists.items.len(), 1);
        assert_eq!(catalog.lists.fetched, 0);
        catalog.load(crate::catalog::View::Playlist(0), false);
        assert_eq!(catalog.tracks.items.len(), 50);
        assert!(catalog.pending.is_none());
        assert!(!catalog.playlist_target(&catalog.lists.items[0]));
    }
}
