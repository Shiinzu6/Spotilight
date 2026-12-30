//! Panneau de lecture. Les positions et le défilement sont en pixels logiques.
use crate::langue::tr;
use crate::platform::sys::{Foundation::RECT, Graphics::Gdi::DT_RIGHT};
use crate::{
    app::{Action, App},
    art::Art,
    icons as g,
    layout::{Handle, FOOT, TOP},
    player::Player,
    render,
    ui::{Canvas, ACCENT as GREEN, CARD as BG, DIM, TEXT as WHITE},
};
use std::cell::RefCell;

const HEADER: i32 = 64;
const PAD: i32 = 16;
const RADIUS: i32 = 8;
const ROW: i32 = 64;

struct Layout {
    inner: i32,
    title: i32,
    card: i32,
    card_h: i32,
    next: i32,
    columns: i32,
    count: i32,
    tile: i32,
    end: i32,
}

impl Layout {
    fn new(width: i32, player: &Player, lyrics: bool) -> Self {
        let inner = width - 2 * PAD;
        // La pochette et le visuel en fond occupent le même espace dans le flux.
        let title = HEADER + inner + PAD;
        let card = title + 31 + 20 + 12 + PAD;
        // Sans paroles, la suite prend la place de la carte.
        let (card_h, next) = if lyrics && !player.item.name.is_empty() {
            (177, card + 177 + PAD)
        } else {
            (0, card)
        };
        let columns = if width >= 352 { 2 } else { 1 };
        let count = player.queue.len().min(if columns == 2 { 2 } else { 3 }) as i32;
        let tile = (inner - PAD) / 2;
        let content = if count == 0 {
            44
        } else if columns == 2 {
            tile + 56
        } else {
            ROW * count
        };
        let end = next + 38 + content + PAD;
        Self {
            inner,
            title,
            card,
            card_h,
            next,
            columns,
            count,
            tile,
            end,
        }
    }
}

fn panel_layout(a: &App, width: i32, visible: i32) -> Layout {
    let mut l = Layout::new(width, &a.player, a.lyrics.card());
    if a.portrait && !a.player.item.name.is_empty() {
        let delta = visible - l.card;
        l.title += delta;
        l.card += delta;
        l.next += delta;
        l.end += delta;
    }
    l
}
/// Hauteur à comparer à celle de la zone visible du panneau.
pub fn content_height(a: &App, width: i32, visible: i32) -> i32 {
    panel_layout(a, width, visible).end
}

// Peu de lectures, même pour les grandes images. La dominante reste assez
// sombre pour le texte blanc, y compris avec une pochette presque blanche.
fn tint(art: &Art) -> u32 {
    if !(1..=4096).contains(&art.size) || art.pixels.len() < (art.size * art.size) as usize {
        return 0x303030;
    }
    let n = art.size as usize;
    let mut total = [0u32; 3];
    let mut weight = 0;
    for y in 0..12 {
        for x in 0..12 {
            let px = art.pixels[(2 * y + 1) * n / 24 * n + (2 * x + 1) * n / 24];
            let c = [px >> 16 & 255, px >> 8 & 255, px & 255];
            let max = *c.iter().max().unwrap();
            let min = *c.iter().min().unwrap();
            let k = (max - min + 8).min(180);
            for i in 0..3 {
                total[i] += c[i] * k;
            }
            weight += k;
        }
    }
    let c = total.map(|v| v / weight);
    let hi = *c.iter().max().unwrap();
    let lo = *c.iter().min().unwrap();
    if hi - lo < 10 {
        return 0x303030;
    }
    let tone = c.map(|v| 10 + (v - lo) * 64 / (hi - lo).max(28));
    (tone[0] << 16) | (tone[1] << 8) | tone[2]
}

// La pochette conserve son format carré. Son déplacement réutilise le fondu.
struct Backdrop {
    background: u32,
    generation: u64,
    width: i32,
    glass_height: Option<i32>,
    image: render::Surface,
}

thread_local! {
    static BACKDROP: RefCell<Option<Backdrop>> = const { RefCell::new(None) };
}

impl Backdrop {
    fn new(art: &Art, width: i32, glass_height: Option<i32>) -> Option<Self> {
        let height = glass_height.unwrap_or((width * 16 + 4) / 9);
        let background = crate::glass::ink(BG);
        let image =
            render::Surface::new(width, height, |pixels| pixels.fill(0xff000000 | background))?;
        let crop = RECT {
            left: 0,
            top: 0,
            right: width,
            bottom: width,
        };
        render::picture(image.dc, crop, 0, art);
        // Le fondu se termine au bord inférieur de la pochette, avant les titres.
        let shade = |from: i32, to: i32, a: u32, b: u32| {
            let rect = RECT {
                left: 0,
                top: width * from / 100,
                right: width,
                bottom: width * to / 100,
            };
            render::overlay(image.dc, rect, a << 24 | background, b << 24 | background);
        };
        shade(0, 25, 205, 0);
        shade(78, 100, 0, 255);
        if glass_height.is_some() {
            // Fondu précalculé en BGRA prémultiplié, jusqu'au verre de la carte.
            let start = width * 85 / 100;
            unsafe {
                crate::platform::sys::Graphics::Gdi::GdiFlush();
                let pixels = std::slice::from_raw_parts_mut(image.bits, (width * height) as usize);
                for (y, row) in pixels
                    .chunks_exact_mut(width as usize)
                    .enumerate()
                    .skip(start as usize)
                {
                    let t = (height - 1 - y as i32) as f32 / (height - 1 - start).max(1) as f32;
                    let alpha = (255. * t * t * (3. - 2. * t)).round() as u32;
                    for pixel in row {
                        *pixel = u32::from_ne_bytes(
                            pixel
                                .to_ne_bytes()
                                .map(|v| ((u32::from(v) * alpha + 127) / 255) as u8),
                        );
                    }
                }
            }
        }
        Some(Self {
            background,
            generation: art.generation,
            width,
            glass_height,
            image,
        })
    }
}

impl Canvas {
    fn now_art(&self, x: i32, y: i32, width: i32, image: Option<&Art>, immersive: bool, card: i32) {
        let n = width - 2 * PAD;
        if let Some(art) = image {
            if immersive {
                let glass = crate::glass::enabled();
                let area = self.rect(x, y, width, if glass { card } else { (width * 16 + 4) / 9 });
                let size = (area.right - area.left).min(1024);
                let glass_height = glass.then(|| (size * card + width / 2) / width);
                let drawn = BACKDROP.with_borrow_mut(|cache| {
                    if cache.as_ref().is_none_or(|b| {
                        b.generation != art.generation
                            || b.background != crate::glass::ink(BG)
                            || b.glass_height.is_some() != glass
                            || (b.width != size || b.glass_height != glass_height)
                                && !render::RESIZING.get()
                    }) {
                        *cache = Backdrop::new(art, size, glass_height);
                    }
                    if let Some(b) = cache {
                        b.image.place(self.dc, area);
                        return true;
                    }
                    false
                });
                if drawn {
                    return;
                }
            }
            render::picture(
                self.dc,
                self.rect(x + PAD, y + HEADER, n, n),
                self.px(RADIUS),
                art,
            );
        } else {
            self.fill(x + PAD, y + HEADER, n, n, RADIUS, 0x282828);
            self.glyph(x + width / 2, y + HEADER + n / 2, g::NOTE, n / 4, DIM);
        }
    }

    // Reposer le masque sur les coins après le dessin du contenu défilant.
    pub(crate) fn now_corners(&self, x: i32, w: i32, h: i32) {
        let b = self.rect(x, TOP, w, h);
        let r = self.px(RADIUS);
        if crate::glass::enabled() {
            // Glass is clipped after the scrollbar, before drawing the rim.
            return;
        }
        let width = b.right - b.left;
        let surround = crate::glass::ink(crate::ui::BG);
        for bottom in [false, true] {
            let mask = render::Surface::new(width, r, |pixels| {
                pixels.fill(0);
                for y in 0..r {
                    let row = if bottom { r - 1 - y } else { y };
                    for x in 0..r {
                        let mask = render::rgba(surround, 255 - render::coverage(x, y, r));
                        pixels[(row * width + x) as usize] = mask;
                        pixels[(row * width + width - 1 - x) as usize] = mask;
                    }
                }
            });
            let top = if bottom { b.bottom - r } else { b.top };
            if let Some(mask) = mask {
                mask.place(
                    self.dc,
                    RECT {
                        top,
                        bottom: top + r,
                        ..b
                    },
                );
            }
        }
    }

    pub fn now(&mut self, a: &App, start: i32, scroll: i32) {
        let width = self.w - start - 8;
        let visible = self.h - TOP - FOOT;
        let p = &a.player;
        let layout = panel_layout(a, width, visible);
        let offset = scroll.clamp(0, (layout.end - visible).max(0));
        let top = TOP - offset;
        let x = start + PAD;
        let w = layout.inner;
        let item = &p.item;
        let empty = item.name.is_empty();
        let title = if empty {
            tr("En cours de lecture")
        } else {
            &item.name
        };
        let image = (a.demo || (!item.cover.is_empty() && a.library.loaded(&item.cover)))
            .then(|| a.library.get(&item.cover, 0));
        let glass = crate::glass::enabled();
        let hit_start = self.hits.len();
        self.fill(start, TOP, width, visible, 0, BG);
        let immersive = a.immersive && image.is_some();
        let portrait = a.portrait && !empty;
        if portrait && top + visible > TOP {
            if let Some(art) = image {
                render::portrait(self.dc, self.rect(start, top, width, visible), art);
            } else {
                self.glyph(start + width / 2, top + visible / 2, g::NOTE, 64, DIM);
            }
            self.zone(start, top, width, visible, Action::Portrait);
        } else if !portrait && top + width * 16 / 9 > TOP {
            self.now_art(start, top, width, image, immersive, layout.card);
            if image.is_some() {
                if immersive {
                    self.zone(start, top, width, width, Action::Portrait);
                } else {
                    self.zone(x, top + HEADER, w, layout.inner, Action::Portrait);
                }
            }
        }

        let title_y = top + layout.title;
        if title_y + 51 > TOP && title_y < self.h - FOOT {
            let liked = a.liked(&item.uri);
            let actionable = !a.demo && !item.uri.is_empty();
            let can_like = item.uri.starts_with("spotify:track:");
            let title_w = if can_like { w - 36 } else { w };
            self.text(
                x,
                title_y,
                title_w,
                31,
                if empty {
                    tr("Prêt à écouter")
                } else {
                    title
                },
                24,
                700,
                WHITE,
                0,
            );
            self.text(
                x,
                title_y + 31,
                title_w,
                20,
                if empty {
                    tr("Choisis un titre dans la liste.")
                } else {
                    &item.artist
                },
                14,
                400,
                if immersive || portrait { WHITE } else { DIM },
                0,
            );
            if actionable {
                self.zone(
                    x,
                    title_y,
                    title_w,
                    51,
                    if item.album.is_empty() {
                        Action::OpenItem
                    } else {
                        Action::CurrentAlbum
                    },
                );
            }
            if !empty && !item.artist.is_empty() {
                self.zone(x, title_y + 31, title_w, 20, Action::CurrentArtist);
            }
            if can_like {
                self.icon(
                    x + w - 12,
                    title_y + 26,
                    if liked { g::TICK } else { g::PLUS },
                    24,
                    Action::LikeCurrent,
                    liked,
                );
            }
        }

        if layout.card_h > 0
            && top + layout.card + layout.card_h > TOP
            && top + layout.card < self.h - FOOT
        {
            let y = top + layout.card;
            let tone = if glass || crate::glass::pastel().is_some() {
                0x202020
            } else {
                image.map_or(0x303030, tint)
            };
            self.fill(x, y, w, layout.card_h, RADIUS, tone);
            self.lyrics_preview(a, x, y, w, layout.card_h);
        }

        let next = top + layout.next;
        if next < self.h - FOOT {
            self.text(x, next, w - 83, 30, tr("À suivre"), 16, 700, WHITE, 0);
            self.text(
                x + w - 82,
                next,
                82,
                30,
                tr("Voir la file"),
                13,
                600,
                if self.hover == Some(Action::Queue) {
                    WHITE
                } else {
                    DIM
                },
                DT_RIGHT,
            );
            self.zone(x + w - 82, next, 82, 30, Action::Queue);
            if layout.count == 0 {
                self.text(
                    x,
                    next + 38,
                    w,
                    32,
                    tr("La file est vide."),
                    14,
                    400,
                    DIM,
                    0,
                );
            }
            for (i, t) in p.queue.iter().take(layout.count as usize).enumerate() {
                let act = if a.demo || t.uri.is_empty() {
                    Action::Queue
                } else {
                    Action::PlayQueued(i)
                };
                let source = crate::track_menu::Source::Queued(i);
                let dots =
                    matches!(act, Action::PlayQueued(_)) && t.uri.starts_with("spotify:track:");
                let hot = matches!(act, Action::PlayQueued(_))
                    && (self.hover == Some(act) || self.hover == Some(Action::TrackDots(source)));
                let spare = if dots && hot { 34 } else { 0 };
                if layout.columns == 2 {
                    let xx = x + i as i32 * (layout.tile + PAD);
                    let yy = next + 38;
                    let n = layout.tile;
                    self.cover(a, xx, yy, n, &t.cover, i + 1);
                    if hot {
                        self.fill(
                            xx + n - 44,
                            yy + n - 44,
                            36,
                            36,
                            18,
                            if glass { WHITE } else { GREEN },
                        );
                        self.glyph(xx + n - 25, yy + n - 26, g::PLAY, 16, 0);
                    }
                    self.text(xx, yy + n + 7, n - spare, 22, &t.name, 15, 600, WHITE, 0);
                    self.text(xx, yy + n + 30, n - spare, 21, &t.artist, 13, 400, DIM, 0);
                    self.zone(xx, yy, n, n + 53, act);
                    if dots {
                        self.track_dots(xx + n - 16, yy + n + 28, source, hot);
                    }
                } else {
                    let yy = next + 38 + i as i32 * ROW;
                    if hot {
                        self.fill(x - 4, yy - 3, w + 8, 58, 6, 0x252525);
                    }
                    self.cover(a, x, yy, 48, &t.cover, i + 1);
                    self.text(x + 60, yy, w - 60 - spare, 25, &t.name, 15, 600, WHITE, 0);
                    self.text(
                        x + 60,
                        yy + 25,
                        w - 60 - spare,
                        21,
                        &t.artist,
                        13,
                        400,
                        DIM,
                        0,
                    );
                    self.zone(x, yy, w, 54, act);
                    if dots {
                        self.track_dots(x + w - 16, yy + 24, source, hot);
                    }
                }
            }
        }
        // Restreindre les zones de clic au contenu visible, hors en-tête fixe.
        let bounds = self.rect(start, TOP + HEADER, width, visible - HEADER);
        let mut kept = hit_start;
        for i in hit_start..self.hits.len() {
            let mut hit = self.hits[i];
            hit.rect.top = hit.rect.top.max(bounds.top);
            hit.rect.bottom = hit.rect.bottom.min(bounds.bottom);
            if hit.rect.top < hit.rect.bottom {
                self.hits[kept] = hit;
                kept += 1;
            }
        }
        self.hits.truncate(kept);
        // L'en-tête devient opaque sur les 32 premiers pixels de défilement.
        let progress = offset.min(32) as u32;
        if progress > 0 {
            let header = ((255 * progress / 32) << 24) | crate::glass::ink(BG);
            render::overlay(
                self.dc,
                self.rect(start, TOP, width, HEADER),
                header,
                header,
            );
            render::overlay(
                self.dc,
                self.rect(start, TOP + HEADER, width, 16),
                (153 * progress / 32) << 24,
                0,
            );
        }
        let hovered = a.hot_scroll == Some(Handle::Now);
        let shift = if hovered { 28 } else { 0 };
        let mode = portrait || (hovered && image.is_some());
        let spare = if mode { 40 } else { 0 };
        self.text(
            x + shift,
            TOP + 16,
            w - shift - spare,
            32,
            title,
            16,
            700,
            WHITE,
            0,
        );
        if hovered {
            self.icon(x + 8, TOP + 32, g::FORWARD, 16, Action::Panel, false);
        }
        if mode {
            let center = x + w - 16;
            let action = if portrait {
                Action::Portrait
            } else {
                Action::ArtMode
            };
            if self.hover == Some(action) && !portrait {
                self.fill(center - 16, TOP + 16, 32, 32, 16, 0x303030);
            }
            self.icon(
                center,
                TOP + 32,
                if portrait || immersive {
                    g::RESTORE
                } else {
                    g::EXPAND
                },
                16,
                action,
                false,
            );
        }
        self.now_corners(start, width, visible);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portrait_fits_and_returns_to_previous_layout() {
        let mut a = App::new(false);
        a.act(Action::Demo, 0, None);
        a.player.item.name = "Test".into();
        let original = a.immersive;
        a.act(Action::Portrait, 0, None);
        assert!(a.panel && a.portrait);
        for (width, h) in [(280, 716), (420, 390), (384, 674)] {
            let l = panel_layout(&a, width, h);
            assert_eq!(l.card, h);
            assert_eq!(l.title + 79, h);
            assert!(l.end > h + l.card_h);
        }
        a.act(Action::Portrait, 0, None);
        assert!(!a.portrait && a.immersive == original);
    }
    #[test]
    fn panel_dimensions() {
        let mut p = Player::default();
        p.item.name = "Test".into();
        p.queue = vec![p.item.clone(); 4];
        let l = Layout::new(420, &p, true);
        assert_eq!(l.inner, 388);
        assert_eq!(l.title, 468);
        assert_eq!(l.card, 547);
        assert_eq!(l.card_h, 177);
        assert_eq!(l.tile, 186);
        let bare = Layout::new(420, &p, false);
        assert_eq!((bare.next, bare.card_h), (l.card, 0));
        assert_eq!(l.end - bare.end, 177 + PAD);
        assert_eq!(Layout::new(351, &p, true).columns, 1);
        assert_eq!(Layout::new(352, &p, true).columns, 2);
        for width in 280..=420 {
            let l = Layout::new(width, &p, true);
            assert_eq!(l.title, HEADER + width - PAD);
            assert_eq!(l.card, l.title + 79);
            assert!(l.end > l.next + 38);
            assert!(l.columns * l.tile + (l.columns - 1) * PAD <= l.inner);
        }
    }
    #[test]
    fn backdrop_keeps_the_center_and_shades_both_ends() {
        let art = Art::new(96, vec![WHITE; 96 * 96]);
        let backdrop = Backdrop::new(&art, 360, None).unwrap();
        let sample = |percent| unsafe {
            crate::platform::sys::Graphics::Gdi::GetPixel(
                backdrop.image.dc,
                180,
                640 * percent / 100,
            ) & 255
        };
        assert!(sample(0) < 80);
        assert_eq!(sample(40), 255);
        assert!(sample(72) < 80);
        assert_eq!(sample(95), BG & 255);
    }
    #[test]
    fn immersive_cover_preserves_both_edges() {
        let art = Art::new(
            320,
            (0..320 * 320)
                .map(|i| match i % 320 {
                    0..=15 => 0xff0000,
                    304..=319 => 0x0000ff,
                    _ => 0,
                })
                .collect(),
        );
        for height in [None, Some(447)] {
            let b = Backdrop::new(&art, 320, height).unwrap();
            unsafe {
                crate::platform::sys::Graphics::Gdi::GdiFlush();
                assert_eq!(*b.image.bits.add(160 * 320 + 5), 0xffff0000);
                assert_eq!(*b.image.bits.add(160 * 320 + 315), 0xff0000ff);
            }
        }
    }
    #[test]
    fn glass_fades_to_clear_before_album() {
        let art = Art::new(96, vec![WHITE; 96 * 96]);
        for width in [280, 301, 420] {
            let height = Layout::new(width, &Player::default(), true).card;
            let backdrop = Backdrop::new(&art, width, Some(height)).unwrap();
            let sample =
                |y: i32| unsafe { *backdrop.image.bits.add((y * width + width / 2) as usize) };
            assert_eq!(sample(height / 2), 0xffffffff);
            let mut last = 255;
            for y in height * 65 / 100..height {
                let [b, g, r, a] = sample(y).to_le_bytes();
                assert!(a <= last && b.max(g).max(r) <= a);
                last = a;
            }
            assert_eq!(sample(height - 1), 0);
        }
    }
    #[test]
    fn neutral_artwork_tint() {
        for color in [0x000000, 0xcccccc, 0xffffff] {
            assert_eq!(tint(&Art::new(1, vec![color])), 0x303030);
        }
    }
}
