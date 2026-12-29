//! Suggestions de la recherche globale, au-dessus du contenu de la fenêtre.
use crate::langue::tr;
use crate::platform::sys::Graphics::Gdi::DT_RIGHT;
use crate::{
    app::{Action, App},
    icons as g,
    layout::{FOOT, TOP},
    player::clock,
    render,
    ui::{Canvas, ACCENT, DIM, TEXT},
};

const SURFACE: u32 = 0x242424;
const HEADER: i32 = 42;
const BEST: i32 = 80;
const SECTION: i32 = 36;
const FOOTER: i32 = 58;

fn rows_height(count: usize, available: i32) -> (i32, i32) {
    let rows = count.saturating_sub(1) as i32;
    let fixed = HEADER + BEST + FOOTER + if rows > 0 { SECTION } else { 0 };
    let row = ((available - fixed) / rows.max(1)).clamp(42, 60);
    (row, fixed + row * rows)
}

fn active_row(hover: Option<Action>, selected: Option<usize>) -> Option<usize> {
    use Action::*;
    match hover {
        Some(
            SuggestPlay(i)
            | SuggestLike(i)
            | SuggestAlbum(i)
            | SuggestArtist(i)
            | TrackDots(crate::track_menu::Source::Search(i)),
        ) => Some(i),
        Some(ShowResults) => None,
        _ => selected,
    }
}

impl Canvas {
    pub(crate) fn suggestions(&mut self, a: &App) {
        let query = a.online.text.trim();
        if !a.online.focus || query.is_empty() {
            return;
        }
        // Même centre que le champ dans Canvas::shell, même sur une fenêtre étroite.
        let field = (self.w - 560).clamp(236, 474);
        let left = (self.w - field) / 2 + 28 - (900 - self.w).max(0);
        let w = (field + 56).clamp(420, 530).min(self.w - 24);
        let x = (left + (field - w) / 2).clamp(12, self.w - w - 12);
        let available = self.h - FOOT - TOP - 12;
        let results = &a.web.results.items;
        let count = if a.online.waiting || !a.online.error.is_empty() {
            0
        } else {
            a.popup_count(self.h).min(results.len()).min(5)
        };
        let (row, height) = if count == 0 {
            (0, 94)
        } else {
            rows_height(count, available)
        };
        let right = x + w;
        let bottom = TOP + height;
        let frosted = cfg!(target_os = "macos") && crate::glass::enabled();
        if frosted {
            #[cfg(target_os = "macos")]
            render::popup(
                self.dc,
                self.rect(x, TOP, w, height),
                self.px(12),
                self.px(18),
                crate::glass::popup(),
            );
        } else {
            render::overlay(self.dc, self.rect(x + 6, bottom, w - 12, 12), 0x66000000, 0);
            self.fill(x, TOP, w, height, 12, 0x454545);
            self.fill(x + 1, TOP + 1, w - 2, height - 2, 11, SURFACE);
        }
        // Sur le verre du Mac, les lignes éclaircissent le fond au lieu de le teinter.
        let tile = |c: &Canvas, [x, y, w, h]: [i32; 4], r: i32, light: u32, color: u32| {
            if frosted {
                render::shape(c.dc, c.rect(x, y, w, h), c.px(r), (light << 24) | 0xffffff);
            } else {
                c.fill(x, y, w, h, r, color);
            }
        };
        self.zone(x, TOP, w, height, Action::Global);

        if count == 0 {
            let (title, detail) = if a.online.waiting {
                (tr("Recherche en cours…"), query)
            } else if !a.online.error.is_empty() {
                (tr("Recherche indisponible"), a.online.error.as_str())
            } else {
                (
                    tr("Aucun titre trouvé"),
                    tr("Essaie un autre titre ou le nom de l’artiste."),
                )
            };
            self.glyph(x + 34, TOP + 47, g::SEARCH, 24, DIM);
            self.text(x + 62, TOP + 20, w - 82, 28, title, 16, 700, TEXT, 0);
            self.label(x + 62, TOP + 48, w - 82, 24, detail);
            return;
        }

        self.text(
            x + 18,
            TOP + 2,
            w - 154,
            HEADER - 2,
            tr("Meilleur résultat"),
            16,
            700,
            TEXT,
            0,
        );
        if count > 1 {
            self.text(
                right - 150,
                TOP + 2,
                78,
                HEADER - 2,
                tr("Parcourir"),
                12,
                400,
                DIM,
                DT_RIGHT,
            );
            for (dx, glyph) in [(52, g::UP), (28, g::DOWN)] {
                let action = Action::SuggestStep(dx == 28);
                let hot = self.hover == Some(action);
                if frosted {
                    let light = if hot { 56 } else { 26 };
                    tile(self, [right - dx - 10, TOP + 12, 20, 20], 5, light, 0);
                } else {
                    self.fill(right - dx - 10, TOP + 12, 20, 20, 4, 0x666666);
                    let back = if hot { 0x494949 } else { SURFACE };
                    self.fill(right - dx - 9, TOP + 13, 18, 18, 3, back);
                }
                self.glyph(right - dx, TOP + 22, glyph, 12, DIM);
                self.zone(right - dx - 11, TOP + 11, 22, 22, action);
            }
            self.text(
                x + 18,
                TOP + HEADER + BEST + 2,
                w - 36,
                SECTION - 2,
                tr("Autres titres"),
                14,
                700,
                TEXT,
                0,
            );
        }

        let hovered = active_row(self.hover, a.online.selected);
        for (i, item) in results.iter().take(count).enumerate() {
            let best = i == 0;
            let hot = hovered == Some(i);
            let (y, h) = if best {
                (TOP + HEADER, BEST)
            } else {
                (TOP + HEADER + BEST + SECTION + (i as i32 - 1) * row, row)
            };
            let center = y + h / 2;
            let cover = if best { 60 } else { (h - 12).min(48) };
            let title_x = x + 18 + cover + 12;
            let text_w = right - 154 - title_x;
            let current = !item.uri.is_empty() && item.uri == a.player.item.uri;
            if hot || best {
                let (light, color) = if hot { (38, 0x424242) } else { (18, 0x303030) };
                tile(self, [x + 8, y, w - 16, h], 8, light, color);
            }
            self.cover(a, x + 18, center - cover / 2, cover, &item.cover, i + 1);
            let cx = x + 18 + cover / 2;
            let r = if best { 19 } else { (cover / 2 - 2).min(16) };
            if hot {
                self.fill(cx - r, center - r, r * 2, r * 2, r, ACCENT);
                self.glyph(cx + 1, center, g::PLAY, r, 0);
            }
            self.text(
                title_x,
                center - if best { 27 } else { 22 },
                text_w,
                if best { 28 } else { 22 },
                &item.name,
                if best { 20 } else { 16 },
                if best { 700 } else { 500 },
                if current { ACCENT } else { TEXT },
                0,
            );
            if item.duration > 0 {
                self.text(
                    right - 150,
                    y,
                    56,
                    h,
                    &clock(item.duration),
                    14,
                    400,
                    DIM,
                    DT_RIGHT,
                );
            }
            self.zone(x + 8, y, w - 16, h, Action::SuggestPlay(i));
            if !item.artist.is_empty() {
                self.music_link(
                    [title_x, center + 1, text_w, 20],
                    &item.artist,
                    14,
                    Action::SuggestArtist(i),
                );
            }
            if !item.album.is_empty() {
                self.zone(
                    x + 18,
                    center - cover / 2,
                    cover,
                    cover,
                    Action::SuggestAlbum(i),
                );
                // Le centre reste cliquable même avant la première peinture du survol.
                self.zone(cx - r, center - r, 2 * r, 2 * r, Action::SuggestPlay(i));
            }
            let liked = a.liked(&item.uri);
            if item.uri.starts_with("spotify:track:") {
                self.track_dots(
                    right - 26,
                    center,
                    crate::track_menu::Source::Search(i),
                    hot,
                );
            }
            self.icon(
                right - 60,
                center,
                if liked { g::TICK } else { g::PLUS },
                if best { 21 } else { 18 },
                Action::SuggestLike(i),
                liked,
            );
        }
        let y = bottom - FOOTER;
        tile(self, [x + 18, y + 5, w - 36, 1], 0, 28, 0x424242);
        if self.hover == Some(Action::ShowResults) {
            tile(self, [x + 8, y + 10, w - 16, 42], 8, 38, 0x383838);
        }
        self.glyph(x + 31, y + 31, g::SEARCH, 18, TEXT);
        self.text(
            x + 52,
            y + 10,
            w - 108,
            42,
            tr("Voir tous les résultats"),
            15,
            700,
            TEXT,
            0,
        );
        self.glyph(right - 32, y + 31, g::FORWARD, 16, DIM);
        self.zone(x + 8, y + 9, w - 16, 44, Action::ShowResults);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_stays_on_row_across_cover_play_artist_and_like() {
        use Action::*;
        for i in 0..5 {
            for hit in [
                SuggestPlay(i),
                TrackDots(crate::track_menu::Source::Search(i)),
                SuggestAlbum(i),
                SuggestPlay(i),
                SuggestArtist(i),
                SuggestLike(i),
            ] {
                assert_eq!(active_row(Some(hit), Some(4)), Some(i));
            }
        }
        assert_eq!(active_row(None, Some(2)), Some(2));
        assert_eq!(active_row(Some(ShowResults), Some(2)), None);
    }
    #[test]
    fn search_menu_keeps_a_separate_hit_area_next_to_like() {
        use crate::track_menu::Source;
        let mut a = App::new(false);
        a.online.focus = true;
        a.online.text = "test".into();
        a.online.waiting = false;
        a.web.results.items = vec![crate::player::Item {
            uri: "spotify:track:1234567890123456789012".into(),
            name: "Test".into(),
            ..Default::default()
        }];
        let frame = render::Surface::new(1750, 1000, |p| p.fill(0)).unwrap();
        let dots = Action::TrackDots(Source::Search(0));
        for (w, scale) in [(850, 1.), (1400, 1.25)] {
            let mut canvas = Canvas {
                dc: frame.dc,
                w,
                h: 800,
                scale,
                hover: None,
                hits: vec![],
            };
            for hover in [None, Some(Action::SuggestPlay(0)), Some(dots)] {
                canvas.hits.clear();
                canvas.hover = hover;
                canvas.suggestions(&a);
                let rect = |action| {
                    canvas
                        .hits
                        .iter()
                        .find(|h| h.action == action)
                        .unwrap()
                        .rect
                };
                let more = rect(dots);
                let like = rect(Action::SuggestLike(0));
                assert!(
                    like.right <= more.left && more.right <= rect(Action::SuggestPlay(0)).right
                );
            }
        }
    }
    #[test]
    fn suggestions_fit_above_player() {
        for height in [570, 600, 720, 890, 1020] {
            let available = height - FOOT - TOP - 12;
            for n in 1..=5 {
                let (row, used) = rows_height(n, available);
                assert!(row >= 42 && used <= available);
            }
        }
    }
}
