//! Bibliothèque adaptative. Le cœur occupe la première case, avant les playlists.
use crate::langue::{tr, trc};
use crate::platform::sys::Graphics::Gdi::{DT_CENTER, DT_RIGHT};
use crate::{
    app::{Action, App},
    catalog::View,
    icons as g,
    layout::{self, Handle, FOOT, INSET, LARGE, MIN, TOP},
    ui::{Canvas, ACCENT, CARD, DIM, HOVER, LINE, TEXT},
};

const X: i32 = INSET - 8;
const INNER: i32 = 8;
const PADDING: i32 = 12;
const TOOLS: i32 = 42;
const DOCK: i32 = LARGE - TOOLS;
const SIDE_BY_SIDE: i32 = 420;

pub fn rail_top(left: i32) -> i32 {
    TOP + if left - INSET < MIN { 159 } else { 108 }
}

// Les outils se rangent à droite, puis remontent de 1 px par pixel gagné.
fn tools_height(left: i32) -> i32 {
    let width = left - INSET;
    if width < MIN {
        0
    } else {
        (LARGE - width).clamp(0, TOOLS)
    }
}

pub fn offset(left: i32, pos: i32, step: i32, columns: usize) -> usize {
    ((pos - tools_height(left)).max(0) / step) as usize * columns
}

// Conserver la carte initiale sur toute la durée du redimensionnement évite
// de perdre un rang à chaque aller-retour entre deux nombres de colonnes.
#[derive(Default)]
pub struct Anchor {
    total: usize,
    displayed: i32,
    item: usize,
    hidden: i32,
    height: i32,
    bottom: bool,
}

impl Anchor {
    pub fn reflow(
        &mut self,
        left: i32,
        pos: i32,
        max: i32,
        step: i32,
        cols: usize,
        total: usize,
    ) -> i32 {
        let tools = tools_height(left);
        if self.total != total || self.displayed != pos || self.height == 0 {
            let pos = pos.min(max);
            self.total = total;
            self.item = offset(left, pos, step, cols);
            self.hidden = if pos <= tools {
                -pos
            } else {
                (pos - tools) % step
            };
            self.height = step;
            self.bottom = max > 0 && pos == max;
        }
        self.displayed = if self.bottom {
            max
        } else if self.item == 0 && self.hidden <= 0 {
            (-self.hidden).min(tools).min(max)
        } else {
            let hidden = (self.hidden * step + self.height / 2) / self.height;
            (tools + (self.item / cols) as i32 * step + hidden.min(step - 1)).min(max)
        };
        self.displayed
    }
}

struct Layout {
    width: i32,
    compact: bool,
    columns: usize,
    first_y: i32,
    step: i32,
    tile: i32,
    last_y: i32,
}

impl Layout {
    fn new(left: i32, h: i32, list_mode: bool) -> Self {
        let width = left - INSET;
        let compact = width < MIN;
        let grid = width - 2 * INNER;
        // Une seule largeur minimale, sinon le passage à 421 px retire
        // une colonne alors que le panneau vient de s'agrandir.
        let columns = if list_mode || compact {
            1
        } else {
            (grid / 130).clamp(1, 3) as usize
        };
        let tile = if columns == 1 {
            48
        } else {
            (grid + columns as i32 / 2) / columns as i32 - 2 * PADDING
        };
        Self {
            width,
            compact,
            columns,
            first_y: rail_top(left) + tools_height(left) + if columns == 1 { 8 } else { PADDING },
            step: if columns > 1 { tile + 76 } else { 64 },
            tile,
            last_y: h - FOOT - 8,
        }
    }

    // Arrondir les limites plutôt que la largeur évite de décaler la dernière colonne.
    fn card(&self, col: i32) -> (i32, i32) {
        if self.columns == 1 {
            let margin = if self.compact { 4 } else { INNER };
            return (X + margin, self.width - margin * 2);
        }
        let n = self.columns as i32;
        let edge = |i| ((self.width - 2 * INNER) * i + n / 2) / n;
        (X + INNER + edge(col), edge(col + 1) - edge(col))
    }
}
pub fn range(left: i32, h: i32, list_mode: bool, total: usize) -> (i32, i32, usize) {
    let l = Layout::new(left, h, list_mode);
    let rows = total.div_ceil(l.columns) as i32;
    let last = rail_top(left) + tools_height(left) + rows * l.step;
    ((last - l.last_y).max(0), l.step, l.columns)
}

impl Canvas {
    pub fn sidebar(&mut self, a: &App, left: i32) {
        use Action::*;
        let layout = Layout::new(left, self.h, a.list_mode);
        let width = layout.width;
        let edge = left - 8;
        let middle = X + width / 2;
        self.fill(X, TOP, width, self.h - FOOT - TOP, 8, CARD);
        if layout.compact {
            let hot = self.hover == Some(Sidebar);
            self.glyph(
                middle,
                99,
                if hot { g::LEFT_PANEL } else { g::LIBRARY },
                24,
                if hot { TEXT } else { DIM },
            );
            self.zone(middle - 20, 79, 40, 40, Sidebar);
            self.fill(
                middle - 18,
                127,
                36,
                36,
                18,
                if self.hover == Some(OpenBlend) {
                    HOVER
                } else {
                    0x202020
                },
            );
            self.glyph(
                middle,
                145,
                g::ADD,
                16,
                if self.hover == Some(OpenBlend) {
                    TEXT
                } else {
                    DIM
                },
            );
            self.zone(middle - 18, 127, 36, 36, OpenBlend);
            let active = a.player.dj_active() && a.player.active && a.connect.selected.is_none();
            self.fill(
                middle - 18,
                171,
                36,
                36,
                18,
                if active {
                    ACCENT
                } else if self.hover == Some(Dj) {
                    LINE
                } else {
                    HOVER
                },
            );
            self.text(
                middle - 18,
                171,
                36,
                36,
                tr("DJ"),
                14,
                700,
                if active { CARD } else { TEXT },
                DT_CENTER,
            );
            self.zone(middle - 18, 171, 36, 36, Dj);
        } else {
            self.library_header(a, edge);
        }

        let top = rail_top(left);
        let bottom = layout.last_y;
        self.clipped(X, top, width, bottom - top, |canvas| {
            if width < DOCK && tools_height(left) > a.rail.pos {
                canvas.library_tools(a, edge, top + 18 - a.rail.pos);
            }
            canvas.library_cards(a, &layout);
        });
        if a.rail.max > 0
            && (a.rail.pos > 0
                || matches!(self.hover, Some(Go(View::Playlist(_) | View::Likes)))
                || a.hot_handle == Some(Handle::Rail))
        {
            let (y, len) = layout::scroll_thumb(&a.rail, top, bottom);
            let alpha = if a.hot_handle == Some(Handle::Rail) {
                185
            } else {
                96
            };
            crate::render::scrollbar(self.dc, self.rect(edge - 6, y, 4, len), alpha);
        }
    }

    fn library_cards(&mut self, a: &App, layout: &Layout) {
        use Action::*;
        let width = layout.width;
        let middle = X + width / 2;
        let total = 1 + a.web.lists.items.len();
        let top = layout.first_y;
        let bottom = layout.last_y;
        let grid = layout.columns > 1;
        let pad = if grid { PADDING } else { 8 };
        for index in a.list_offset..total {
            let row = (index / layout.columns) as i32;
            let col = (index % layout.columns) as i32;
            let y = top + row * layout.step - a.rail.pos;
            if y - pad >= bottom {
                break;
            }
            let (bx, bw) = layout.card(col);
            let bw = if layout.compact { bw - 5 } else { bw };
            let x = if layout.compact {
                middle - 26
            } else {
                bx + pad
            };
            let mapped = index.checked_sub(1).map(|i| a.order.index(i));
            let playlist = mapped.and_then(|i| a.web.lists.items.get(i));
            let pinned = playlist.is_some_and(|p| a.order.pinned(&p.uri));
            let view = mapped.map_or(View::Likes, View::Playlist);
            let act = Go(view);
            let selected = a.view == view && !a.jam_open && !a.prefs;
            let hot = self.hover == Some(act);
            if hot || selected && !grid {
                self.fill(
                    bx,
                    y - pad,
                    bw,
                    layout.step,
                    6,
                    if hot { HOVER } else { 0x202020 },
                );
            }
            self.zone(bx, y - pad, bw, layout.step, act);
            if let Some(item) = playlist {
                if crate::blends::is(&item.uri) {
                    self.blend_cover(a, x, y, layout.tile, &item.cover);
                } else {
                    self.cover(a, x, y, layout.tile, &item.cover, 1 + (index - 1) % 6);
                }
            } else {
                self.heart(a, x, y, layout.tile);
            }
            if let Some(after) = a.order.indicator(playlist.map_or("", |p| p.uri.as_str())) {
                if grid {
                    self.fill(
                        bx + if after { bw - 3 } else { 0 },
                        y - pad + 5,
                        3,
                        layout.step - 10,
                        1,
                        ACCENT,
                    );
                } else {
                    self.fill(
                        bx + 4,
                        y - pad + if after { layout.step - 3 } else { 0 },
                        bw - 8,
                        3,
                        1,
                        ACCENT,
                    );
                }
            }
            if layout.compact {
                if pinned {
                    self.fill(x + 30, y + 30, 20, 20, 10, 0x181818);
                    self.glyph(x + 40, y + 40, g::PINNED, 12, ACCENT);
                }
                continue;
            }
            let (tx, ty, tw) = if grid {
                (x, y + layout.tile + 8, layout.tile)
            } else {
                (x + 60, y + 2, bw - 76)
            };
            let title = playlist.map_or(tr("Titres likés"), |p| p.name.as_str());
            let description = match playlist {
                Some(p) if crate::blends::is(&p.uri) => tr("Blend · Spotify").to_owned(),
                Some(p) if !p.artist.is_empty() => trf!("Playlist · {nom}", nom = p.artist),
                Some(p) if !p.album.is_empty() => {
                    trf!("Playlist · {nom}", nom = crate::langue::contenu(&p.album))
                }
                None if a.web.likes.total > 0 => trf!("{n} titres", n = a.web.likes.total),
                _ => tr("Playlist").to_owned(),
            };
            self.text(tx, ty, tw, 22, title, 16, 600, TEXT, 0);
            let inset = if index == 0 || pinned {
                self.glyph(tx + 6, ty + 33, g::PINNED, 12, ACCENT);
                16
            } else {
                0
            };
            self.text(
                tx + inset,
                ty + 22,
                tw - inset,
                22,
                &description,
                14,
                400,
                DIM,
                0,
            );
        }

        if total == 1 && layout.compact {
            let mut y = top + layout.step;
            for (id, act) in [
                (g::PLAYLIST, Go(View::Lists)),
                (g::QUEUE, Queue),
                (g::PIN, Pins),
                (g::HISTORY, History),
            ] {
                if y + 48 > bottom {
                    break;
                }
                self.fill(
                    middle - 24,
                    y,
                    48,
                    48,
                    5,
                    if self.hover == Some(act) {
                        LINE
                    } else {
                        0x242424
                    },
                );
                self.glyph(middle, y + 24, id, 21, DIM);
                self.zone(X + 4, y - 8, width - 8, 64, act);
                y += layout.step;
            }
        } else if total == 1 {
            let y = top + layout.step;
            if y + 32 <= bottom {
                let (action, label) = if a.web.pending == Some(View::Lists) {
                    (None, tr("Chargement…"))
                } else if a.web.connected || a.demo {
                    (Some(Go(View::Lists)), tr("Mes playlists"))
                } else {
                    (Some(Go(View::Login)), tr("Connecter Spotify"))
                };
                self.text(
                    X + 8,
                    y,
                    width - 16,
                    32,
                    label,
                    14,
                    600,
                    if action.is_some() && self.hover == action {
                        TEXT
                    } else {
                        DIM
                    },
                    DT_CENTER,
                );
                if let Some(action) = action {
                    self.zone(X + 8, y, width - 16, 32, action);
                }
            }
        }
    }

    fn library_header(&mut self, a: &App, edge: i32) {
        use Action::*;
        let width = edge - X;
        let large = width >= LARGE;
        let hovering = matches!(
            self.hover,
            Some(
                Sidebar
                    | ExpandLibrary
                    | ToggleGrid
                    | SearchLists
                    | Dj
                    | Pins
                    | History
                    | Queue
                    | OpenBlend
                    | Go(View::Lists | View::Likes | View::Playlist(_))
            )
        ) || matches!(a.hot_handle, Some(Handle::Left | Handle::Rail));
        if hovering {
            self.glyph(
                X + 24,
                97,
                g::LEFT_PANEL,
                16,
                if self.hover == Some(Sidebar) {
                    TEXT
                } else {
                    DIM
                },
            );
        }
        let title_x = X + if hovering { 44 } else { 20 };
        self.text(title_x, 77, 114, 40, tr("Bibliothèque"), 16, 700, TEXT, 0);
        self.zone(X + 12, 77, 146, 40, Sidebar);

        let can_expand = self.w
            >= if a.tracks_visible() {
                layout::MAX + 24 + layout::MIDDLE
            } else {
                layout::MAX + INSET + 664
            };
        let right = if large || can_expand {
            let cx = edge - 33;
            let hot = self.hover == Some(ExpandLibrary);
            if hot {
                self.fill(cx - 18, 79, 36, 36, 18, HOVER);
            }
            self.glyph(
                cx,
                97,
                if width >= layout::MAX {
                    g::RESTORE
                } else {
                    g::FULL
                },
                16,
                if hot { TEXT } else { DIM },
            );
            self.zone(cx - 18, 79, 36, 36, ExpandLibrary);
            edge - 59
        } else {
            edge - 16
        };
        let (action, icon, label) = if a.ready() {
            (OpenBlend, g::ADD, tr("Blend"))
        } else {
            (Go(View::Login), g::SPOTIFY, trc("bouton|Compte"))
        };
        let button_width = if right - 94 >= X + 162 { 94 } else { 36 };
        let x = right - button_width;
        self.fill(
            x,
            79,
            button_width,
            36,
            18,
            if self.hover == Some(action) {
                LINE
            } else {
                0x242424
            },
        );
        self.glyph(
            x + if button_width == 36 { 18 } else { 22 },
            97,
            icon,
            16,
            DIM,
        );
        if button_width > 36 {
            self.text(x + 36, 79, button_width - 40, 36, label, 14, 700, TEXT, 0);
        }
        self.zone(x, 79, button_width, 36, action);

        let mut x = X + 16;
        let limit = edge - if large { 155 } else { 16 };
        for (act, label, size, selected) in [
            (Go(View::Lists), tr("Playlists"), 76, a.view == View::Lists),
            (Pins, tr("Épinglés"), 76, a.view == View::Pins),
            (
                Dj,
                tr("DJ"),
                44,
                a.player.dj_active() && a.player.active && a.connect.selected.is_none(),
            ),
            (
                History,
                tr("Historique"),
                88,
                a.panel && a.pane == crate::panels::Pane::History,
            ),
            (
                Queue,
                tr("File d’attente"),
                111,
                a.panel && a.pane == crate::panels::Pane::Queue,
            ),
        ] {
            if x + size > limit {
                break;
            }
            let active = selected && (act == Dj || (!a.prefs && !a.jam_open));
            let bg = if active && crate::glass::glass_pastel() {
                ACCENT
            } else if active {
                TEXT
            } else if self.hover == Some(act) {
                LINE
            } else {
                HOVER
            };
            self.fill(x, 131, size, 32, 16, bg);
            self.text(
                x,
                131,
                size,
                32,
                label,
                14,
                600,
                if active { CARD } else { TEXT },
                DT_CENTER,
            );
            self.zone(x, 131, size, 32, act);
            x += size + 8;
        }
        if width >= DOCK {
            let remaining = (tools_height(edge + 8) - a.rail.pos).max(0);
            self.library_tools(a, edge, 147 + remaining);
        }
    }

    fn library_tools(&mut self, a: &App, edge: i32, cy: i32) {
        use Action::*;
        let width = edge - X;
        let distance = DOCK - SIDE_BY_SIDE;
        let progress = (width - SIDE_BY_SIDE).clamp(0, distance);
        let sx = X + 32 + ((width - 166) * progress + distance / 2) / distance;
        let active = a.searching && a.view == View::Lists;
        if active || self.hover == Some(SearchLists) {
            self.fill(sx - 16, cy - 16, 32, 32, 16, HOVER);
        }
        self.icon(sx, cy, g::SEARCH, 16, SearchLists, active);
        let color = if self.hover == Some(ToggleGrid) {
            TEXT
        } else {
            DIM
        };
        let icon = if a.list_mode { g::LIST } else { g::GRID };
        let label = if a.list_mode {
            tr("Liste")
        } else {
            tr("Grille")
        };
        self.text(edge - 124, cy - 16, 76, 32, label, 14, 500, color, DT_RIGHT);
        self.glyph(edge - 32, cy, icon, 16, color);
        self.zone(edge - 108, cy - 16, 92, 32, ToggleGrid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dj_button_in_both_library_layouts() {
        let a = App::new(false);
        let frame = crate::render::Surface::new(900, 800, |pixels| pixels.fill(0)).unwrap();
        for left in [layout::MINI, MIN + INSET, 435] {
            let mut c = Canvas {
                dc: frame.dc,
                w: 900,
                h: 800,
                scale: 1.,
                hover: None,
                hits: vec![],
            };
            c.sidebar(&a, left);
            let hit = c.hits.iter().find(|h| h.action == Action::Dj).unwrap();
            assert!(hit.rect.bottom <= rail_top(left));
        }
    }

    #[test]
    fn spotify_grid_geometry() {
        let p = Layout::new(435, 1020, false);
        assert_eq!((p.columns, p.tile, p.step), (3, 111, 187));
        assert_eq!(range(435, 1020, false, 9), (0, 187, 3));
        assert_eq!(range(435, 1020, true, 9).2, 1);
        let icons = Layout::new(87, 1020, false);
        assert!(icons.compact);
        assert_eq!((icons.first_y, icons.tile, icons.step), (230, 48, 64));
        assert!(!Layout::new(MIN + INSET, 1020, false).compact);
        assert_eq!(p.card(0).0 + PADDING, X + 20);
        assert_eq!(p.card(2).0 + p.card(2).1, X + 420 - INNER);
    }

    #[test]
    fn grid_thresholds_and_search_scroll() {
        for (width, columns) in [
            (280, 2),
            (405, 2),
            (406, 3),
            (420, 3),
            (421, 3),
            (535, 3),
            (536, 3),
            (584, 3),
            (636, 3),
            (1080, 3),
        ] {
            let left = width + INSET;
            let l = Layout::new(left, 1020, false);
            assert_eq!(l.columns, columns);
            let end = l.step + tools_height(left);
            assert_eq!(offset(left, end - 1, l.step, columns), 0);
            assert_eq!(offset(left, end, l.step, columns), columns);
        }
    }

    #[test]
    fn resizing_keeps_the_same_playlist_in_view() {
        let mut anchor = Anchor::default();
        let total = 701;
        let initial = TOOLS + 17 * 187 + 52;
        let mut pos = initial;
        let mut previous = Layout::new(420 + INSET, 890, false);
        for width in (420..=946).chain((420..946).rev()) {
            let left = width + INSET;
            let l = Layout::new(left, 890, false);
            assert!((l.first_y - previous.first_y).abs() <= 1);
            assert!((l.columns as i32 - previous.columns as i32).abs() <= 1);
            let (max, step, cols) = range(left, 890, false, total);
            pos = anchor.reflow(left, pos, max, step, cols, total);
            let start = offset(left, pos, step, cols);
            assert!((start..start + cols).contains(&51));
            previous = l;
        }
        assert_eq!(pos, initial);
    }

    #[test]
    fn bottom_stays_reachable_after_reflow() {
        let mut anchor = Anchor::default();
        let mut pos = i32::MAX;
        for width in [420, 536, 715, 435, 280] {
            let left = width + INSET;
            let (max, step, cols) = range(left, 1020, false, 50);
            pos = anchor.reflow(left, pos, max, step, cols, 50);
            assert_eq!(pos, max);
        }
    }
    #[test]
    fn visible_rows_and_last_card() {
        for w in [87, 295, 340, 420, 431, 435, 599, 640, 920, 1600] {
            for h in [570, 732, 870, 1020, 1440] {
                let p = Layout::new(w, h, false);

                for n in [0usize, 1, 7, 10, 26, 50, 123] {
                    let (max, _, cols) = range(w, h, false, n + 1);
                    let bottom = p.first_y
                        + (n / cols) as i32 * p.step
                        + p.tile
                        + if cols > 1 { 50 } else { 0 }
                        - max;
                    assert!(bottom <= p.last_y);
                }
            }
        }
    }
}
