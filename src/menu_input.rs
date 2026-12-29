use crate::langue::tr;
use crate::platform::sys::Foundation::HWND;
use crate::{
    app::{Action, App},
    catalog::{Edit, View},
    player::Item,
    tips,
    track_menu::{Choice, Menu, Source, PAGE},
    Window,
};
use std::time::{Duration, Instant};
impl App {
    pub(crate) fn menu_track(&self, action: Action) -> Option<Item> {
        use Action::*;
        let source = match action {
            TrackDots(src) => src,
            Launch(i) | Remove(i) | Like(i) | OpenArtist(i) | OpenAlbum(i) => Source::Row(i),
            SuggestLike(i) | SuggestArtist(i) | SuggestAlbum(i) | SuggestPlay(i) => {
                Source::Search(i)
            }
            PlayRecent(i) => Source::Recent(i),
            PlayQueued(i) | RemoveQueued(i) => Source::Queued(i),
            OpenItem | CurrentAlbum | CurrentArtist | LikeCurrent | Portrait | Play => {
                Source::Current
            }
            _ => return None,
        };
        let t = match source {
            Source::Row(_) if self.view == View::Lists => return None,
            Source::Row(i) if self.favorites => {
                let (uri, name) = self.pins.get(i)?;
                Item {
                    uri: uri.clone(),
                    name: name.clone(),
                    ..Default::default()
                }
            }
            Source::Row(i) if self.view == View::Results => self.web.results.items.get(i)?.clone(),
            Source::Row(i) => self.items().get(i)?.clone(),
            Source::Search(i) => self.web.results.items.get(i)?.clone(),
            Source::Recent(i) => self.player.history.get(i)?.clone(),
            Source::Queued(i) => self.player.queue.get(i)?.clone(),
            Source::Current => self.player.item.clone(),
        };
        (!t.name.is_empty() || t.uri.starts_with("spotify:track:")).then_some(t)
    }
}
impl Window {
    pub(crate) unsafe fn open_track_menu(&mut self, hwnd: HWND, action: Action, x: i32, y: i32) {
        let Some(item) = self.app.menu_track(action) else {
            return;
        };
        self.app.profile_menu = false;
        self.app.hot_handle = None;
        self.app.track_menu = Some(Menu {
            queued: match action {
                Action::PlayQueued(i)
                | Action::RemoveQueued(i)
                | Action::TrackDots(Source::Queued(i)) => Some(i),
                _ => None,
            },
            item,
            x,
            y,
            sub: None,
            offset: 0,
            targets: Vec::new(),
        });
        self.hover = None;
        tips::reset();
        self.repaint(hwnd);
    }
    pub(crate) unsafe fn menu_input(&mut self, hwnd: HWND, action: Action) {
        use Action::*;
        let Some(mut m) = self.app.track_menu.take() else {
            return;
        };
        match action {
            TrackChoice(choice @ (Choice::Playlist | Choice::Sleep)) => {
                if choice == Choice::Playlist {
                    m.targets = self
                        .app
                        .web
                        .lists
                        .items
                        .iter()
                        .filter(|v| self.app.web.playlist_target(v))
                        .map(|v| (v.uri.clone(), v.name.clone()))
                        .collect();
                }
                m.sub = Some(choice);
                m.offset = 0;
                self.app.track_menu = Some(m);
            }
            RemoveQueued(i) if m.queued == Some(i) && m.sub.is_none() => {
                if self
                    .app
                    .player
                    .queue
                    .get(i)
                    .is_some_and(|row| row.uri == m.item.uri)
                    && self.app.can_edit_queue()
                {
                    self.app.remove_queued(i);
                } else {
                    self.app
                        .tell(tr("La file a changé. Sélectionne à nouveau le titre."));
                }
            }
            TrackMenuBack => {
                m.sub = None;
                self.app.track_menu = Some(m);
            }
            TrackPage(next) => {
                if next && m.offset + PAGE < m.targets.len() {
                    m.offset += PAGE;
                } else if !next {
                    m.offset = m.offset.saturating_sub(PAGE);
                }
                self.app.track_menu = Some(m);
            }
            SleepMinutes(n) if m.sub == Some(Choice::Sleep) => {
                self.app.sleep_until =
                    (n > 0).then(|| Instant::now() + Duration::from_secs(n as u64 * 60));
                if n == 0 {
                    self.app.tell(tr("Minuteur annulé."));
                } else {
                    self.app.tell(&trf!("Pause dans {n} min.", n = n));
                }
            }
            AddTrackTo(i) if m.sub == Some(Choice::Playlist) && !self.app.demo => {
                if let Some((uri, _)) = m.targets.get(i) {
                    if let Err(e) = self
                        .app
                        .web
                        .edit_lists(m.item, vec![Edit::Add(uri.clone())])
                    {
                        self.app.tell(&e);
                    }
                }
            }
            TrackChoice(c) if m.sub.is_none() => {
                if matches!(c, Choice::Artist | Choice::Album | Choice::Jam) {
                    self.app.online.focus = false;
                }
                self.app.track_action(c, m.item, hwnd);
            }
            _ => {}
        }
        tips::reset();
        self.hover = None;
        self.repaint(hwnd)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn same_track_for_row_and_dots_after_reorder() {
        let mut a = App::new(false);
        a.view = View::Queue;
        a.player.queue = vec![
            Item {
                name: "A".into(),
                ..Default::default()
            },
            Item {
                name: "B".into(),
                ..Default::default()
            },
        ];
        let t = a.menu_track(Action::Launch(1)).unwrap();
        assert_eq!(
            a.menu_track(Action::TrackDots(Source::Row(1)))
                .unwrap()
                .name,
            t.name
        );
        a.player.queue.reverse();
        assert_eq!(t.name, "B");
        assert_eq!(a.menu_track(Action::PlayQueued(1)).unwrap().name, "A");
        assert!(a.menu_track(Action::Launch(9)).is_none());
    }
}
