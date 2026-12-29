//! Optimistic likes live only in the UI. SQLite and the differential sync
//! always work with confirmed data, including when a page arrives mid-click.
use super::{App, Job, View};
use crate::langue::tr;
use crate::{
    catalog::{Catalog, Collection, UNAVAILABLE},
    player::Item,
};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub(super) struct LikeEdit {
    item: Item,
    confirmed: bool,
    desired: bool,
    acknowledged: Option<Instant>,
}

// Keep only displaced records, not another copy of a 10k-track collection.
#[derive(Default)]
pub(crate) struct LikeOverlay(Vec<Splice>);

struct Splice {
    index: usize,
    row: Option<usize>,
    insert: Option<Item>,
}

impl Splice {
    // Applying a change produces its exact inverse, including the original
    // position among missing and unavailable tracks and the original date.
    fn apply(self, data: &mut Collection) -> Self {
        let Self { index, row, insert } = self;
        let undo = if let Some(item) = insert {
            data.items.insert(index, item);
            for i in &mut data.positions {
                if *i >= index && *i < UNAVAILABLE {
                    *i += 1;
                }
            }
            if let Some(at) = row {
                data.positions.insert(at, index);
            }
            data.total += 1;
            data.fetched += 1;
            None
        } else {
            if let Some(at) = row {
                data.positions.remove(at);
            }
            for i in &mut data.positions {
                if *i > index && *i < UNAVAILABLE {
                    *i -= 1;
                }
            }
            data.total = data.total.saturating_sub(1);
            data.fetched = data.fetched.saturating_sub(1);
            Some(data.items.remove(index))
        };
        Self {
            index,
            row,
            insert: undo,
        }
    }
}

impl LikeOverlay {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub(crate) fn raw_offset(&self, mut offset: usize) -> usize {
        for change in self.0.iter().rev() {
            if change.row.is_some_and(|row| row <= offset) {
                if change.insert.is_some() {
                    offset += 1;
                } else {
                    offset = offset.saturating_sub(1);
                }
            }
        }
        offset
    }
    fn show(&mut self, data: &mut Collection, edit: &LikeEdit) {
        let index = data.items.iter().position(|i| i.uri == edit.item.uri);
        let change = match (edit.desired, index) {
            (true, None) => Splice {
                index: 0,
                row: (!data.positions.is_empty()).then_some(0),
                insert: Some(edit.item.clone()),
            },
            (false, Some(index)) => Splice {
                index,
                row: data.positions.iter().position(|&i| i == index),
                insert: None,
            },
            _ => return,
        };
        self.0.push(change.apply(data));
    }
}

impl Catalog {
    pub(crate) fn undo_like_overlay(&mut self) {
        for change in self.like_overlay.0.drain(..).rev() {
            change.apply(&mut self.likes);
        }
    }
}

impl App {
    fn show_like_edits(&mut self) {
        for edit in &self.online.edits {
            self.web.like_overlay.show(&mut self.web.likes, edit);
        }
        self.invalidate_like_filter();
    }

    pub fn invalidate_like_checks(&mut self) {
        self.online.known.clear();
        self.online.checked.clear();
        self.web.undo_like_overlay();
        let desktop = self.web.local_likes();
        self.online.edits.retain(|edit| {
            if self.online.inflight.as_ref() == Some(&edit.item.uri)
                || edit.desired != edit.confirmed
            {
                return true;
            }
            let present = self.web.likes.items.iter().any(|i| i.uri == edit.item.uri);
            // A refresh started before the write may still return the old
            // state. Eventually accept newer changes from other devices.
            present != edit.desired
                && (desktop
                    || edit
                        .acknowledged
                        .is_some_and(|at| at.elapsed() < Duration::from_secs(15)))
        });
        self.show_like_edits();
    }

    pub(crate) fn merge_like_page(&mut self) {
        // A newly filled gap cannot invalidate unrelated check results.
        // Nor does it confirm/reject a write to another page.
        self.web.undo_like_overlay();
        if !self.online.checked.is_empty() || !self.online.known.is_empty() {
            for item in &self.web.likes.items {
                self.online.checked.remove(&item.uri);
                self.online.known.remove(&item.uri);
            }
        }
        self.show_like_edits();
    }

    pub(super) fn filter_like_checks(&mut self, check: &mut Vec<String>) {
        if self.web.local_likes()
            || self.web.likes_ready
                && !self.web.likes.more
                && !self.web.likes.positions.contains(&UNAVAILABLE)
        {
            check.clear();
            return;
        }
        check.retain(|uri| {
            uri.starts_with("spotify:track:")
                && !self.online.checked.contains(uri)
                && !self.online.edits.iter().any(|e| e.item.uri == *uri)
                && !self.web.likes.items.iter().any(|i| i.uri == *uri)
                && self.online.checked.insert(uri.clone())
        });
    }

    pub(super) fn accept_like_checks(&mut self, values: Vec<(String, bool)>) {
        for (uri, yes) in values {
            // A library refresh invalidates all outstanding checks.
            if self.online.checked.contains(&uri)
                && !self.online.edits.iter().any(|e| e.item.uri == uri)
            {
                self.online.known.insert(uri, yes);
            }
        }
    }

    pub fn liked(&self, uri: &str) -> bool {
        !uri.is_empty()
            && self
                .online
                .edits
                .iter()
                .find(|e| e.item.uri == uri)
                .map(|e| e.desired)
                .or_else(|| self.online.known.get(uri).copied())
                .unwrap_or_else(|| self.web.likes.items.iter().any(|t| t.uri == uri))
    }

    fn like_item(&self, uri: &str) -> Item {
        let mut item = self
            .items()
            .iter()
            .chain(&self.web.results.items)
            .chain([&self.player.item])
            .chain(&self.player.queue)
            .chain(&self.player.history)
            .chain(&self.web.likes.items)
            .find(|i| i.uri == uri)
            .cloned()
            .unwrap_or_else(|| Item {
                uri: uri.to_owned(),
                name: tr("Titre ajouté").into(),
                ..Default::default()
            });
        item.added = crate::blends::desktop::iso(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
        );
        item
    }

    pub fn like(&mut self, uri: String) {
        if self.demo {
            self.tell(tr("Les likes sont désactivés dans l’aperçu."));
            return;
        }
        if !self.web.connected {
            self.go(View::Login);
            return;
        }
        if !uri.starts_with("spotify:track:") {
            self.tell(tr("Choisis un morceau Spotify."));
            return;
        }
        if let Some(i) = self.online.edits.iter().position(|e| e.item.uri == uri) {
            let edit = &mut self.online.edits[i];
            edit.desired = !edit.desired;
            if edit.desired == edit.confirmed
                && edit.acknowledged.is_none()
                && self.online.inflight.as_ref() != Some(&uri)
            {
                self.online.edits.remove(i);
            }
        } else {
            let confirmed = self.liked(&uri);
            let item = self.like_item(&uri);
            self.online.edits.push(LikeEdit {
                item,
                confirmed,
                desired: !confirmed,
                acknowledged: None,
            });
        }
        self.web.undo_like_overlay();
        self.show_like_edits();
    }

    pub(super) fn next_like(&mut self) -> Option<Job> {
        if self.online.inflight.is_some() {
            return None;
        }
        let edit = self
            .online
            .edits
            .iter()
            .find(|e| e.desired != e.confirmed)?;
        self.online.inflight = Some(edit.item.uri.clone());
        Some(Job::Like(edit.item.uri.clone(), edit.desired))
    }

    pub(super) fn confirm_like(&mut self, uri: String, yes: bool) {
        self.online.inflight = None;
        self.online.known.insert(uri.clone(), yes);
        let Some(edit) = self.online.edits.iter_mut().find(|e| e.item.uri == uri) else {
            return;
        };
        edit.confirmed = yes;
        edit.acknowledged = Some(Instant::now());
        if self.web.local_likes() {
            self.web.note_edit(edit.item.clone(), yes);
        }
        self.web.schedule_like_sync();
        if edit.desired == yes {
            self.tell(if yes {
                tr("Ajouté aux titres likés")
            } else {
                tr("Retiré des titres likés")
            });
        }
    }

    pub(super) fn reject_like(&mut self, msg: &str) {
        let Some(uri) = self.online.inflight.take() else {
            return;
        };
        let Some(i) = self.online.edits.iter().position(|e| e.item.uri == uri) else {
            return;
        };
        let edit = &mut self.online.edits[i];
        let rollback = edit.desired != edit.confirmed;
        edit.desired = edit.confirmed;
        if edit.acknowledged.is_none() {
            self.online.edits.remove(i);
        }
        self.web.undo_like_overlay();
        self.show_like_edits();
        if rollback {
            self.tell(msg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{catalog::MISSING, remote::Answer};

    const A: &str = "spotify:track:aaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "spotify:track:bbbbbbbbbbbbbbbbbbbbbb";
    const C: &str = "spotify:track:cccccccccccccccccccccc";

    fn setup() -> App {
        let mut a = App::new(false);
        a.view = View::Likes;
        a.web.connected = true;
        a.web.likes_ready = true;
        a.web.likes = Collection {
            items: vec![Item {
                uri: A.into(),
                name: "First".into(),
                added: "old".into(),
                ..Default::default()
            }],
            total: 1,
            fetched: 1,
            positions: vec![0],
            ..Default::default()
        };
        a.player.item = Item {
            uri: B.into(),
            name: "Second".into(),
            ..Default::default()
        };
        a
    }

    #[test]
    fn immediate_add_cancel_and_stale_check() {
        let mut a = setup();
        a.online.checked.insert(B.into());
        a.like(B.into());
        assert!(a.liked(B));
        assert_eq!(a.row_count(), 2);
        assert_eq!(a.web.likes.items[0].name, "Second");
        assert_eq!(a.web.likes.positions, [0, 1]);
        a.accept_like_checks(vec![(B.into(), false)]);
        assert!(a.liked(B));
        a.like(B.into());
        assert!(!a.liked(B));
        assert_eq!(a.web.likes.total, 1);
        assert_eq!(a.web.likes.positions, [0]);
        assert!(a.next_like().is_none());
    }

    #[test]
    fn refused_removal_restores_dates_filter_and_sparse_slots() {
        let mut a = setup();
        a.web.likes.positions = vec![UNAVAILABLE, 0, MISSING];
        a.web.likes.total = 3;
        a.web.likes.fetched = 2;
        a.web.likes.more = true;
        a.query = "First".into();
        assert_eq!(a.row_count(), 1);
        a.like(A.into());
        assert_eq!(a.row_count(), 0);
        assert!(!a.liked(A));
        assert_eq!(a.web.likes.positions, [UNAVAILABLE, MISSING]);
        assert_eq!(a.web.like_overlay.raw_offset(1), 2);
        assert!(matches!(a.next_like(), Some(Job::Like(_, false))));
        let (tx, rx) = std::sync::mpsc::channel();
        a.web.answer = Some(rx);
        a.web.pending = Some(View::Login); // no real requests
        tx.send(Answer::Error("Refusé".into())).unwrap();
        assert!(a.online_tick());
        assert_eq!(a.notice, "Refusé");
        assert!(a.liked(A));
        assert_eq!(a.row_count(), 1);
        assert_eq!(a.web.likes.items[0].added, "old");
        assert_eq!(a.web.likes.positions, [UNAVAILABLE, 0, MISSING]);
        assert_eq!((a.web.likes.total, a.web.likes.fetched), (3, 2));
    }

    #[test]
    fn rapid_reversal_uses_latest_intent_then_rolls_back_to_ack() {
        let mut a = setup();
        a.like(B.into());
        assert!(matches!(a.next_like(), Some(Job::Like(_, true))));
        a.like(B.into());
        a.like(B.into());
        a.like(B.into());
        assert!(a.next_like().is_none());
        a.confirm_like(B.into(), true);
        assert!(!a.liked(B));
        assert_eq!(a.web.likes.total, 1);
        assert!(matches!(a.next_like(), Some(Job::Like(_, false))));
        a.reject_like("429");
        assert!(a.liked(B));
        assert_eq!(a.web.likes.total, 2);
        assert!(a.next_like().is_none());
    }

    #[test]
    fn stale_refresh_cannot_undo_click_but_phone_change_is_eventually_honoured() {
        let mut a = setup();
        a.like(B.into());
        assert!(a.next_like().is_some());
        a.invalidate_like_checks();
        assert!(a.liked(B));
        a.confirm_like(B.into(), true);
        a.invalidate_like_checks();
        assert!(a.liked(B));
        a.online.edits[0].acknowledged = Some(Instant::now() - Duration::from_secs(30));
        a.invalidate_like_checks();
        assert!(!a.liked(B));
        assert_eq!(a.web.likes.total, 1);
    }

    #[test]
    fn partial_page_preserves_unknown_checks_and_avoids_duplicate_rows() {
        let mut a = setup();
        a.web.likes.positions = vec![0, MISSING, MISSING];
        a.web.likes.total = 3;
        a.web.likes.more = true;
        let mut check = vec![A.into(), C.into(), C.into()];
        a.filter_like_checks(&mut check);
        assert_eq!(check, [C]);
        a.like(B.into());
        assert_eq!(a.web.like_overlay.raw_offset(2), 1);
        a.web.undo_like_overlay();
        a.web.likes.items.push(a.player.item.clone());
        a.web.likes.fetched += 1;
        a.web.likes.positions[1] = 1;
        a.merge_like_page();
        assert_eq!(a.web.likes.positions, [0, 1, MISSING]);
        assert_eq!(a.web.likes.items.len(), 2);
        let mut check = vec![A.into(), B.into(), C.into()];
        a.filter_like_checks(&mut check);
        assert!(check.is_empty());
    }
}
