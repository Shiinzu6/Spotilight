//! Panneaux de droite. L'en-tête reste en place pendant le défilement.
use crate::langue::tr;
use crate::platform::sys::Graphics::Gdi::DT_CENTER;
use crate::{
    app::{Action, App},
    icons as g,
    layout::{Handle, FOOT, TOP},
    now,
    player::{Item, Player},
    render,
    ui::{Canvas, ACCENT, CARD, DIM, HOVER, TEXT},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    Lyrics,
    Now,
    Queue,
    History,
    Connect,
}

const HEADER: i32 = 64;
const ROW: i32 = 64;
const SECTION: i32 = 48;
const ART: i32 = 48;
const CONNECT_CARD: u32 = 0x202020;

// Soloist peut donner l’URI à la place du nom si les métadonnées manquent.
fn display_name(value: &str) -> Option<&str> {
    let text = value.trim();
    (!text.is_empty() && !text.contains("spotify:") && !text.contains("open.spotify.com/"))
        .then_some(text)
}

fn queue_label(context: &str, count: usize, history: bool) -> String {
    let one = crate::langue::singulier(count);
    if history {
        if one {
            trf!("{n} titre écouté", n = count)
        } else {
            trf!("{n} titres écoutés", n = count)
        }
    } else if let Some(name) = display_name(context) {
        name.to_owned()
    } else if one {
        trf!("{n} titre à suivre", n = count)
    } else {
        trf!("{n} titres à suivre", n = count)
    }
}

// Coordonnées de la première pochette par rapport au haut du volet.
fn first_cover(pane: Pane, player: &Player) -> i32 {
    match pane {
        Pane::History => 112,
        Pane::Queue if player.item.name.is_empty() => 120,
        _ => 242,
    }
}

fn list_height(pane: Pane, p: &Player) -> i32 {
    let rows = if pane == Pane::History {
        p.history.len()
    } else {
        p.queue.len()
    };
    first_cover(pane, p) + ROW * rows.max(1) as i32 + section_gap(pane, p)
}

fn section_gap(pane: Pane, p: &Player) -> i32 {
    if pane == Pane::Queue && p.manual_count > 0 && p.manual_count < p.queue.len() {
        SECTION
    } else {
        0
    }
}

fn display_index(pane: Option<Pane>, p: &Player, row: usize) -> usize {
    if pane == Some(Pane::Queue) && p.queue_order.len() == p.queue.len() {
        p.queue_order.get(row).copied().unwrap_or(row)
    } else {
        row
    }
}

fn visible_list(
    pane: Pane,
    p: &Player,
    scroll: i32,
    height: i32,
    count: usize,
) -> std::ops::Range<usize> {
    let first = first_cover(pane, p);
    let above = visible_rows(first, scroll, height, count);
    let gap = section_gap(pane, p);
    if gap == 0 {
        return above;
    }
    let below = visible_rows(first + gap, scroll, height, count);
    let boundary = |a: usize, b: usize| a.min(p.manual_count) + b.saturating_sub(p.manual_count);
    boundary(above.start, below.start)..boundary(above.end, below.end)
}

// Inclure les deux lignes partiellement visibles, marges de survol comprises.
fn visible_rows(first: i32, scroll: i32, height: i32, count: usize) -> std::ops::Range<usize> {
    let offset = scroll - first + 8;
    let start = ((offset + HEADER).max(0) / ROW) as usize;
    let end = ((offset + height + ROW - 1).max(0) / ROW) as usize;
    start.min(count)..end.max(start).min(count)
}

pub fn playback_covers<'a>(
    pane: Option<Pane>,
    p: &'a Player,
    m: &crate::layout::Motion,
) -> impl Iterator<Item = &'a str> {
    let items = if pane == Some(Pane::History) {
        &p.history
    } else {
        &p.queue
    };
    let visible = match pane {
        Some(Pane::Now) => 0..items.len().min(3),
        Some(kind @ (Pane::Queue | Pane::History)) => {
            visible_list(kind, p, m.pos, list_height(kind, p) - m.max, items.len())
        }
        _ => 0..0,
    };
    // Servir les lignes à l'écran avant d'anticiper le prochain coup de molette.
    let extra = if matches!(pane, Some(Pane::Queue | Pane::History)) {
        6
    } else {
        0
    };
    let reverse = m.target < m.pos;
    let before = visible.start;
    let after = visible.end;
    visible
        .chain((0..extra).filter_map(move |i| {
            if reverse {
                before.checked_sub(i + 1)
            } else {
                Some(after + i)
            }
        }))
        .filter_map(move |i| items.get(display_index(pane, p, i)))
        .map(|item| item.cover.as_str())
}

fn status_lines(message: &str, width: i32) -> Vec<String> {
    let count = ((width - 40) / 8).max(1) as usize;
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in message.split_whitespace() {
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > count {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

pub fn content_height(a: &App, width: i32, visible: i32) -> i32 {
    match a.pane {
        Pane::Lyrics => a.lyrics.height(),
        Pane::Now => now::content_height(a, width, visible),
        Pane::Queue | Pane::History => list_height(a.pane, &a.player),
        Pane::Connect => {
            let width = width - 8;
            HEADER
                + 80
                + a.connect.list.len() as i32 * ROW
                + a.connect.cast.local.len() as i32 * ROW
                + if a.connect.cast.local.is_empty() {
                    0
                } else {
                    36
                }
                + 21 * status_lines(a.connect.cast.note(), width).len() as i32
                + 21 * (status_lines(a.connect.message(), width).len()
                    + status_lines(&a.jam_info, width).len()) as i32
                + if a.connect.needs_login() { 52 } else { 0 }
                + 154
        }
    }
}

impl Canvas {
    pub fn right_panel(&mut self, a: &App, start: i32, scroll: i32) {
        if a.pane == Pane::Now {
            return self.now(a, start, scroll);
        }
        let w = self.w - start - 8;
        let h = self.h - FOOT - TOP;
        self.fill(start, TOP, w, h, 0, CARD);
        self.panel_content(a, start, scroll);
    }
    pub(crate) fn panel_content(&mut self, a: &App, start: i32, scroll: i32) {
        let w = self.w - start - 8;
        let h = self.h - FOOT - TOP;
        let scroll = scroll.clamp(0, (content_height(a, w, h) - h).max(0));
        self.clipped(start, TOP + HEADER, w, h - HEADER, |c| {
            let top = TOP - scroll;
            if a.pane == Pane::Lyrics {
                c.lyrics_body(a, start, top, w);
            } else if a.pane == Pane::Connect {
                c.connect_panel(a, start, top, w - 8);
            } else {
                c.playback_list(a, start, top, w);
            }
        });
        if scroll > 0 && !crate::glass::enabled() {
            let shade = (scroll.min(32) as u32 * 153 / 32) << 24;
            render::overlay(self.dc, self.rect(start, TOP + HEADER, w, 16), shade, 0);
        }
        if a.pane == Pane::Lyrics {
            self.lyrics_header(a, start, w);
        } else if a.pane == Pane::Connect {
            self.text(
                start + 16,
                TOP,
                w - 104,
                HEADER,
                tr("Connect"),
                16,
                700,
                TEXT,
                0,
            );
            self.icon(
                start + w - 70,
                TOP + 32,
                g::REFRESH,
                17,
                Action::RefreshDevices,
                a.connect.busy,
            );
        } else {
            self.queue_tabs(a.pane, start, w);
        }
        if self.hover == Some(Action::Panel) && a.hot_scroll == Some(Handle::Now) {
            self.fill(start + w - 48, TOP + 16, 32, 32, 16, HOVER);
        }
        let close = if a.pane == Pane::Lyrics {
            Action::BackToNow
        } else {
            Action::Panel
        };
        self.icon(start + w - 32, TOP + 32, g::CLOSE, 16, close, false);
        self.now_corners(start, w, h);
    }

    fn queue_tabs(&mut self, pane: Pane, x: i32, w: i32) {
        let (second, width) = if w < 320 {
            (tr("Récents"), 56)
        } else {
            (tr("Écoutés récemment"), 130)
        };
        for (page, label, action, dx, len) in [
            (Pane::Queue, tr("File d’attente"), Action::Queue, 20, 86),
            (Pane::History, second, Action::History, 130, width),
        ] {
            let selected = page == pane;
            let color = if selected || self.hover == Some(action) {
                TEXT
            } else {
                DIM
            };
            self.text(
                x + dx - 7,
                TOP + 12,
                len + 14,
                40,
                label,
                14,
                700,
                color,
                DT_CENTER,
            );
            if selected {
                self.fill(x + dx, TOP + 48, len, 2, 0, ACCENT);
            } else {
                self.zone(x + dx - 8, TOP + 12, len + 16, 40, action);
            }
        }
    }

    fn playback_list(&mut self, a: &App, x: i32, top: i32, w: i32) {
        let p = &a.player;
        let history = a.pane == Pane::History;
        let items = if history { &p.history } else { &p.queue };
        let first = first_cover(a.pane, p);
        let edge = TOP + HEADER;
        if history && top + 94 > edge {
            let label = queue_label(&p.context.name, items.len(), history);
            self.text(x + 16, top + 70, w - 32, 24, &label, 14, 400, DIM, 0);
        }
        if !history && top + first - 12 > edge {
            if !p.item.name.is_empty() && top + 120 - 8 + ROW > edge {
                self.text(
                    x + 16,
                    top + 80,
                    w - 32,
                    28,
                    tr("Titre en cours de lecture"),
                    16,
                    700,
                    TEXT,
                    0,
                );
                self.queue_row(a, x, top + 120, w, &p.item, Action::Play);
            }
            self.text(
                x + 16,
                top + first - 40,
                w - 32,
                28,
                if p.manual_count > 0 {
                    tr("Titres ajoutés")
                } else {
                    tr("À suivre")
                },
                16,
                700,
                TEXT,
                0,
            );
        }
        let first_y = top + first;
        let gap = section_gap(a.pane, p);
        if gap != 0 {
            let y = first_y + p.manual_count as i32 * ROW + gap - 40;
            if y + 28 > edge && y < self.h - FOOT {
                self.text(x + 16, y, w - 32, 28, tr("À suivre"), 16, 700, TEXT, 0);
            }
        }
        if items.is_empty() {
            self.label(
                x + 16,
                first_y,
                w - 32,
                28,
                if history {
                    tr("Aucune écoute récente.")
                } else {
                    tr("La file est vide.")
                },
            );
            return;
        }
        // Ne pas demander de vignettes ni créer de zones de clic hors écran.
        for row in visible_list(a.pane, p, TOP - top, self.h - FOOT - TOP, items.len()) {
            let y = first_y + row as i32 * ROW + if row >= p.manual_count { gap } else { 0 };
            let i = display_index(Some(a.pane), p, row);
            let action = if history {
                Action::PlayRecent(i)
            } else {
                Action::PlayQueued(i)
            };
            self.queue_row(a, x, y, w, &items[i], action);
        }
    }

    fn queue_row(&mut self, a: &App, x: i32, y: i32, w: i32, item: &Item, action: Action) {
        let current = action == Action::Play;
        let playable = (!a.demo || matches!(action, Action::PlayQueued(_)))
            && (current || !item.uri.is_empty());
        use crate::track_menu::Source;
        let source = match action {
            Action::PlayQueued(i) => Source::Queued(i),
            Action::PlayRecent(i) => Source::Recent(i),
            _ => Source::Current,
        };
        let dots = playable && item.uri.starts_with("spotify:track:");
        let remove = match action {
            Action::PlayQueued(i) if a.pane == Pane::Queue && playable && a.can_edit_queue() => {
                Some(Action::RemoveQueued(i))
            }
            _ => None,
        };
        let hot = playable
            && (self.hover == Some(action)
                || self.hover == Some(Action::TrackDots(source))
                || (remove.is_some() && self.hover == remove))
            && a.hot_scroll == Some(Handle::Now);
        let index = match action {
            Action::PlayQueued(i) | Action::PlayRecent(i) => i + 1,
            _ => 0,
        };
        if hot {
            self.fill(x + 8, y - 8, w - 16, ROW, 6, HOVER);
        }
        self.cover(a, x + 16, y, ART, &item.cover, index);
        if hot {
            render::overlay(
                self.dc,
                self.rect(x + 16, y, ART, ART),
                0x80000000,
                0x80000000,
            );
            let pause = current && a.player.playing();
            self.glyph(
                x + 40,
                y + 24,
                if pause { g::PAUSE } else { g::PLAY },
                18,
                TEXT,
            );
        }
        let color = if current { ACCENT } else { TEXT };
        let fallback;
        let title = match display_name(&item.name) {
            Some(name) => name,
            None if current => tr("Titre en cours"),
            None => {
                fallback = trf!("Titre {n}", n = index);
                &fallback
            }
        };
        let detail = display_name(&item.artist).or_else(|| display_name(&item.album));
        let title_y = y + if detail.is_some() { 1 } else { 12 };
        let tw = if hot && remove.is_some() {
            w - 154
        } else if hot && dots {
            w - 128
        } else {
            w - 92
        };
        self.text(x + 76, title_y, tw, 24, title, 16, 400, color, 0);
        if let Some(detail) = detail {
            self.text(x + 76, y + 25, tw, 21, detail, 14, 400, DIM, 0);
        }
        if playable {
            self.zone(x + 8, y - 8, w - 16, ROW, action);
            if hot {
                if let Some(remove) = remove {
                    let cx = x + w - 62;
                    let over = self.hover == Some(remove);
                    if over {
                        self.fill(cx - 14, y + 10, 28, 28, 14, HOVER);
                    }
                    self.glyph(cx, y + 24, g::CLOSE, 15, if over { TEXT } else { DIM });
                    self.zone(cx - 14, y + 10, 28, 28, remove);
                }
            }
            if let (Action::PlayQueued(i), Some(Action::DropQueued(j, below))) =
                (action, self.hover)
            {
                if i == j {
                    let line = if below { y + ROW - 10 } else { y - 8 };
                    self.fill(x + 13, line, w - 26, 2, 1, ACCENT);
                    self.fill(x + 10, line - 2, 6, 6, 3, ACCENT);
                }
            }
            if dots {
                self.track_dots(x + w - 30, y + 24, source, hot);
            }
        }
    }

    fn connect_panel(&mut self, a: &App, x: i32, top: i32, w: i32) {
        let mut row = top + HEADER;
        let active = a.player.active && !a.demo && a.connect.selected.is_none();
        let local = if active { ACCENT } else { TEXT };
        if active || self.hover == Some(Action::Activate) {
            self.fill(x + 8, row, w - 16, ROW, 8, CONNECT_CARD);
        }
        self.glyph(x + 32, row + 32, g::PC, 22, local);
        self.text(
            x + 56,
            row + 8,
            w - 98,
            25,
            tr("Cet ordinateur"),
            16,
            600,
            local,
            0,
        );
        self.label(
            x + 56,
            row + 32,
            w - 98,
            21,
            if a.demo {
                tr("Spotilight · Aperçu")
            } else {
                "Spotilight · Soloist"
            },
        );
        if active {
            self.glyph(x + w - 30, row + 32, g::TICK, 18, local);
        } else if !a.demo && !a.connect.transferring {
            self.zone(x + 8, row, w - 16, ROW, Action::Activate);
        }
        row += ROW + 8;
        for (i, d) in a.connect.list.iter().enumerate() {
            let action = Action::Transfer(i);
            let enabled = !a.demo
                && !a.connect.busy
                && !d.blocked
                && (!d.active || a.connect.selected.is_none());
            let fg = if d.blocked {
                DIM
            } else if d.active {
                ACCENT
            } else {
                TEXT
            };
            if d.active || enabled && self.hover == Some(action) {
                self.fill(x + 8, row, w - 16, ROW, 8, CONNECT_CARD);
            }
            let icon = match d.kind.as_str() {
                "computer" | "tv" | "gameconsole" => g::PC,
                "smartphone" | "tablet" => g::DEVICES,
                _ => g::SPEAKER,
            };
            self.glyph(x + 32, row + 32, icon, 21, fg);
            self.text(x + 56, row + 8, w - 96, 25, &d.name, 15, 600, fg, 0);
            let cast = a.connect.cast.paired.get(i).and_then(Option::as_ref);
            self.label(
                x + 56,
                row + 32,
                w - 92,
                21,
                if d.blocked {
                    d.label()
                } else {
                    cast.map_or(d.label(), |c| c.label())
                },
            );
            if d.active {
                self.glyph(x + w - 30, row + 32, g::TICK, 18, fg);
            }
            if enabled {
                self.zone(x + 8, row, w - 16, ROW, action);
            }
            row += ROW;
        }
        for line in status_lines(a.connect.message(), w) {
            self.label(x + 20, row, w - 40, 21, &line);
            row += 21;
        }
        if a.connect.needs_login() {
            if a.web.pending == Some(crate::catalog::View::Login) {
                self.label(x + 20, row + 6, w - 40, 34, tr("Autorisation en cours…"));
            } else {
                self.button(
                    x + 20,
                    row + 6,
                    w - 40,
                    tr("Autoriser Connect"),
                    if a.web.connected {
                        Action::Reconnect
                    } else {
                        Action::Go(crate::catalog::View::Login)
                    },
                    true,
                );
            }
            row += 52;
        }
        let cast = &a.connect.cast;
        if !cast.local.is_empty() {
            self.text(
                x + 20,
                row,
                w - 40,
                36,
                tr("Sur ce réseau"),
                15,
                700,
                TEXT,
                0,
            );
            row += 36;
            for d in &cast.local {
                self.glyph(
                    x + 32,
                    row + 32,
                    if d.group { g::DEVICES } else { g::SPEAKER },
                    21,
                    DIM,
                );
                self.text(x + 56, row + 8, w - 76, 25, &d.name, 15, 600, TEXT, 0);
                self.label(
                    x + 56,
                    row + 32,
                    w - 72,
                    21,
                    if d.group {
                        tr("Groupe · Activer dans Spotify")
                    } else {
                        tr("Cast · Activer dans Spotify")
                    },
                );
                self.zone(x + 8, row, w - 16, ROW, Action::CastHelp);
                row += ROW;
            }
        }
        for line in status_lines(cast.note(), w) {
            self.label(x + 20, row, w - 40, 21, &line);
            row += 21;
        }
        let y = row + 12;
        self.fill(x + 8, y, w - 16, 112, 8, CONNECT_CARD);
        let compact = w < 385;
        let pending = a.host_status.is_some();
        for (offset, action, label, hint, icon) in [
            (
                12,
                Action::Join,
                tr("Rejoindre"),
                tr("Copie le lien d’invitation"),
                g::LINK,
            ),
            (
                68,
                Action::Host,
                if pending {
                    tr("Ouverture…")
                } else {
                    tr("Jam via Spotify")
                },
                tr("Lancer un Jam"),
                g::FRIENDS,
            ),
        ] {
            let width = if compact { w - 56 } else { 162 };
            let left = x + w - 28 - width;
            if !compact {
                self.label(x + 28, y + offset, w - 228, 32, hint);
            }
            let enabled = action != Action::Host || !pending;
            let hot = enabled && self.hover == Some(action);
            let caption = if compact && action == Action::Join {
                tr("Coller et rejoindre")
            } else {
                label
            };
            if crate::glass::enabled() {
                self.fill(
                    left,
                    y + offset,
                    width,
                    32,
                    16,
                    if crate::glass::glass_pastel() {
                        if hot {
                            ACCENT
                        } else {
                            HOVER
                        }
                    } else if hot {
                        CONNECT_CARD
                    } else {
                        CARD
                    },
                );
            } else {
                self.fill(
                    left,
                    y + offset,
                    width,
                    32,
                    16,
                    if hot { TEXT } else { 0x777777 },
                );
                self.fill(
                    left + 1,
                    y + offset + 1,
                    width - 2,
                    30,
                    15,
                    if hot { 0x303030 } else { CONNECT_CARD },
                );
            }
            let fg = if hot && crate::glass::glass_pastel() {
                0x101010
            } else if enabled {
                TEXT
            } else {
                DIM
            };
            self.glyph(left + 21, y + offset + 16, icon, 16, fg);
            self.text(
                left + 32,
                y + offset,
                width - 42,
                32,
                caption,
                14,
                700,
                fg,
                DT_CENTER,
            );
            if enabled {
                self.zone(left, y + offset, width, 32, action);
            }
        }
        let mut line_y = y + 122;
        for line in status_lines(&a.jam_info, w) {
            self.text(x + 20, line_y, w - 40, 21, &line, 14, 400, TEXT, 0);
            line_y += 21;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_connect_keeps_the_same_backdrop_below_the_header() {
        let mut a = App::new(false);
        a.pane = Pane::Connect;
        a.jam_info = "Une ligne de texte pour faire défiler le panneau. ".repeat(20);
        assert!(content_height(&a, 280, 640 - FOOT - TOP) > 640 - FOOT - TOP + 64);
        crate::glass::enable(true);
        for scroll in [0, 8, 32, 64] {
            let frame = render::Surface::new(900, 640, |pixels| pixels.fill(0)).unwrap();
            let mut canvas = Canvas {
                dc: frame.dc,
                w: 900,
                h: 640,
                scale: 1.,
                hover: None,
                hits: vec![],
            };
            canvas.right_panel(&a, 612, scroll);
            unsafe {
                crate::platform::sys::Graphics::Gdi::GdiFlush();
                // Sample the empty margin between the panel edge and the cards.
                let margin = |y: i32| *frame.bits.add((y * 900 + 616) as usize);
                let edge = TOP + HEADER;
                for y in edge..edge + 16 {
                    assert_eq!(margin(y), margin(edge - 1), "scroll={scroll}, y={y}");
                }
            }
        }
        crate::glass::enable(false);
    }

    #[test]
    fn queue_hides_raw_identifiers_and_counts_upcoming_tracks() {
        assert_eq!(
            queue_label("  Playlist du soir  ", 8, false),
            "Playlist du soir"
        );
        assert_eq!(
            queue_label("spotify:track:abc", 1, false),
            "1 titre à suivre"
        );
        assert_eq!(
            queue_label("spotify:playlist:abc", 8, false),
            "8 titres à suivre"
        );
        assert_eq!(queue_label(" ", 0, false), "0 titre à suivre");
        assert_eq!(queue_label("Soir", 2, true), "2 titres écoutés");
        assert!(display_name("Alice, spotify:artist:abc").is_none());
        assert!(display_name("https://open.spotify.com/album/abc").is_none());
    }

    #[test]
    fn queue_and_history_scroll_to_the_last_cover() {
        let mut p = Player::default();
        p.queue = vec![Item::default(); 40];
        p.history = vec![Item::default(); 9];
        assert_eq!(list_height(Pane::Queue, &p), 120 + 40 * ROW);
        p.item.name = "Exemple".into();
        assert_eq!(list_height(Pane::Queue, &p), 242 + 40 * ROW);
        assert_eq!(list_height(Pane::History, &p), 112 + 9 * ROW);
        for pane in [Pane::Queue, Pane::History] {
            let count = if pane == Pane::Queue { 40 } else { 9 };
            let bottom = first_cover(pane, &p) + (count - 1) * ROW + ART;
            assert_eq!(list_height(pane, &p) - bottom, 16);
        }
    }

    #[test]
    fn manual_group_keeps_engine_indices_for_clicks_and_covers() {
        use serde_json::json;
        let mut a = App::new(false);
        a.pane = Pane::Queue;
        let id = "spotify:track:AAAAAAAAAAAAAAAAAAAAAA";
        let auto = "spotify:track:BBBBBBBBBBBBBBBBBBBBBB";
        let manual = "spotify:track:CCCCCCCCCCCCCCCCCCCCCC";
        a.mix.start(id, true, [auto].into_iter());
        a.mix
            .event(&json!({"type":"playback_state","item":{"uri":id},"is_active":true}));
        a.mix.event(&json!({"type":"queue_changed","upcoming":[]}));
        let row = |uri: &str, source: &str| json!({"item":{"uri":uri},"source":source});
        let ev = json!({"type":"queue_changed","upcoming":[row(auto,"queue"),row(manual,"queue"),row(id,"context"),row(auto,"queue")]});
        a.player.event(&ev);
        a.player.group_queue(&ev, &a.mix, &[]);
        assert_eq!(a.player.manual_count, 0);
        a.queue_edits
            .observe(&json!({"upcoming":[row(auto,"queue")]}));
        a.queue_edits.begin(manual.into());
        a.queue_edits.begin(auto.into());
        a.queue_edits.observe(&ev);
        a.player.group_queue(&ev, &a.mix, &a.queue_edits.confirmed);
        let p = &mut a.player;
        assert_eq!(p.queue_order, [1, 3, 0, 2]);
        assert_eq!(p.manual_count, 2);
        assert_eq!(list_height(Pane::Queue, p), 120 + 4 * ROW + SECTION);
        for (i, t) in p.queue.iter_mut().enumerate() {
            t.cover = i.to_string();
        }
        let m = crate::layout::Motion::default();
        assert_eq!(
            playback_covers(Some(Pane::Queue), p, &m).collect::<Vec<_>>(),
            ["1", "3", "0", "2"]
        );
        assert_eq!(
            playback_covers(Some(Pane::Now), p, &m).collect::<Vec<_>>(),
            ["0", "1", "2"]
        );
        let frame = render::Surface::new(900, 800, |pixels| pixels.fill(0)).unwrap();
        let mut c = Canvas {
            dc: frame.dc,
            w: 900,
            h: 800,
            scale: 1.,
            hover: None,
            hits: vec![],
        };
        c.playback_list(&a, 500, TOP, 380);
        let clicks = c
            .hits
            .iter()
            .filter_map(|h| {
                if let Action::PlayQueued(i) = h.action {
                    Some((i, h.rect.top))
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        assert_eq!(
            clicks.iter().map(|(i, _)| *i).collect::<Vec<_>>(),
            [1, 3, 0, 2]
        );
        assert_eq!(clicks[2].1 - clicks[1].1, ROW + SECTION);
    }

    #[test]
    fn playback_scroll_prioritizes_visible_covers_in_both_directions() {
        let mut p = Player::default();
        p.queue = (0..100)
            .map(|i| Item {
                cover: i.to_string(),
                ..Default::default()
            })
            .collect();
        p.history = p.queue.clone();
        let height = HEADER + ROW * 10;
        let mut m = crate::layout::Motion::default();
        for pane in [Pane::Queue, Pane::History] {
            let first = first_cover(pane, &p);
            let top = first - 8 - HEADER + 40 * ROW;
            m.limit(list_height(pane, &p) - height);
            assert_eq!(visible_rows(first, top, height, 100), 40..50);
            assert_eq!(visible_rows(first, top - 1, height, 100), 39..50);
            assert_eq!(visible_rows(first, top + 1, height, 100), 40..51);
            m.jump(top);
            m.aim(ROW);
            let down: Vec<_> = playback_covers(Some(pane), &p, &m).collect();
            assert_eq!(down[0], "40");
            assert_eq!(down[10], "50");
            m.aim(-ROW);
            let up: Vec<_> = playback_covers(Some(pane), &p, &m).collect();
            assert_eq!(up[..10], down[..10]);
            assert_eq!(up[10], "39");
            m.jump(m.max);
            assert_eq!(playback_covers(Some(pane), &p, &m).last(), Some("99"));
        }
        assert_eq!(playback_covers(Some(Pane::Now), &p, &m).count(), 3);
        assert_eq!(playback_covers(None, &p, &m).count(), 0);
    }

    #[test]
    fn join_message_survives_narrow_panel() {
        let text = "Copie une invitation Spotify valide, puis réessaie.";
        for width in [280, 320, 420] {
            let lines = status_lines(text, width);
            assert_eq!(lines.join(" "), text);
            assert!(lines
                .iter()
                .all(|l| l.chars().count() as i32 * 8 <= width - 40));
        }
        assert!(status_lines("", 280).is_empty());
    }
}
