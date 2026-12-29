//! Conserve l'intention d'écoute pendant un changement de contexte Soloist.
//! Les requêtes de lecture et les réponses sont asynchrones. Un événement
//! retardé d'un ancien titre ne doit pas remplir la nouvelle file.
use crate::langue::tr;
use crate::player::{command, spotify_uri};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

use crate::catalog::{Catalog, Collection, View, MISSING};
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, TryRecvError};

#[derive(Debug)]
enum Pick {
    Track(String),
    Row(usize),
}
struct Page {
    offset: usize,
    rx: Receiver<Option<Collection>>,
    since: Instant,
}
#[derive(Default)]
struct Deck {
    picks: Vec<Pick>,
    seen: HashSet<String>,
    recent: HashSet<String>,
    page: Option<Page>,
    start: bool,
    view: Option<View>,
    list_id: String,
}
impl Deck {
    fn add(&mut self, uri: &str) {
        if uri.starts_with("spotify:track:") && !self.seen.contains(uri) {
            if let Some(id) = spotify_uri(uri) {
                self.seen.insert(id.clone());
                self.picks.push(Pick::Track(id));
            }
        }
    }
    fn shuffle(&mut self) {
        let mut seed = [0u8; 8];
        let _ = getrandom::fill(&mut seed);
        let mut rng = u64::from_ne_bytes(seed) | 1;
        for i in (1..self.picks.len()).rev() {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            self.picks.swap(i, rng as usize % (i + 1));
        }
        self.defer_recent();
    }
    fn defer_recent(&mut self) {
        // Draw from the end. Keep the recent songs for the end of the cycle.
        self.picks
            .sort_by_key(|pick| !matches!(pick,Pick::Track(uri) if self.recent.contains(uri)));
    }
    fn resolve(&mut self, offset: usize, page: &Collection) {
        self.picks.retain_mut(|pick| {
            let Pick::Row(row) = pick else {
                return true;
            };
            if !(offset..offset + 50).contains(row) {
                return true;
            }
            let Some(item) = page
                .positions
                .get(*row - offset)
                .and_then(|i| page.items.get(*i))
            else {
                return false;
            };
            if !item.uri.starts_with("spotify:track:") || !self.seen.insert(item.uri.clone()) {
                return false;
            }
            *pick = Pick::Track(item.uri.clone());
            true
        });
        self.defer_recent();
    }
    fn take(&mut self) -> Option<String> {
        if !matches!(self.picks.last(), Some(Pick::Track(_))) {
            return None;
        }
        match self.picks.pop()? {
            Pick::Track(uri) => Some(uri),
            _ => unreachable!(),
        }
    }
}

#[derive(Default)]
pub struct Mix {
    pending: Option<(String, Instant)>,
    current: String,
    deck: Deck,
    recent: VecDeque<String>,
    ahead: Vec<String>,
    manual: Vec<String>,
    toggle: Option<(bool, Instant)>,
    requested: Option<Instant>,
}
fn set_shuffle(enabled: bool) -> Value {
    json!({"type":"command","command":"set_shuffle","enabled":enabled})
}
impl Mix {
    pub(crate) fn local_consumed(&mut self, uri: &str) {
        if !self.forget_manual(uri) {
            self.ahead.retain(|v| v != uri);
        }
        self.deck.seen.insert(uri.to_owned());
        self.deck
            .picks
            .retain(|v| !matches!(v,Pick::Track(t) if t==uri));
    }

    pub(crate) fn local_next(
        &mut self,
        web: &Catalog,
        queue: &[crate::player::Item],
    ) -> Option<crate::player::Item> {
        if self.current.is_empty() || self.pending.is_some() {
            return None;
        }
        while let Some(uri) = self.deck.take() {
            if queue.iter().any(|i| i.uri == uri) {
                continue;
            }
            let item = self
                .deck
                .view
                .and_then(|v| web.data(v))
                .and_then(|d| d.items.iter().find(|i| i.uri == uri))
                .cloned()
                .unwrap_or_else(|| crate::player::Item {
                    name: tr("Titre du mélange").into(),
                    uri: uri.clone(),
                    ..Default::default()
                });
            self.ahead.push(uri);
            return Some(item);
        }
        None
    }
    pub fn autofill(&self) -> &[String] {
        &self.ahead
    }
    fn reset(&mut self) {
        *self = Self {
            recent: std::mem::take(&mut self.recent),
            ..Default::default()
        };
    }
    fn remember(&mut self, uri: &str) {
        if !uri.starts_with("spotify:track:") || self.recent.front().is_some_and(|s| s == uri) {
            return;
        }
        self.recent.retain(|v| v != uri);
        self.recent.push_front(uri.to_string());
        self.recent.truncate(50);
    }
    pub fn begin_list(
        &mut self,
        view: View,
        web: &Catalog,
        chosen: Option<&str>,
        player: &crate::player::Player,
    ) -> Option<Value> {
        let data = web.data(view)?;
        self.reset();
        self.remember(&player.item.uri);
        let deck = &mut self.deck;
        deck.view = Some(view);
        if let View::Playlist(i) = view {
            deck.list_id = web.lists.items.get(i)?.uri.rsplit(':').next()?.into();
        }
        if let Some(uri) = chosen {
            deck.seen.insert(uri.to_string());
        }
        let n = data.positions.len().max(data.items.len());
        deck.recent = self
            .recent
            .iter()
            .chain(player.history.iter().map(|i| &i.uri))
            .take(50.min(n.saturating_sub(1)))
            .cloned()
            .collect();
        if data.positions.is_empty() {
            for t in &data.items {
                deck.add(&t.uri);
            }
        } else {
            for (row, &i) in data.positions.iter().enumerate() {
                if i == MISSING {
                    deck.picks.push(Pick::Row(row));
                } else if let Some(t) = data.items.get(i) {
                    deck.add(&t.uri);
                }
            }
        }
        deck.shuffle();
        if let Some(uri) = chosen {
            return Some(self.play(uri));
        }
        deck.start = true;
        self.poll(web)
    }
    fn play(&mut self, uri: &str) -> Value {
        self.deck.start = false;
        self.pending = Some((uri.to_owned(), Instant::now()));
        json!({"type":"command","command":"play","uri":uri})
    }
    pub fn waiting(&self) -> bool {
        self.deck.start
    }
    // Les ajouts explicites de la personne ne font pas partie des trois
    // morceaux préparés par le mélange. Leur passage conserve la même liste.
    pub fn manual_queue(&mut self, uri: &str) {
        if !self.current.is_empty() || self.pending.is_some() {
            self.manual.push(uri.to_string());
        }
    }
    pub fn forget_manual(&mut self, uri: &str) -> bool {
        if let Some(i) = self.manual.iter().position(|v| v == uri) {
            self.manual.remove(i);
            return true;
        }
        false
    }
    pub fn cancel_start(&mut self) {
        if self.waiting() {
            self.reset();
        }
    }
    pub fn poll(&mut self, web: &Catalog) -> Option<Value> {
        let d = &mut self.deck;
        let view = d.view?;
        if self.ahead.len() >= 3 {
            return None;
        }
        let mut refresh = false;
        if let Some(p) = &d.page {
            let reply = match p.rx.try_recv() {
                Ok(page) => page,
                Err(TryRecvError::Empty) if p.since.elapsed() < Duration::from_secs(4) => {
                    return None
                }
                _ => None,
            };
            let offset = p.offset;
            d.page = None;
            if let Some(page) = reply {
                d.resolve(offset, &page);
            } else {
                // On an API failure fall back to the known tracks without hammering the service.
                d.picks.retain(|p| matches!(p, Pick::Track(_)));
            }
            refresh = true;
        }
        if let Some(Pick::Row(row)) = d.picks.last() {
            let offset = row / 50 * 50;
            d.page = Some(Page {
                offset,
                rx: web.mix_page(view, d.list_id.clone(), offset),
                since: Instant::now(),
            });
            return None;
        }
        if d.start {
            let Some(uri) = d.take() else {
                d.start = false;
                return None;
            };
            return Some(self.play(&uri));
        }
        (refresh && !self.current.is_empty() && !d.picks.is_empty()).then(|| command("get_queue"))
    }

    pub fn enabled(&self, reported: bool) -> bool {
        if let Some((wanted, _)) = self
            .toggle
            .filter(|(_, since)| since.elapsed() < Duration::from_secs(3))
        {
            return wanted;
        }
        self.deck.start
            || reported
            || self
                .pending
                .as_ref()
                .is_some_and(|(_, t)| t.elapsed() < Duration::from_secs(12))
            || (!self.current.is_empty() && (!self.deck.picks.is_empty() || !self.ahead.is_empty()))
    }
    pub fn toggle(&mut self, enabled: bool) -> Value {
        *self = Self {
            recent: std::mem::take(&mut self.recent),
            toggle: Some((enabled, Instant::now())),
            ..Default::default()
        };
        set_shuffle(enabled)
    }
    pub fn start<'a>(
        &mut self,
        uri: &str,
        enabled: bool,
        source: impl Iterator<Item = &'a str>,
    ) -> Value {
        self.reset();
        if enabled {
            if uri.starts_with("spotify:track:") {
                self.deck.seen.insert(uri.to_string());
                for s in source {
                    self.deck.add(s);
                }
                self.deck.recent = self.recent.iter().cloned().collect();
                self.deck.shuffle();
            }
            return self.play(uri);
        }
        json!({"type":"command","command":"play","uri":uri})
    }
    pub fn event(&mut self, ev: &Value) -> Vec<Value> {
        let kind = ev["type"].as_str().unwrap_or("");
        let mut out = Vec::new();
        if kind == "auth_state" && ev["logged_in"] == false
            || ev["is_active"] == false && self.pending.is_none() && !self.waiting()
        {
            self.reset();
            return out;
        }
        if let Some((wanted, _)) = self.toggle {
            if ev["options"]["shuffle"].as_bool() == Some(wanted) {
                self.toggle = None;
            }
        }
        if matches!(kind, "track_changed" | "playback_state") {
            let uri = ev["item"]["uri"].as_str().unwrap_or_default();
            if ev["is_active"] != false {
                self.remember(uri);
            }
            if let Some((target, at)) = &self.pending {
                if at.elapsed() >= Duration::from_secs(12) {
                    self.reset();
                    return out;
                }
                if uri.is_empty()
                    || (uri != target && ev["context"]["uri"] != *target)
                    || ev["is_active"] == false
                {
                    return out;
                }
                self.pending = None;
                self.current = uri.into();
                self.toggle = Some((true, Instant::now()));
                out.push(set_shuffle(true));
                out.push(command("get_queue"));
                out.push(command("get_state"));
            } else if !self.current.is_empty() && !uri.is_empty() && self.current != uri {
                let automatic = self.ahead.iter().position(|v| v == uri);
                if let Some(i) = automatic {
                    self.ahead.drain(..=i);
                }
                let manual = self.forget_manual(uri);
                if manual {
                    self.deck.seen.insert(uri.to_owned());
                    self.deck
                        .picks
                        .retain(|p| !matches!(p, Pick::Track(id) if id==uri));
                }
                if automatic.is_some() || manual {
                    self.current = uri.into();
                    self.requested = None;
                    out.push(command("get_queue"));
                } else {
                    self.reset();
                }
            }
        }
        if kind == "queue_changed" && !self.current.is_empty() && !self.deck.picks.is_empty() {
            let Some(queue) = ev["upcoming"].as_array() else {
                return out;
            };
            let contains = |uri: &str| queue.iter().any(|e| e["item"]["uri"] == uri);
            if self.ahead.last().is_some_and(|s| !contains(s))
                && self
                    .requested
                    .is_some_and(|t| t.elapsed() < Duration::from_secs(4))
            {
                return out;
            }
            self.ahead.retain(|v| contains(v));
            // N'ajouter qu'un titre à la fois et attendre sa présence dans la file.
            if self.ahead.len() + self.manual.len() < 3 {
                while let Some(next) = self.deck.take() {
                    if contains(&next) || self.manual.contains(&next) {
                        continue;
                    }
                    out.push(json!({"type":"command","command":"add_to_queue","uri":next}));
                    self.ahead.push(next);
                    self.requested = Some(Instant::now());
                    break;
                }
            }
        }
        out
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const A: &str = "spotify:track:AAAAAAAAAAAAAAAAAAAAAA";
    const B: &str = "spotify:track:BBBBBBBBBBBBBBBBBBBBBB";
    const C: &str = "spotify:track:CCCCCCCCCCCCCCCCCCCCCC";
    fn playing(s: &str) -> Value {
        json!({"type":"playback_state","item":{"uri":s},"options":{"shuffle":false},"is_active":true})
    }
    #[test]
    fn sparse_shuffle_draws_all_positions_once_and_defers_recent() {
        fn page(first: usize) -> Collection {
            let items = (first..(first + 50).min(3517))
                .map(|i| crate::player::Item {
                    uri: format!("spotify:track:{i:022}"),
                    ..Default::default()
                })
                .collect::<Vec<_>>();
            Collection {
                positions: (0..items.len()).collect(),
                items,
                ..Default::default()
            }
        }
        let mut web = Catalog::new();
        web.connected = false;
        web.likes = page(0);
        web.likes.positions.resize(3517, MISSING);
        let mut player = crate::player::Player::default();
        player.item = web.likes.items[0].clone();
        let mut m = Mix::default();
        let first = m.begin_list(View::Likes, &web, None, &player);
        let mut played = HashSet::new();
        if let Some(cmd) = first {
            assert!(played.insert(cmd["uri"].as_str().unwrap().to_owned()));
        }
        let mut pages = 0;
        while let Some(pick) = m.deck.picks.last() {
            if let Pick::Row(row) = pick {
                let base = *row / 50 * 50;
                m.deck.resolve(base, &page(base));
                pages += 1;
            } else {
                let track = m.deck.take().unwrap();
                if track == player.item.uri {
                    assert_eq!(played.len(), 3516);
                }
                assert!(played.insert(track));
            }
        }
        assert_eq!(pages, 70);
        assert_eq!(played.len(), 3517);
    }
    #[test]
    fn delayed_page_does_not_override_a_click() {
        let mut m = Mix::default();
        let web = Catalog::new();
        m.deck.view = Some(View::Likes);
        m.deck.start = true;
        m.deck.picks.push(Pick::Row(250));
        let (tx, rx) = std::sync::mpsc::channel();
        m.deck.page = Some(Page {
            offset: 250,
            rx,
            since: Instant::now(),
        });
        assert!(m.poll(&web).is_none());
        m.start(B, true, [A, C].into_iter());
        assert!(tx.send(None).is_err());
        assert!(m.poll(&web).is_none());
        assert_eq!(m.pending.unwrap().0, B);
    }
    #[test]
    fn chosen_track_before_unique_random_followups() {
        let mut m = Mix::default();
        assert_eq!(m.start(A, true, [A, B, C, B].into_iter())["uri"], A);
        assert!(m.event(&playing(B)).is_empty());
        let next = m.event(&playing(A));
        assert_eq!(next[0], set_shuffle(true));
        assert!(m.enabled(false));
        assert!(m.event(&playing(A)).is_empty());
        let q = json!({"type":"queue_changed","upcoming":[]});
        let first = m.event(&q)[0]["uri"].clone();
        assert!(first == B || first == C);
        assert!(m.event(&q).is_empty());
        let second = m.event(&json!({"type":"queue_changed","upcoming":[{"item":{"uri":first}}]}));
        assert_ne!(second[0]["uri"], first);
        assert_ne!(second[0]["uri"], A);
        m.toggle(false);
        assert!(m.event(&q).is_empty());
        assert!(!m.enabled(true));
    }
    #[test]
    fn dj_context_replaces_the_local_shuffle_deck() {
        let mut m = Mix::default();
        m.start(A, true, [B, C].into_iter());
        let cmd = m.start(crate::player::DJ_URI, false, std::iter::empty());
        assert_eq!(
            cmd,
            json!({"type":"command","command":"play","uri":crate::player::DJ_URI})
        );
        assert!(m
            .event(&json!({"type":"queue_changed","upcoming":[]}))
            .is_empty());
        assert!(m.autofill().is_empty());
    }
    #[test]
    fn manual_queue_preserves_shuffle_and_avoids_repeating_the_track() {
        let mut m = Mix::default();
        m.start(A, true, [B, C].into_iter());
        m.event(&playing(A));
        m.manual_queue(B);
        assert_eq!(m.event(&playing(B)), vec![command("get_queue")]);
        assert!(m.enabled(false));
        let next = m.event(&json!({"type":"queue_changed","upcoming":[]}));
        assert_eq!(next.len(), 1);
        assert_eq!(next[0]["uri"], C);
        assert!(m.manual.is_empty());
    }
    #[test]
    fn stale_queue_snapshot_does_not_duplicate_a_manual_addition() {
        let mut m = Mix::default();
        m.start(A, true, [B, C].into_iter());
        m.event(&playing(A));
        m.manual_queue(B);
        let next = m.event(&json!({"type":"queue_changed","upcoming":[]}));
        assert_eq!(next[0]["uri"], C);
        let more = m.event(&json!({"type":"queue_changed","upcoming":[{"item":{"uri":C}}]}));
        assert!(more.is_empty());
    }
    #[test]
    fn last_click_wins_and_plain_playback_stays_plain() {
        let mut m = Mix::default();
        m.start(A, true, [B, C].into_iter());
        m.start(B, true, [A, C].into_iter());
        assert!(m.event(&playing(A)).is_empty());
        assert!(!m.event(&playing(B)).is_empty());
        m.start(C, false, [A, B].into_iter());
        assert!(m.event(&playing(C)).is_empty());
        assert!(m
            .event(&json!({"type":"queue_changed","upcoming":[]}))
            .is_empty());
    }
}
