use crate::langue::tr;
use crate::{
    app::App,
    catalog::{Read, View},
    panels::Pane,
    remote::{Answer, Job},
};
#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Action;
    #[test]
    fn preview_search_preserves_playlist_and_scroll() {
        let mut a = App::new(false);
        a.act(Action::Demo, 0, None);
        a.fit(1480, 870);
        a.page.jump(177);
        a.act(Action::Global, 0, None);
        a.edit("Mira");
        a.submit();
        a.online_tick();
        assert_eq!(a.popup_count(870), 1);
        assert_eq!(a.page.pos, 177);
        assert_eq!(a.view, View::Likes);
        a.step_popup(870, true);
        assert_eq!(a.online.selected, Some(0));
        a.act(Action::SuggestPlay(0), 0, None);
        assert_eq!(a.player.item.name, "Au large");
        assert_eq!(a.page.pos, 177);
        assert!(!a.online.focus);
        a.act(Action::Global, 0, None);
        a.act(Action::ShowResults, 0, None);
        assert_eq!(a.view, View::Results);
        assert_eq!(a.row_count(), 1);
        a.clear_global();
        assert_eq!(a.view, View::Likes);
    }

    #[test]
    fn filter_focus_animates_both_ways() {
        let mut a = App::new(false);
        a.act(Action::Demo, 0, None);
        a.act(Action::Search, 0, None);
        assert!(a.caret_visible && a.advance_filter());
        assert!((0.01..0.99).contains(&a.filter_progress));
        for _ in 0..15 {
            a.advance_filter();
        }
        assert_eq!(a.filter_progress, 1.);
        a.edit("Mira");
        assert_eq!(a.row_count(), 1);
        a.act(Action::Clear, 0, None);
        for _ in 0..15 {
            a.advance_filter();
        }
        assert_eq!(a.filter_progress, 0.);
    }
    #[test]
    fn confirmed_likes_and_first_cover() {
        let mut a = App::new(false);
        a.act(Action::Demo, 0, None);
        let list = &mut a.web.lists.items[0];
        list.cover = "https://unsupported.invalid/playlist".into();
        let id = list.uri.clone();
        let track = "spotify:track:example";
        for reply in [
            Answer::Cover(id, "first".into()),
            Answer::Liked(track.into(), true),
            Answer::Liked(track.into(), false),
        ] {
            let (tx, rx) = std::sync::mpsc::channel();
            a.web.answer = Some(rx);
            let before = a.liked(track);
            let is_like = matches!(reply, Answer::Liked(..));
            tx.send(reply).unwrap();
            assert!(a.online_tick());
            assert_eq!(a.liked(track), before ^ is_like);
            assert_eq!(a.web.lists.items[0].cover, "first");
        }
    }
}
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};
#[path = "like_ui.rs"]
mod like_ui;
pub(crate) use like_ui::LikeOverlay;
#[derive(Default)]
pub struct Online {
    pub failed_page: [bool; 5],
    pub tab: u8,
    pub detail_loading: bool,
    pub detail_scroll: Option<i32>,
    pub detail_error: String,
    pub detail_next: Option<String>,
    detail_request: Option<String>,
    pub selected: Option<usize>,
    pub error: String,
    pub text: String,
    pub focus: bool,
    pub waiting: bool,
    pub(crate) due: Option<Instant>,
    known: HashMap<String, bool>,
    checked: HashSet<String>,
    covers: HashMap<String, Instant>,
    edits: Vec<like_ui::LikeEdit>,
    next: Option<Instant>,
    inflight: Option<String>,
    silent: bool,
}
impl App {
    pub fn popup_count(&self, h: i32) -> usize {
        if !self.online.focus || self.online.text.trim().is_empty() || self.online.waiting {
            return 0;
        }
        self.web.results.items.len().min(if h < 640 {
            3
        } else if h < 710 {
            4
        } else {
            5
        })
    }
    pub fn step_popup(&mut self, h: i32, forward: bool) {
        let n = self.popup_count(h);
        if n > 0 {
            self.online.selected = Some(match (self.online.selected, forward) {
                (Some(i), true) => (i + 1) % n,
                (Some(i), false) => (i + n - 1) % n,
                (None, true) => 0,
                (None, false) => n - 1,
            });
        }
    }
    pub fn reset_caret(&mut self) {
        self.caret_visible = true;
        self.caret_start = Instant::now();
    }
    pub fn advance_filter(&mut self) -> bool {
        let target = if self.searching || !self.query.is_empty() {
            1.0
        } else {
            0.0
        };
        if self.filter_progress == target {
            return false;
        }
        self.filter_progress += (target - self.filter_progress) * 0.32;
        if (target - self.filter_progress).abs() < 0.018 {
            self.filter_progress = target;
        }
        true
    }
    pub fn show_pane(&mut self, pane: Pane) {
        self.lyrics_large = false;
        self.lyrics_direct = false;
        self.panel = true;
        self.pane = pane;
        self.jam_open = pane == Pane::Connect;
        if self.jam_open {
            self.refresh_devices();
        }
        self.now_scroll.jump(0);
        self.notice.clear();
    }
    pub fn edit(&mut self, input: &str) {
        self.reset_caret();
        let global = self.online.focus;
        let field = if global {
            &mut self.online.text
        } else {
            &mut self.query
        };
        if std::mem::take(&mut self.select_all) {
            field.clear();
        }
        for ch in input.chars() {
            if ch == '\u{8}' {
                field.pop();
            } else if !ch.is_control() && field.chars().count() < 100 {
                field.push(ch);
            }
        }
        if global {
            if self.online.text.trim().is_empty() {
                self.clear_global();
                self.online.focus = true;
                return;
            }
            if !self.demo && !self.web.connected {
                self.go(View::Login);
                return;
            }
            self.online.selected = None;
            self.online.error.clear();
            self.web.results = Default::default();
            self.online.tab = 0;
            self.online.failed_page = [false; 5];
            self.online.due = Some(Instant::now() + Duration::from_millis(350));
            self.online.waiting = true;
        }
        if !global || self.view == View::Results {
            self.reset_scroll();
        }
    }
    pub fn clear_global(&mut self) {
        self.web.cancel_read(|scope| scope != Read::Detail);
        self.online.selected = None;
        self.online.error.clear();
        self.online.text.clear();
        self.online.focus = false;
        self.online.due = None;
        self.online.waiting = false;
        if self.view == View::Results {
            if let Some(location) = self.previous.pop() {
                self.return_to(location);
            } else {
                self.navigate(View::Likes);
            }
        }
    }
    pub fn submit(&mut self) {
        if !self.online.text.trim().is_empty() {
            self.online.error.clear();
            self.online.due = Some(Instant::now());
            self.online.waiting = true;
        }
    }
    pub(crate) fn prune_reads(&mut self, navigating: bool) {
        let visible = self.view == View::Results || self.online.focus;
        let pending = self.online.due.is_some();
        if pending {
            self.online.waiting = visible;
        }
        let tab = self.online.tab.max(1);
        let cancelled = self.web.cancel_read(|scope| match scope {
            Read::Detail => navigating,
            Read::Search => !visible || pending,
            Read::Page(k) => self.view != View::Results || k != tab || pending,
        });
        match cancelled {
            Some(Read::Detail) => self.online.detail_request = None,
            Some(Read::Search) if !visible && !pending => {
                // Reprendre uniquement si l'utilisateur rouvre cette recherche.
                self.online.due = Some(Instant::now());
                self.online.waiting = false;
            }
            _ => {}
        }
    }
    pub fn online_tick(&mut self) -> bool {
        self.prune_reads(false);
        let mut dirty = false;
        let reply = self.web.answer.as_ref().and_then(|rx| match rx.try_recv() {
            Ok(answer) => Some(answer),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                Some(Answer::Error(tr("Service Spotify indisponible.").into()))
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
        });
        if let Some(reply) = reply {
            self.web.finish_remote();
            dirty = true;
            let silent = std::mem::take(&mut self.online.silent);
            let detail_request = self.online.detail_request.take();
            match reply {
                Answer::Detail(uri, data) => {
                    if self.is_current_detail(&uri) {
                        self.web.entity = data.entity;
                        self.web.detail = data.tracks;
                        self.web.detail.positions.clear();
                        self.web.releases = data.releases;
                        self.web.credits = data.credits;
                        if let Some(pos) = self.online.detail_scroll.take() {
                            self.page.pos = pos;
                            self.page.target = pos;
                        }
                        self.online.detail_loading = false;
                    }
                }
                Answer::Error(msg) if detail_request.is_some() => {
                    if detail_request
                        .as_deref()
                        .is_some_and(|uri| self.is_current_detail(uri))
                    {
                        self.online.detail_loading = false;
                        self.online.detail_error = msg;
                    }
                }
                Answer::Next(text, k, offset, result) => {
                    let idx = k as usize;
                    if self.online.text == text
                        && self.online.due.is_none()
                        && self.web.results.cursors[idx] == Some(offset)
                    {
                        match result {
                            Ok((items, next)) => self.web.results.extend_search(k, items, next),
                            Err(msg) => {
                                self.online.failed_page[idx] = true;
                                self.tell(&msg);
                            }
                        }
                    }
                }
                Answer::Search(text, offset, page) => {
                    if self.online.text == text && self.online.due.is_none() {
                        if offset == 0 {
                            self.online.failed_page = [false; 5];
                            self.web.results = *page;
                        } else if offset == self.web.results.fetched {
                            self.web.results.append(*page);
                        }
                        self.web.results.positions.clear();
                        if self.web.results.fetched >= 1000 {
                            self.web.results.more = false;
                        }
                        self.online.waiting = false;
                    }
                }
                Answer::Cover(uri, url) => {
                    if let Some(list) =
                        self.web.lists.items.iter_mut().find(|t| {
                            t.uri == uri && !url.is_empty() && self.library.failed(&t.cover)
                        })
                    {
                        list.cover = url;
                    }
                }
                Answer::Checked(values) => self.accept_like_checks(values),
                Answer::Liked(uri, yes) => self.confirm_like(uri, yes),
                Answer::Error(msg) if self.online.inflight.is_some() => self.reject_like(&msg),
                Answer::Error(_) if silent => {}
                Answer::Error(msg) => {
                    if self.online.waiting && self.online.due.is_none() {
                        self.online.error = msg.clone();
                        self.online.waiting = false;
                        self.web.results.more = false;
                    }
                    if self.online.due.is_none() {
                        self.tell(&msg);
                    }
                }
            }
        }
        if self.web.answer.is_some() || self.web.pending == Some(View::Login) {
            return dirty;
        }
        if (self.view == View::Results || self.online.focus)
            && self.online.due.is_some_and(|t| Instant::now() >= t)
        {
            self.online.due = None;
            if self.demo {
                let q = self.online.text.to_lowercase();
                let c = &mut self.web.results;
                c.items = self
                    .web
                    .likes
                    .items
                    .iter()
                    .filter(|v| {
                        format!("{} {} {}", v.name, v.artist, v.album)
                            .to_lowercase()
                            .contains(&q)
                    })
                    .cloned()
                    .collect();
                c.total = c.items.len();
                c.fetched = c.total;
                self.online.waiting = false;
            } else {
                self.web.remote(Job::Search(self.online.text.clone(), 0));
            }
            return true;
        }
        if self.demo || !self.web.connected {
            return dirty;
        }
        if let Some(uri) = self.online.detail_next.take() {
            self.online.detail_request = Some(uri.clone());
            self.web.remote(Job::Detail(uri));
            return dirty;
        }
        if let Some(job) = self.next_like() {
            self.web.remote(job);
            if self.web.answer.is_none() {
                self.reject_like(tr("Service Spotify indisponible."));
                return true;
            }
            return dirty;
        }
        if self.web.pending.is_some() {
            return dirty;
        }
        if self.online.next.is_some_and(|t| t > Instant::now()) {
            return dirty;
        }
        self.online.next = Some(Instant::now() + Duration::from_millis(350));
        let c = &self.web.results;
        let k = self.online.tab.max(1);
        if self.view == View::Results
            && !self.online.waiting
            && !self.online.failed_page[k as usize]
            && self.offset + self.rows + 8 >= crate::results::count(self)
        {
            if let Some(offset) = c.cursors[k as usize] {
                self.web
                    .remote(Job::Next(self.online.text.clone(), k, offset));
                return dirty;
            }
        }
        let mut check = vec![self.player.item.uri.clone()];
        if self.online.focus {
            check.extend(self.web.results.items.iter().take(5).map(|t| t.uri.clone()));
        }
        if matches!(
            self.view,
            View::Results | View::Playlist(_) | View::Artist | View::Album
        ) {
            check.extend(
                self.visible(0)
                    .into_iter()
                    .filter_map(|i| self.items().get(i).map(|t| t.uri.clone())),
            );
        }
        self.filter_like_checks(&mut check);
        if !check.is_empty() {
            self.online.silent = true;
            self.web.remote(Job::Check(check));
            return dirty;
        }
        let selected = if let View::Playlist(i) = self.view {
            Some(i)
        } else {
            None
        };
        let indices = selected.into_iter().chain(
            (self.list_offset.saturating_sub(1)..self.list_offset + 20)
                .map(|i| self.order.index(i)),
        );
        for i in indices {
            let Some(list) = self.web.lists.items.get(i) else {
                continue;
            };
            if crate::blends::is(&list.uri) || !self.library.failed(&list.cover) {
                continue;
            }
            if self.web.selected == Some(i) {
                if let Some(first) = self
                    .web
                    .tracks
                    .positions
                    .first()
                    .and_then(|&idx| self.web.tracks.items.get(idx))
                {
                    if !first.cover.is_empty()
                        && first.cover != list.cover
                        && !self.library.failed(&first.cover)
                    {
                        self.web.lists.items[i].cover = first.cover.clone();
                        return true;
                    }
                }
            }
            if self
                .online
                .covers
                .get(&list.uri)
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(180))
            {
                self.online.covers.insert(list.uri.clone(), Instant::now());
                self.online.silent = true;
                self.web.remote(Job::Cover(list.uri.clone()));
                break;
            }
        }
        dirty
    }
}
