//! Soloist 2.1 exposes add_to_queue and get_queue, but no delete, move or
//! replacement. Once edited, Sillage owns the remaining sequence locally.
//! play(uri) advances it. The original snapshots still belong to Soloist.
use crate::langue::tr;
use crate::{
    app::App,
    player::{command, spotify_uri, Item, Player},
};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(crate) struct LocalQueue {
    manual: Vec<bool>,
    pending: Option<(usize, Instant)>,
    paused_at_end: bool,
}

impl LocalQueue {
    fn edit(&mut self, p: &mut Player, index: usize, target: Option<usize>) -> bool {
        let n = p.queue.len();
        if index >= n || target.is_some_and(|t| t >= n || t == index) {
            return false;
        }
        // Translate both endpoints before changing anything. Occurrences with
        // identical URIs remain independent, including manually added copies.
        let mut order: Vec<_> = (0..n).collect();
        if p.queue_order.len() == n {
            order.clone_from(&p.queue_order);
        }
        let Some(from) = order.iter().position(|&i| i == index) else {
            return false;
        };
        let to = target.and_then(|t| order.iter().position(|&i| i == t));
        if self.manual.len() != n {
            self.manual = (0..n).map(|i| i < p.manual_count).collect();
        }
        let flag = self.manual.remove(from);
        order.remove(from);
        if let Some(to) = to {
            self.manual.insert(to, flag);
            order.insert(to, index);
        }
        p.queue = order
            .into_iter()
            .map(|i| std::mem::take(&mut p.queue[i]))
            .collect();
        self.sync(p);
        true
    }

    fn sync(&self, p: &mut Player) {
        p.queue_order = (0..p.queue.len()).collect();
        p.manual_count = self.manual.iter().take_while(|&&v| v).count();
    }

    fn consume(&mut self, p: &mut Player, i: usize) {
        self.pending = None;
        self.paused_at_end = false;
        self.manual.drain(..=i);
        p.queue.drain(..=i);
        self.sync(p);
    }

    fn due(&self, p: &Player) -> bool {
        !self.paused_at_end
            && self.pending.is_none()
            && p.playing()
            && p.repeat != "track"
            && p.item.duration > 0
            && p.position().saturating_add(150) >= p.item.duration
    }
}

impl App {
    pub(crate) fn can_edit_queue(&self) -> bool {
        self.ready()
            && self.connect.selected.is_none()
            && !self.connect.transferring
            && (self.demo
                || (self.player.active
                    && !self.player.dj_active()
                    && self.player.item.duration > 0
                    && !self.mix.waiting()))
            && !self.queue_edits.waiting()
            && self
                .local_queue
                .as_ref()
                .is_none_or(|q| q.pending.is_none())
    }

    pub(crate) fn remove_queued(&mut self, index: usize) {
        self.edit_upcoming(index, None);
    }

    pub(crate) fn move_queued(&mut self, index: usize, target: usize) {
        self.edit_upcoming(index, Some(target));
    }

    fn edit_upcoming(&mut self, i: usize, target: Option<usize>) {
        if !self.can_edit_queue() {
            self.tell(tr("La file locale n’est pas disponible pour le moment."));
            return;
        }
        let Some(item) = self.player.queue.get(i) else {
            return;
        };
        let uri = item.uri.clone();
        if !self.demo
            && self.local_queue.is_none()
            && self.player.queue.iter().any(|t| {
                !matches!(t.uri.split(':').nth(1), Some("track" | "episode"))
                    || spotify_uri(&t.uri).is_none()
            })
        {
            self.tell(tr(
                "Cette file contient des éléments que Spotilight ne peut pas relancer.",
            ));
            return;
        }
        if i == target.unwrap_or(usize::MAX) || target.is_some_and(|t| t >= self.player.queue.len())
        {
            return;
        }
        let local = self.local_queue.get_or_insert_with(Default::default);
        if !local.edit(&mut self.player, i, target) {
            return;
        }
        self.queue_edits = Default::default();
        if target.is_none() {
            self.mix.local_consumed(&uri);
            self.tell(tr("Titre retiré de la file locale de Spotilight."));
        } else {
            self.tell(tr("Ordre modifié dans la file locale de Spotilight."));
        }
    }

    pub(crate) fn local_add(&mut self, item: Item) {
        let Some(q) = &mut self.local_queue else {
            return;
        };
        if q.pending.is_some() {
            self.tell(tr("Attends la fin du changement de titre."));
            return;
        }
        let pos = self.player.manual_count;
        self.player.queue.insert(pos, item);
        q.manual.insert(pos, true);
        q.paused_at_end = false;
        q.sync(&mut self.player);
        self.tell(tr("Titre ajouté à la file locale de Spotilight."));
    }

    pub(crate) fn leave_local_queue(&mut self) {
        if self.local_queue.take().is_some() {
            self.player.clear_groups();
            self.player.queue.clear();
            if !self.demo && self.player.active && self.connect.selected.is_none() {
                self.send(json!({"type":"command","command":"get_queue","limit":0}));
            }
        }
    }

    pub(crate) fn play_local(&mut self, i: usize) {
        if !self.can_edit_queue() {
            return;
        }
        let Some(q) = &mut self.local_queue else {
            return;
        };
        let Some(item) = self.player.queue.get(i) else {
            if self.player.queue.is_empty() {
                q.paused_at_end = true;
                self.send(command("pause"));
                self.tell(tr("Fin de la file locale."));
            }
            return;
        };
        if self.demo {
            let item = item.clone();
            q.consume(&mut self.player, i);
            let previous = std::mem::replace(&mut self.player.item, item);
            self.player.history.insert(0, previous);
            self.player
                .event(&json!({"position":{"position_ms":0,"speed":1},"status":"playing"}));
            return;
        }
        let cmd = json!({"type":"command","command":"play","uri":item.uri});
        if self.engine.as_ref().is_some_and(|e| e.send(cmd)) {
            q.pending = Some((i, Instant::now()));
        } else {
            self.leave_local_queue();
            self.tell(tr("Connexion à Soloist interrompue."));
        }
    }

    pub(crate) fn local_event(&mut self, ev: &Value) {
        let Some(q) = self.local_queue.as_mut() else {
            return;
        };
        if ev["is_active"] == false || ev["logged_in"] == false {
            self.local_queue = None;
            self.player.queue.clear();
            self.player.clear_groups();
            return;
        }
        if ev["type"] == "error" && q.pending.is_some() {
            self.leave_local_queue();
            return;
        }
        if !matches!(
            ev["type"].as_str(),
            Some("track_changed" | "playback_state")
        ) {
            return;
        }
        let Some(uri) = ev["item"]["uri"].as_str().filter(|s| !s.is_empty()) else {
            return;
        };
        let changed = self.player.item.uri != uri;
        let expected = q.pending.map(|t| t.0).unwrap_or(0);
        if self
            .player
            .queue
            .get(expected)
            .is_some_and(|v| v.uri == uri)
            && (changed
                || (q.pending.is_some()
                    && (ev["type"] == "track_changed"
                        || ev["position"]["position_ms"]
                            .as_u64()
                            .is_some_and(|t| t < 800 && self.player.position() > 1000))))
        {
            for item in &self.player.queue[..=expected] {
                self.mix.local_consumed(&item.uri);
            }
            q.consume(&mut self.player, expected);
        } else if changed && q.pending.is_none() {
            // An independent playback request takes precedence.
            self.leave_local_queue();
        }
    }

    pub(crate) fn tick_local_queue(&mut self) -> bool {
        if self.local_queue.is_none() {
            return false;
        }
        if !self.ready() || self.connect.selected.is_some() || !self.player.active {
            self.local_queue = None;
            return true;
        }
        if self.connect.transferring {
            return false;
        }
        let q = self.local_queue.as_mut().unwrap();
        if q.pending
            .is_some_and(|(_, at)| at.elapsed() >= Duration::from_secs(8))
        {
            self.leave_local_queue();
            self.tell(tr("Transition non confirmée. Retour à la file de Soloist."));
            return true;
        }
        let mut dirty = false;
        while self.player.queue.len() < 3 {
            let Some(item) = self.mix.local_next(&self.web, &self.player.queue) else {
                break;
            };
            self.player.queue.push(item);
            q.manual.push(false);
            q.sync(&mut self.player);
            dirty = true;
        }
        if q.paused_at_end && self.player.position() + 500 < self.player.item.duration {
            q.paused_at_end = false;
        }
        if q.due(&self.player) {
            self.play_local(0);
            return true;
        }
        dirty
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn item(name: &str) -> Item {
        Item {
            name: name.into(),
            uri: name.into(),
            duration: 60_000,
            ..Default::default()
        }
    }

    #[test]
    fn move_uses_display_order_and_remove_targets_one_copy() {
        let mut p = Player::default();
        p.queue = vec![item("copy"), item("manual"), item("tail"), item("copy")];
        p.queue[3].name = "manual copy".into();
        p.queue_order = vec![1, 3, 0, 2];
        p.manual_count = 2;
        let mut q = LocalQueue::default();
        assert!(q.edit(&mut p, 2, Some(0)));
        assert_eq!(p.queue_order, [0, 1, 2, 3]);
        assert_eq!(p.manual_count, 2);
        assert_eq!(p.queue[2].name, "tail");
        assert!(q.edit(&mut p, 1, None));
        assert_eq!(p.manual_count, 1);
        assert_eq!(p.queue[2].name, "copy");
        assert!(!q.edit(&mut p, 1, Some(12)));
        assert!(q.edit(&mut p, 0, Some(2)));
        assert_eq!(p.manual_count, 0);
        assert_eq!(p.queue[2].name, "manual");
        assert!(q.edit(&mut p, 2, Some(0)));
        assert_eq!(p.manual_count, 1);
    }

    #[test]
    fn preview_next_plays_edited_order_and_preserves_history() {
        let mut a = App::new(false);
        a.demo = true;
        a.player.active = true;
        a.player.item = item("current");
        a.player.queue = vec![item("one"), item("two"), item("three")];
        a.move_queued(2, 0);
        a.remove_queued(1);
        a.play_local(0);
        assert_eq!(a.player.item.uri, "three");
        assert_eq!(a.player.history[0].uri, "current");
        assert_eq!(a.player.queue[0].uri, "two");
        a.local_add(item("manual"));
        assert_eq!(a.player.manual_count, 1);
        a.play_local(0);
        assert_eq!(a.player.item.uri, "manual");
        a.play_local(0);
        assert_eq!(a.player.item.uri, "two");
        a.play_local(0);
        assert!(!a.player.playing());
    }

    #[test]
    fn only_a_confirmed_transition_consumes_the_target() {
        let mut a = App::new(false);
        a.demo = true;
        a.player.active = true;
        a.player.item = item("current");
        a.player.queue = vec![item("one"), item("two")];
        a.move_queued(1, 0);
        a.local_queue.as_mut().unwrap().pending = Some((0, Instant::now()));
        a.local_event(&json!({"type":"playback_state","item":{"uri":"current"}}));
        assert_eq!(a.player.queue.len(), 2);
        a.local_event(&json!({"type":"track_changed","item":{"uri":"two"}}));
        assert_eq!(a.player.queue.len(), 1);
        assert_eq!(a.player.queue[0].uri, "one");
        a.local_event(&json!({"type":"device_changed","is_active":false}));
        assert!(a.local_queue.is_none());
    }

    #[test]
    fn pause_repeat_and_pending_block_automatic_transition() {
        let mut p = Player::default();
        p.item = item("current");
        let mut q = LocalQueue::default();
        p.event(&json!({"status":"paused","position":{"position_ms":59990}}));
        assert!(!q.due(&p));
        p.event(&json!({"status":"playing"}));
        assert!(q.due(&p));
        p.repeat = "track".into();
        assert!(!q.due(&p));
        p.repeat = "off".into();
        q.pending = Some((0, Instant::now()));
        assert!(!q.due(&p));
    }
}
