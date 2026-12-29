//! Menu commun au clic droit et au bouton de fin de ligne.
use crate::langue::tr;
use crate::{
    app::{Action, App},
    icons as g,
    layout::{FOOT, TOP},
    player::{spotify_uri, Item},
    ui::{Canvas, ACCENT, DIM, TEXT},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Row(usize),
    Search(usize),
    Queued(usize),
    Recent(usize),
    Current,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Playlist,
    Queue,
    Like,
    Jam,
    Sleep,
    Artist,
    Album,
    Pin,
    Copy,
    Spotify,
}

pub struct Menu {
    pub queued: Option<usize>,
    pub item: Item,
    pub x: i32,
    pub y: i32,
    pub sub: Option<Choice>,
    pub offset: usize,
    pub targets: Vec<(String, String)>,
}

pub const PAGE: usize = 6;
const PAD: i32 = 6;
const ROW: i32 = 34;
const GAP: i32 = 13;
const MAIN_HEIGHT: i32 = 10 * ROW + 2 * (PAD + GAP);

// Conserver la barre de lecture libre pour les rafraîchissements des ondes.
fn bounds(x: i32, y: i32, width: i32, height: i32) -> [i32; 4] {
    let w = 292.min(width - 2 * PAD);
    let h = MAIN_HEIGHT;
    let right = width - PAD;
    let bottom = height - FOOT - PAD;
    let left = if x + w <= right { x } else { x - w };
    let top = if y + h <= bottom { y } else { y - h };
    [
        left.clamp(PAD, (right - w).max(PAD)),
        top.clamp(TOP + PAD, (bottom - h).max(TOP + PAD)),
        w,
        h,
    ]
}

impl Canvas {
    fn timer_status(&self, a: &App, right: i32, y: i32) {
        if let Some(deadline) = a.sleep_until {
            let minutes = deadline
                .saturating_duration_since(std::time::Instant::now())
                .as_millis()
                .div_ceil(60_000);
            self.text(
                right - 58,
                y,
                58,
                ROW,
                &trf!("{n} min", n = minutes),
                13,
                600,
                ACCENT,
                crate::platform::sys::Graphics::Gdi::DT_RIGHT,
            );
        }
    }

    fn track_menu_base(&mut self, x: i32, y: i32, w: i32, h: i32) {
        self.zone(0, 0, self.w, self.h, Action::DismissTrackMenu);
        // Fond opaque même au-dessus d’une pochette lumineuse en mode Glass.
        self.fill(x, y, w, h, 10, 0x454545);
        self.fill(x + 1, y + 1, w - 2, h - 2, 9, 0x222222);
    }

    fn track_menu_row(&mut self, x: i32, top: i32, w: i32, h: i32, action: Action) {
        if self.hover == Some(action) {
            self.fill(x + PAD, top, w - 2 * PAD, h, 5, 0x393939);
        }
        self.zone(x + PAD, top, w - 2 * PAD, h, action);
    }

    fn track_submenu(&mut self, a: &App, menu: &Menu, x: i32, y: i32, w: i32, sleep: bool) {
        const HEAD: i32 = 48;
        const LIST_ROW: i32 = 46;
        let n = menu.targets.len();
        let paged = n > PAGE;
        let body = if sleep {
            7 * ROW
        } else if n == 0 {
            LIST_ROW
        } else if paged {
            PAGE as i32 * LIST_ROW + 40
        } else {
            n as i32 * LIST_ROW
        };
        self.track_menu_base(x, y, w, HEAD + body + PAD);
        self.track_menu_row(x, y + PAD, w, ROW, Action::TrackMenuBack);
        self.glyph(x + 24, y + PAD + ROW / 2, g::BACK, 16, DIM);
        self.text(
            x + 44,
            y + PAD,
            w - 56,
            ROW,
            if sleep {
                tr("Minuteur de veille")
            } else {
                tr("Ajouter à la playlist")
            },
            14,
            700,
            TEXT,
            0,
        );
        self.fill(x + 14, y + HEAD - 4, w - 28, 1, 0, 0x373737);
        let start = y + HEAD;
        if sleep {
            self.timer_status(a, x + w - 16, y + PAD);
            for (i, (minutes, label)) in [
                (5, tr("5 minutes")),
                (10, tr("10 minutes")),
                (15, tr("15 minutes")),
                (30, tr("30 minutes")),
                (45, tr("45 minutes")),
                (60, tr("1 heure")),
                (0, tr("Annuler le minuteur")),
            ]
            .into_iter()
            .enumerate()
            {
                let top = start + i as i32 * ROW;
                let active = minutes != 0 || a.sleep_until.is_some();
                if active {
                    self.track_menu_row(x, top, w, ROW, Action::SleepMinutes(minutes));
                }
                self.glyph(
                    x + 24,
                    top + ROW / 2,
                    if minutes == 0 { g::CLOSE } else { g::CLOCK },
                    16,
                    if active { DIM } else { 0x909090 },
                );
                self.text(
                    x + 44,
                    top,
                    w - 56,
                    ROW,
                    label,
                    14,
                    500,
                    if active { TEXT } else { 0x909090 },
                    0,
                );
            }
            return;
        }
        if n == 0 {
            let label = if !a.web.connected {
                tr("Connecte ta bibliothèque Spotify.")
            } else {
                tr("Aucune playlist disponible.")
            };
            self.label(x + 16, start, w - 32, LIST_ROW, label);
            return;
        }
        for (row, (index, (uri, name))) in menu
            .targets
            .iter()
            .enumerate()
            .skip(menu.offset)
            .take(PAGE)
            .enumerate()
        {
            let top = start + row as i32 * LIST_ROW;
            self.track_menu_row(x, top, w, LIST_ROW, Action::AddTrackTo(index));
            let playlist = a.web.lists.items.iter().find(|p| &p.uri == uri);
            self.cover(
                a,
                x + 14,
                top + 7,
                32,
                playlist.map_or("", |p| p.cover.as_str()),
                index,
            );
            let owner = playlist.map_or("", |p| p.artist.as_str());
            if owner.is_empty() {
                self.text(x + 56, top, w - 72, LIST_ROW, name, 14, 500, TEXT, 0);
            } else {
                self.text(x + 56, top + 3, w - 72, 22, name, 14, 500, TEXT, 0);
                self.text(x + 56, top + 24, w - 72, 18, owner, 12, 400, DIM, 0);
            }
        }
        if paged {
            let top = start + PAGE as i32 * LIST_ROW;
            self.fill(x + 14, top + 2, w - 28, 1, 0, 0x373737);
            let label = trf!(
                "{debut} – {fin} sur {total}",
                debut = menu.offset + 1,
                fin = (menu.offset + PAGE).min(n),
                total = n
            );
            self.text(
                x + 46,
                top + 5,
                w - 92,
                34,
                &label,
                13,
                500,
                DIM,
                crate::platform::sys::Graphics::Gdi::DT_CENTER,
            );
            for (next, cx, id, enabled) in [
                (false, x + 26, g::BACK, menu.offset > 0),
                (true, x + w - 26, g::FORWARD, menu.offset + PAGE < n),
            ] {
                if enabled {
                    self.track_menu_row(cx - 22, top + 6, 44, 32, Action::TrackPage(next));
                }
                self.glyph(cx, top + 22, id, 16, if enabled { TEXT } else { 0x707070 });
            }
        }
    }

    pub(crate) fn track_menu(&mut self, a: &App) {
        let Some(menu) = &a.track_menu else {
            return;
        };
        let [x, y, w, h] = bounds(menu.x, menu.y, self.w, self.h);
        if matches!(menu.sub, Some(Choice::Playlist | Choice::Sleep)) {
            self.track_submenu(a, menu, x, y, w, menu.sub == Some(Choice::Sleep));
            return;
        }
        let item = &menu.item;
        let track = item.uri.starts_with("spotify:track:") && spotify_uri(&item.uri).is_some();
        let pinned = a.pins.iter().any(|(uri, _)| uri == &item.uri);
        let liked = a.liked(&item.uri);
        // Même récupération des métadonnées manquantes que dans open_track_page.
        let mut artist = !item.artist_uri.is_empty() || (a.demo && !item.artist.is_empty());
        let mut album = !item.album_uri.is_empty() || (a.demo && !item.album.is_empty());
        if track && (!artist || !album) {
            for other in [&a.web.results, &a.web.tracks, &a.web.likes, &a.web.detail]
                .into_iter()
                .flat_map(|c| &c.items)
                .filter(|t| t.uri == item.uri)
            {
                artist |= !other.artist_uri.is_empty();
                album |= !other.album_uri.is_empty();
                if artist && album {
                    break;
                }
            }
        }
        let enabled = track && !a.demo;
        let entries = [
            (
                Choice::Playlist,
                g::ADD,
                tr("Ajouter à la playlist"),
                enabled,
            ),
            (
                Choice::Queue,
                g::QUEUE,
                tr("Ajouter à la file d’attente"),
                enabled && !a.connect.transferring,
            ),
            (
                Choice::Like,
                if liked { g::TICK } else { g::PLUS },
                if liked {
                    tr("Retirer des Titres likés")
                } else {
                    tr("Ajouter aux Titres likés")
                },
                enabled,
            ),
            (
                Choice::Pin,
                if pinned { g::PINNED } else { g::PIN },
                if pinned {
                    crate::os!(tr("Désépingler de ce PC"), tr("Désépingler de ce Mac"))
                } else {
                    crate::os!(tr("Épingler sur ce PC"), tr("Épingler sur ce Mac"))
                },
                enabled,
            ),
            (
                Choice::Jam,
                g::FRIENDS,
                tr("Ouvrir Connect et Jam"),
                !a.demo,
            ),
            (Choice::Sleep, g::CLOCK, tr("Minuteur de veille"), !a.demo),
            (Choice::Artist, g::PERSON, tr("Accéder à l’artiste"), artist),
            (Choice::Album, g::DISC, tr("Accéder à l’album"), album),
            (Choice::Copy, g::LINK, tr("Copier le lien du titre"), track),
            (
                Choice::Spotify,
                g::SPOTIFY,
                tr("Ouvrir dans Spotify"),
                track,
            ),
        ];
        self.track_menu_base(x, y, w, h);
        let mut top = y + PAD;
        for (choice, icon, label, active) in entries {
            if matches!(choice, Choice::Artist | Choice::Copy) {
                self.fill(x + 14, top + GAP / 2, w - 28, 1, 0, 0x373737);
                top += GAP;
            }
            let (action, icon, label, active) = match (choice, menu.queued) {
                (Choice::Queue, Some(i)) => (
                    Action::RemoveQueued(i),
                    g::CLOSE,
                    tr("Supprimer de la file d’attente"),
                    a.can_edit_queue()
                        && a.player.queue.get(i).is_some_and(|row| row.uri == item.uri),
                ),
                _ => (Action::TrackChoice(choice), icon, label, active),
            };
            let hot = active && self.hover == Some(action);
            if active {
                self.track_menu_row(x, top, w, ROW, action);
            }
            let ink = if !active {
                0x909090
            } else if (choice == Choice::Like && liked) || (choice == Choice::Pin && pinned) {
                ACCENT
            } else if hot {
                TEXT
            } else {
                DIM
            };
            self.glyph(x + 24, top + ROW / 2, icon, 17, ink);
            self.text(
                x + 44,
                top,
                w - 60,
                ROW,
                label,
                14,
                500,
                if active { TEXT } else { ink },
                0,
            );
            if choice == Choice::Spotify && active {
                self.glyph(x + w - 24, top + ROW / 2, g::OPEN, 14, ink);
            }
            if choice == Choice::Sleep {
                self.timer_status(a, x + w - 40, top);
            }
            if matches!(choice, Choice::Sleep | Choice::Playlist) {
                self.glyph(x + w - 24, top + ROW / 2, g::FORWARD, 14, ink);
            }
            top += ROW;
        }
        debug_assert_eq!(top + PAD, y + h);
    }
}

#[test]
fn menu_hits_follow_pages_and_block_background() {
    let mut a = App::new(false);
    a.demo = false;
    a.track_menu = Some(Menu {
        queued: None,
        x: 845,
        y: 560,
        item: Item {
            uri: "spotify:track:0123456789012345678901".into(),
            ..Item::default()
        },
        sub: None,
        offset: 0,
        targets: (0..7)
            .map(|i| (format!("playlist-{i}"), format!("Playlist {i}")))
            .collect(),
    });
    let image = crate::render::Surface::new(850, 570, |p| p.fill(0)).unwrap();
    let mut c = Canvas {
        dc: image.dc,
        w: 850,
        h: 570,
        scale: 1.,
        hover: None,
        hits: vec![],
    };
    let action_at = |c: &Canvas, x, y| c.hits.iter().rev().find(|h| h.hit(x, y)).map(|h| h.action);
    let [x, y, _, _] = bounds(845, 560, c.w, c.h);
    c.zone(0, 0, c.w, c.h, Action::Play);
    c.track_menu(&a);
    assert_eq!(action_at(&c, 2, 2), Some(Action::DismissTrackMenu));
    assert_eq!(
        action_at(&c, x + 50, y + PAD + ROW + 1),
        Some(Action::TrackChoice(Choice::Queue))
    );
    assert_eq!(
        action_at(&c, x + 50, y + PAD + 6 * ROW + 1),
        Some(Action::DismissTrackMenu)
    );
    let menu = a.track_menu.as_mut().unwrap();
    menu.sub = Some(Choice::Playlist);
    menu.offset = PAGE;
    c.hits.clear();
    c.track_menu(&a);
    assert_eq!(action_at(&c, x + 50, y + 60), Some(Action::AddTrackTo(6)));
    assert!(c.hits.iter().any(|h| h.action == Action::TrackPage(false)));
    assert!(!c.hits.iter().any(|h| h.action == Action::TrackPage(true)));
    a.track_menu.as_mut().unwrap().sub = Some(Choice::Sleep);
    a.sleep_until = None;
    c.hits.clear();
    c.track_menu(&a);
    assert!(c.hits.iter().any(|h| h.action == Action::SleepMinutes(5)));
    assert!(!c.hits.iter().any(|h| h.action == Action::SleepMinutes(0)));
    a.sleep_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(60));
    c.hits.clear();
    c.track_menu(&a);
    assert!(c.hits.iter().any(|h| h.action == Action::SleepMinutes(0)));
}

#[test]
fn menu_stays_inside_panes_even_from_the_footer() {
    for (width, height) in [(850, 570), (1400, 890), (1920, 1080)] {
        for x in [0, width / 2, width] {
            for y in [0, height / 2, height] {
                let [left, top, w, h] = bounds(x, y, width, height);
                assert!(left >= PAD && left + w <= width - PAD);
                assert!(top >= TOP + PAD && top + h <= height - FOOT - PAD);
            }
        }
    }
}
