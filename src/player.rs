use crate::langue::a_traduire;
use serde_json::{json, Value};
use std::time::Instant;

pub const SEEK_SCALE: u64 = 10_000;

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Item {
    pub added: String,
    pub name: String,
    pub artist: String,
    pub artist_uri: String,
    pub album: String,
    pub album_uri: String,
    pub cover: String,
    pub uri: String,
    pub duration: u64,
}

fn name(entity: &Value) -> &str {
    entity["decorations"]["identity"]["name"]
        .as_str()
        .unwrap_or_default()
}

impl Item {
    pub(crate) fn parse(entity: &Value) -> Self {
        let d = &entity["decorations"];
        let artist = d["creators"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|c| name(&c["entity"]))
            .filter(|n| !n.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        let uri = entity["uri"].as_str().unwrap_or_default().to_owned();
        let parent = &d["parent"]["entity"];
        let album_uri = parent["uri"]
            .as_str()
            .and_then(spotify_uri)
            .filter(|s| s.starts_with("spotify:album:"))
            .unwrap_or_default();
        let artist_uri = d["creators"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| c["entity"]["uri"].as_str().and_then(spotify_uri))
            .find(|s| s.starts_with("spotify:artist:"))
            .unwrap_or_default();
        let cover = [
            &d["visual_identity"]["cover"],
            &parent["decorations"]["visual_identity"]["cover"],
        ]
        .into_iter()
        .filter_map(Value::as_array)
        .flatten()
        .filter(|v| {
            v["url"]
                .as_str()
                .is_some_and(|s| s.starts_with("https://i.scdn.co/image/"))
        })
        .min_by_key(|v| match v["size"].as_str() {
            Some("large") => 0,
            Some("medium") => 1,
            _ => 2,
        })
        .and_then(|v| v["url"].as_str())
        .unwrap_or_default()
        .to_owned();
        Self {
            added: String::new(),
            cover,
            album: name(parent).to_owned(),
            album_uri,
            artist_uri,
            name: if name(entity).is_empty() {
                uri.clone()
            } else {
                name(entity).into()
            },
            artist: if artist.is_empty() {
                name(&d["parent"]["entity"]).to_owned()
            } else {
                artist
            },
            uri,
            duration: d["playback"]["duration_ms"].as_u64().unwrap_or(0),
        }
    }
}

pub fn spotify_uri(input: &str) -> Option<String> {
    let input = input.trim();
    let (kind, id) = if let Some(s) = input.strip_prefix("spotify:") {
        s.split_once(':')?
    } else {
        let path = input
            .strip_prefix("https://open.spotify.com/")?
            .split(['?', '#'])
            .next()?;
        let path = path.trim_end_matches('/');
        let path = if path.starts_with("intl-") {
            path.split_once('/')?.1
        } else {
            path
        };
        path.split_once('/')?
    };
    (matches!(
        kind,
        "track" | "playlist" | "album" | "episode" | "artist" | "show"
    ) && id.len() == 22
        && id.bytes().all(|c| c.is_ascii_alphanumeric()))
    .then(|| format!("spotify:{kind}:{id}"))
}

#[derive(Default)]
pub struct Player {
    pub paired: bool,
    pub active: bool,
    pub status: String,
    pub item: Item,
    pub context: Item,
    pub queue: Vec<Item>,
    pub queue_order: Vec<usize>,
    pub manual_count: usize,
    pub history: Vec<Item>,
    pub volume: u64,
    pub shuffle: bool,
    pub repeat: String,
    pub quality: &'static str,
    anchor: Option<Instant>,
    pending_seek: Option<(u64, Instant)>,
    pending_volume: Option<(u64, Instant)>,
    pos: u64,
    speed: f64,
}

pub const DJ_URI: &str = "spotify:playlist:37i9dQZF1EYkqdzj48dyYq";

impl Player {
    pub fn dj_active(&self) -> bool {
        self.context.uri == DJ_URI
    }
    // Keep the engine's actual order for commands, menus and Now Playing.
    // The queue pane alone groups explicitly requested tracks at the top.
    pub fn group_queue(&mut self, ev: &Value, mix: &crate::mix::Mix, additions: &[String]) {
        let Some(rows) = ev["upcoming"].as_array() else {
            return;
        };
        let mut manual = additions.iter().collect::<Vec<_>>();
        let mut automatic = mix.autofill().iter().collect::<Vec<_>>();
        let mut rest = Vec::new();
        self.queue_order.clear();
        for (i, row) in rows.iter().enumerate() {
            if row["source"] == "queue" {
                if let Some(idx) = automatic
                    .iter()
                    .position(|v| row["item"]["uri"] == v.as_str())
                {
                    automatic.swap_remove(idx);
                } else if let Some(idx) =
                    manual.iter().position(|v| row["item"]["uri"] == v.as_str())
                {
                    manual.swap_remove(idx);
                    self.queue_order.push(i);
                    continue;
                }
            }
            rest.push(i);
        }
        self.manual_count = self.queue_order.len();
        self.queue_order.extend(rest);
    }

    pub fn clear_groups(&mut self) {
        self.queue_order.clear();
        self.manual_count = 0;
    }
    // Soloist's previous list belongs to a queue, whereas recents span
    // multiple queues. Record transitions only after playback confirms them.
    fn change_item(&mut self, item: Item) {
        if self.item.uri != item.uri && !self.item.uri.is_empty() {
            let previous = std::mem::take(&mut self.item);
            if self.history.first().is_none_or(|t| t.uri != previous.uri) {
                self.history.insert(0, previous);
            } else if !previous.artist.is_empty() {
                self.history[0] = previous;
            }
        }
        self.item = item;
    }
    fn merge_previous(&mut self, rows: &[Value]) {
        if rows.is_empty() {
            return;
        }
        if self.history.is_empty() {
            self.history = rows.iter().map(|v| Item::parse(&v["item"])).collect();
            return;
        }
        // A longer snapshot may arrive after the initial short queue.
        let mut known: std::collections::HashSet<&str> =
            self.history.iter().map(|t| t.uri.as_str()).collect();
        let missing: Vec<_> = rows
            .iter()
            .map(|v| &v["item"])
            .filter(|v| {
                v["uri"]
                    .as_str()
                    .is_some_and(|uri| !uri.is_empty() && known.insert(uri))
            })
            .map(Item::parse)
            .collect();
        self.history.extend(missing);
    }

    pub fn remote_state(&mut self, data: &Value) {
        let item = crate::catalog::parse(data, false).unwrap_or_default();
        if item.uri != self.item.uri {
            self.pending_seek = None;
        }
        self.change_item(item);
        if let Some(url) = data["item"]["album"]["images"]
            .as_array()
            .and_then(|images| {
                images
                    .iter()
                    .filter(|img| img["url"].is_string())
                    .max_by_key(|img| img["width"].as_u64().unwrap_or_default())
            })
            .and_then(|img| img["url"].as_str())
        {
            self.item.cover = url.into();
        }
        self.event(&json!({
            "status":if data["is_playing"]==true{"playing"}else{"paused"},
            "volume":data["device"]["volume_percent"],
            "position":{"position_ms":data["progress_ms"],"speed":1},
            "options":{"shuffle":data["shuffle_state"],"repeat":data["repeat_state"]}
        }));
    }
    pub fn begin_volume(&mut self, value: u64) {
        self.pending_volume = Some((value, Instant::now()));
    }
    pub fn volume_ready(&self) -> bool {
        self.pending_volume
            .is_none_or(|(_, t)| t.elapsed().as_millis() >= 20)
    }
    pub fn display_volume(&self) -> u64 {
        self.pending_volume.map_or(self.volume, |(v, _)| v)
    }
    pub fn expire_volume(&mut self) -> bool {
        if self
            .pending_volume
            .is_some_and(|(_, t)| t.elapsed().as_millis() >= 800)
        {
            self.pending_volume = None;
            return true;
        }
        false
    }
    pub fn playing(&self) -> bool {
        self.status == "playing"
    }
    pub fn position(&self) -> u64 {
        if let Some((target, sent)) = self.pending_seek {
            if sent.elapsed().as_millis() < 2500 {
                return target;
            }
        }
        self.reported_position()
    }
    pub fn begin_seek(&mut self, ms: u64) {
        self.pending_seek = Some((ms.min(self.item.duration), Instant::now()));
    }
    pub fn expire_seek(&mut self) -> bool {
        if self
            .pending_seek
            .is_some_and(|(_, sent)| sent.elapsed().as_millis() >= 2500)
        {
            self.pending_seek = None;
            return true;
        }
        false
    }
    /// Position imposée, pour filmer la démonstration image par image.
    #[cfg(test)]
    pub fn hold(&mut self, ms: u64) {
        (self.pos, self.anchor, self.pending_seek) = (ms, None, None);
    }
    fn reported_position(&self) -> u64 {
        let dt = self
            .anchor
            .map(|i| i.elapsed().as_millis())
            .unwrap_or_default();
        let delta = if self.playing() {
            (dt as f64 * self.speed) as u64
        } else {
            0
        };
        self.pos.saturating_add(delta).min(self.item.duration)
    }
    pub fn event(&mut self, e: &Value) -> Vec<Value> {
        let kind = e["type"].as_str().unwrap_or("");
        let mut cmds = vec![];
        if kind == "error" {
            self.pending_seek = None;
        }
        if matches!(kind, "auth_state" | "device_changed" | "playback_state") {
            if let Some(active) = e["is_active"].as_bool() {
                self.active = active;
            }
        }
        if kind == "auth_state" {
            if e["logged_in"] == true {
                self.paired = true;
                cmds.push(command("get_state"));
                cmds.push(command("get_queue"));
            } else {
                *self = Self::default();
            }
        }
        if matches!(kind, "track_changed" | "playback_state") {
            let item = Item::parse(&e["item"]);
            if item.uri != self.item.uri {
                self.pending_seek = None;
                self.quality = "";
                self.pos = 0;
                self.anchor = Some(Instant::now());
            }
            self.change_item(item);
        }
        if matches!(kind, "playback_state" | "context_changed") {
            self.context = Item::parse(&e["context"]);
        }
        if kind == "playback_state" {
            let quality = &e["audio_quality"];
            self.quality = match quality["tier"].as_str().unwrap_or("") {
                "lossless" if quality["source_bit_depth"] == 24 => {
                    a_traduire("Sans perte · 24 bits")
                }
                "lossless" if quality["source_bit_depth"] == 16 => {
                    a_traduire("Sans perte · 16 bits")
                }
                "lossless" => a_traduire("Sans perte"),
                "very_high" => a_traduire("Très haute"),
                "high" => a_traduire("Haute"),
                "normal" => a_traduire("Normale"),
                "low" => a_traduire("Basse"),
                _ => "",
            }
            .into();
        }
        if let Some(s) = e["status"].as_str() {
            self.pos = self.reported_position();
            self.anchor = Some(Instant::now());
            self.status = s.to_owned();
            if self.playing() && self.speed == 0.0 {
                self.speed = 1.;
            }
        }
        if let Some(ms) = e["position"]["position_ms"].as_u64() {
            if let Some((target, sent)) = self.pending_seek {
                let elapsed = sent.elapsed().as_millis() as u64;
                if ms.abs_diff(target) <= 200
                    || (self.playing() && ms >= target && ms - target <= elapsed + 200)
                {
                    self.pending_seek = None;
                }
            }
            self.pos = ms;
            self.speed = e["position"]["speed"].as_f64().unwrap_or(1.);
            self.anchor = Some(Instant::now());
        }
        if let Some(v) = e["volume"].as_u64() {
            self.volume = v.min(100);
            if self
                .pending_volume
                .is_some_and(|(target, _)| target == self.volume)
            {
                self.pending_volume = None;
            }
        }
        if let Some(shuffle) = e["options"]["shuffle"].as_bool() {
            self.shuffle = shuffle;
        }
        if let Some(r) = e["options"]["repeat"].as_str() {
            self.repeat = r.into();
        }
        if let Some(q) = e["upcoming"].as_array() {
            self.queue = q.iter().map(|v| Item::parse(&v["item"])).collect();
        }
        if let Some(q) = e["previous"].as_array() {
            self.merge_previous(q);
        }
        cmds
    }
}

pub fn command(name: &str) -> Value {
    json!({"type":"command","command":name})
}
pub fn clock(ms: u64) -> String {
    format!("{}:{:02}", ms / 60000, ms / 1000 % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quality_reports_only_what_the_active_stream_exposes() {
        let mut p = Player::default();
        p.event(&json!({"type":"playback_state","audio_quality":{"tier":"lossless","source_bit_depth":24}}));
        assert_eq!(p.quality, "Sans perte · 24 bits");
        p.event(&json!({"type":"playback_state","audio_quality":{"tier":"very_high","source_bit_depth":null}}));
        assert_eq!(p.quality, "Très haute");
        p.event(
            &json!({"type":"track_changed","item":{"uri":"spotify:track:1234567890123456789012"}}),
        );
        assert!(p.quality.is_empty());
    }
    #[test]
    fn soloist_links_the_first_artist_and_album() {
        let artist = "spotify:artist:1234567890123456789012";
        let album = "spotify:album:1234567890123456789012";
        let item = Item::parse(&json!({"decorations":{
            "parent":{"entity":{"uri":album,"decorations":{"identity":{"name":"Hiver"}}}},
            "creators":[{"entity":{"uri":artist,"decorations":{"identity":{"name":"Léa"}}}},
            {"entity":{"uri":"spotify:artist:2234567890123456789012","decorations":{"identity":{"name":"Ana"}}}}]
        }}));
        assert_eq!(item.album_uri, album);
        assert_eq!(item.artist_uri, artist);
        assert_eq!(item.artist, "Léa, Ana");
    }
    #[test]
    fn accept_only_spotify() {
        let uri = "spotify:album:1234567890123456789012";
        assert_eq!(
            spotify_uri(" https://open.spotify.com/intl-fr/album/1234567890123456789012?si=xyz ")
                .as_deref(),
            Some(uri)
        );
        assert_eq!(spotify_uri(uri).as_deref(), Some(uri));
        for s in [
            "https://open.spotify.com.example.org/album/1234567890123456789012",
            "spotify:album:123",
            "secret",
            "https://open.spotify.com/track/1234567890123456789012/other",
        ] {
            assert!(spotify_uri(s).is_none());
        }
    }
    #[test]
    fn seek_keeps_last_click_until_soloist_confirms() {
        let mut p = Player::default();
        p.item.duration = 225000;
        p.event(&json!({"status":"paused","position":{"position_ms":30000}}));
        p.begin_seek(97000);
        assert_eq!(p.position(), 97000);
        p.event(&json!({"type":"position_sync","position":{"position_ms":30100}}));
        assert_eq!(p.position(), 97000);
        p.begin_seek(12000);
        p.event(&json!({"type":"position_sync","position":{"position_ms":97000}}));
        assert_eq!(p.position(), 12000);
        p.event(&json!({"type":"position_sync","position":{"position_ms":12005}}));
        assert_eq!(p.position(), 12005);
        assert!(p.pending_seek.is_none());
    }

    #[test]
    fn seek_resets_on_timeout_error_or_new_track() {
        let mut p = Player::default();
        p.item.duration = 100000;
        p.event(&json!({"status":"paused","position":{"position_ms":45000}}));
        p.begin_seek(86000);
        p.pending_seek.as_mut().unwrap().1 -= std::time::Duration::from_secs(3);
        assert!(p.expire_seek());
        assert_eq!(p.position(), 45000);
        p.begin_seek(12000);
        p.event(&json!({"type":"error"}));
        assert_eq!(p.position(), 45000);
        p.begin_seek(34000);
        p.event(&json!({"type":"track_changed","item":{"uri":"other"}}));
        assert!(p.pending_seek.is_none());
    }
    #[test]
    fn recent_tracks_survive_replaced_queue() {
        let mut p = Player::default();
        let track = |id: &str| json!({"type":"track_changed","item":{"uri":id}});
        let queue = |previous: &[&str]| json!({"type":"queue_changed","upcoming":[{"item":{"uri":"new"}}],"previous":previous.iter().map(|uri|json!({"item":{"uri":uri}})).collect::<Vec<_>>()});
        p.event(&track("a"));
        p.event(&queue(&["older"]));
        p.event(&queue(&[]));
        assert_eq!(p.history[0].uri, "older");
        p.event(&track("b"));
        p.event(&json!({"type":"playback_state","item":{"uri":"b"}}));
        p.event(&queue(&["a"]));
        p.event(&queue(&[]));
        p.event(&track("older"));
        p.event(&queue(&["b", "a", "older", "oldest"]));
        assert_eq!(p.queue[0].uri, "new");
        assert_eq!(
            p.history.iter().map(|i| i.uri.as_str()).collect::<Vec<_>>(),
            ["b", "a", "older", "oldest"]
        );
        p.event(&json!({"type":"auth_state","logged_in":false}));
        assert!(p.history.is_empty());
    }
    #[test]
    fn queue_without_local_cap() {
        let mut p = Player::default();
        assert_eq!(
            p.event(&json!({"type":"auth_state","logged_in":true}))[1],
            command("get_queue")
        );
        let rows = vec![json!({"item":{"uri":"sample"}}); 124];
        p.event(&json!({"type":"queue_changed","upcoming":rows,"previous":rows}));
        assert_eq!((p.queue.len(), p.history.len()), (124, 124));
    }
    #[test]
    fn session_and_queue() {
        let mut p = Player::default();
        assert_eq!(
            p.event(&json!({"type":"auth_state","logged_in":true}))
                .len(),
            2
        );
        let item = json!({"uri":"test","decorations":{"identity":{"name":"Été"},"creators":[{"entity":{"decorations":{"identity":{"name":"A"}}}}],"playback":{"duration_ms":90000}}});
        p.event(&json!({"type":"playback_state","item":item,"status":"paused","volume":43,"position":{"position_ms":61000,"speed":0.0},"options":{"shuffle":true}}));
        assert_eq!(clock(p.position()), "1:01");
        assert_eq!(p.item.artist, "A");
        assert!(p.shuffle);
        p.event(&json!({"type":"queue_changed","upcoming":[{"item":item}]}));
        assert_eq!(p.queue[0].name, "Été");
        p.event(&json!({"type":"volume_changed","volume":120}));
        assert_eq!(p.volume, 100);
        p.event(&json!({"type":"auth_state","logged_in":false}));
        assert!(!p.paired && p.queue.is_empty() && p.item.uri.is_empty());
    }
}

#[cfg(test)]
mod cover_tests {
    use super::*;
    #[test]
    fn large_cover_for_local_and_remote_playback() {
        let low = "https://i.scdn.co/image/0123456789abcdef";
        let high = "https://i.scdn.co/image/abcdef0123456789";
        let mut player = Player::default();
        player.event(&json!({"type":"track_changed","item":{"decorations":{"visual_identity":{"cover":[{"size":"medium","url":low},{"size":"large","url":high}]}}}}));
        assert_eq!(player.item.cover, high);
        player.remote_state(&json!({"item":{"uri":"spotify:track:0123456789012345678901","album":{"images":[{"width":300,"url":low},{"width":640,"url":high}]}},"device":{"volume_percent":45},"is_playing":true}));
        assert_eq!(player.item.cover, high);
        assert!(player.playing());
        assert_eq!(player.volume, 45);
    }
}
