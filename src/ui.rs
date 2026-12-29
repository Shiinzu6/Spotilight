use crate::langue::tr;
use crate::platform::sys::{Foundation::RECT, Graphics::Gdi::*};
use crate::{
    app::{Action, Action::*, App},
    player::clock,
};
use crate::{catalog::View, icons as g, layout::TOP, panels::Pane};
pub const W: i32 = 1400;
pub const H: i32 = 890;
/// Place des boutons de fenêtre : à gauche sur Mac, à droite sous Windows.
pub(crate) const LEAD: i32 = if cfg!(target_os = "macos") { 72 } else { 0 };
pub(crate) const TRAIL: i32 = if cfg!(target_os = "macos") { 0 } else { 126 };
/// Largeur du bouton de mise à jour, fixe pour ne pas bouger avec son texte.
const UPDATE: i32 = 112;
pub(crate) const BG: u32 = 0x000000;
pub(crate) const CARD: u32 = 0x121212;
pub(crate) const HOVER: u32 = 0x292929;
pub(crate) const LINE: u32 = 0x373737;
pub(crate) const TEXT: u32 = 0xffffff;
pub(crate) const DIM: u32 = 0xb3b3b3;
pub(crate) const ACCENT: u32 = 0x1ed760;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
#[derive(Copy, Clone)]
pub struct Hit {
    pub rect: RECT,
    pub action: Action,
}
impl Hit {
    pub fn hit(&self, x: i32, y: i32) -> bool {
        x >= self.rect.left && x < self.rect.right && y >= self.rect.top && y < self.rect.bottom
    }
    pub fn pct(&self, x: i32) -> u64 {
        let w = (self.rect.right - self.rect.left).max(2);
        let scale = if self.action == Seek {
            crate::player::SEEK_SCALE
        } else if self.action == PastelHue {
            360
        } else {
            100
        };
        ((x - self.rect.left).clamp(0, w - 1) as u64 * scale + (w - 1) as u64 / 2) / (w - 1) as u64
    }
}

pub struct Canvas {
    pub dc: HDC,
    pub w: i32,
    pub h: i32,
    pub scale: f32,
    pub hover: Option<Action>,
    pub hits: Vec<Hit>,
}
/// Largeur maximale de l'état, en bas à droite.
const STATUS: i32 = 173;
/// Mémoire en mégaoctets décimaux, l'unité affichée par le système.
pub(crate) fn megabytes(bytes: usize) -> String {
    trf!("{n} Mo", n = (bytes + 500_000) / 1_000_000)
}

impl Canvas {
    pub(crate) fn px(&self, n: i32) -> i32 {
        (n as f32 * self.scale).round() as i32
    }
    pub(crate) fn rect(&self, x: i32, y: i32, w: i32, h: i32) -> RECT {
        RECT {
            left: self.px(x),
            top: self.px(y),
            right: self.px(x + w),
            bottom: self.px(y + h),
        }
    }
    pub(crate) fn zone(&mut self, x: i32, y: i32, w: i32, h: i32, a: Action) {
        self.hits.push(Hit {
            rect: self.rect(x, y, w, h),
            action: a,
        });
    }
    pub(crate) fn fill(&self, x: i32, y: i32, w: i32, h: i32, r: i32, c: u32) {
        self.swatch(x, y, w, h, r, crate::glass::ink(c));
    }
    pub(crate) fn swatch(&self, x: i32, y: i32, w: i32, h: i32, r: i32, color: u32) {
        crate::render::fill(self.dc, self.rect(x, y, w, h), self.px(r), color)
    }
    pub(crate) fn clipped(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        paint: impl FnOnce(&mut Self),
    ) {
        let r = self.rect(x, y, w, h);
        let first = self.hits.len();
        let id = unsafe { SaveDC(self.dc) };
        if id == 0 {
            return;
        }
        unsafe {
            IntersectClipRect(self.dc, r.left, r.top, r.right, r.bottom);
        }
        paint(self);
        unsafe {
            RestoreDC(self.dc, id);
        }
        for hit in &mut self.hits[first..] {
            let b = &mut hit.rect;
            b.left = b.left.max(r.left);
            b.top = b.top.max(r.top);
            b.right = b.right.min(r.right);
            b.bottom = b.bottom.min(r.bottom);
        }
        self.hits
            .retain(|hit| hit.rect.top < hit.rect.bottom && hit.rect.left < hit.rect.right);
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn text(
        &self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        s: &str,
        size: i32,
        weight: u32,
        c: u32,
        align: u32,
    ) {
        crate::lettering::paint(
            self.dc,
            self.rect(x, y, w, h),
            s,
            self.px(size),
            (size, weight),
            crate::glass::ink(c),
            align,
        );
    }
    pub(crate) fn text_faded(
        &self,
        [x, y, w, h]: [i32; 4],
        s: &str,
        (size, weight): (i32, u32),
        c: u32,
        opacity: u8,
    ) {
        match opacity {
            0 => {}
            255 => self.text(x, y, w, h, s, size, weight, c, 0),
            _ => crate::lettering::paint_faded(
                self.dc,
                self.rect(x, y, w, h),
                s,
                self.px(size),
                (size, weight),
                crate::glass::ink(c),
                opacity,
            ),
        }
    }
    /// Dessine un groupe entier à une opacité donnée. À moitié effacé, il ne se clique plus.
    pub(crate) fn faded(&mut self, area: RECT, opacity: i32, paint: impl FnOnce(&mut Self)) {
        if opacity >= 255 {
            paint(self);
        } else if opacity > 0 {
            let first = self.hits.len();
            crate::render::faded(self.dc, area, opacity as u32, || paint(self));
            if opacity < 128 {
                self.hits.truncate(first);
            }
        }
    }
    pub(crate) fn label(&self, x: i32, y: i32, w: i32, h: i32, s: &str) {
        self.text(x, y, w, h, s, 14, 400, DIM, 0)
    }
    pub(crate) fn music_link(&mut self, bounds: [i32; 4], s: &str, size: i32, action: Action) {
        let [x, y, w, h] = bounds;
        if s.is_empty() || w <= 0 {
            return;
        }
        let hot = self.hover == Some(action);
        let pixels = crate::lettering::paint(
            self.dc,
            self.rect(x, y, w, h),
            s,
            self.px(size),
            (size, 400),
            if hot {
                TEXT
            } else if crate::glass::pastel().is_some()
                || cfg!(target_os = "macos") && crate::glass::enabled()
            {
                crate::glass::ink(DIM)
            } else {
                DIM
            },
            0,
        );
        let len = if pixels == 0 {
            w.min(s.chars().count() as i32 * size / 2 + 4)
        } else {
            ((pixels as f32 / self.scale).ceil() as i32).clamp(0, w)
        };
        if len > 0 {
            if hot {
                self.fill(x, y + (h + size) / 2, len, 1, 0, TEXT);
            }
            self.zone(x, y, len, h, action);
        }
    }
    pub(crate) fn button(&mut self, x: i32, y: i32, w: i32, s: &str, a: Action, green: bool) {
        let hot = self.hover == Some(a);
        let bg = match (green, hot) {
            (true, true) => 0x3be477,
            (true, false) => ACCENT,
            (false, true) => 0x444444,
            _ => 0x2a2a2a,
        };
        self.fill(x, y, w, 38, 19, bg);
        self.text(
            x,
            y,
            w,
            38,
            s,
            14,
            700,
            if green { BG } else { TEXT },
            DT_CENTER,
        );
        self.zone(x, y, w, 38, a);
    }
    pub(crate) fn picture(&self, x: i32, y: i32, n: i32, art: &crate::art::Art) {
        crate::render::picture(
            self.dc,
            self.rect(x, y, n, n),
            self.px(if n > 265 { 7 } else { 4 }),
            art,
        )
    }
    pub(crate) fn gradient(&self, x: i32, y: i32, w: i32, h: i32, top: u32, bottom: u32) {
        if crate::glass::enabled() {
            if top == bottom {
                self.fill(x, y, w, h, 0, 0x222222);
            }
            return;
        }
        let (top, bottom) = crate::glass::banner_colors(top, bottom);
        crate::render::gradient(
            self.dc,
            self.rect(x, y, w, h),
            if y == 63 || y == 64 { self.px(8) } else { 0 },
            top,
            bottom,
        )
    }
    pub(crate) fn bar(&mut self, x: i32, y: i32, w: i32, percent: u64, a: Action) {
        let scale = if a == Seek {
            crate::player::SEEK_SCALE
        } else {
            100
        };
        let n = ((w.max(0) as u64 * percent.min(scale) + scale / 2) / scale) as i32;
        let hot = self.hover == Some(a);
        self.fill(x, y - 2, w, 4, 2, 0x535353);
        self.fill(
            x,
            y - 2,
            n,
            4,
            2,
            if hot || crate::glass::glass_pastel() {
                ACCENT
            } else {
                TEXT
            },
        );
        if hot {
            self.fill(x + n - 6, y - 6, 12, 12, 6, TEXT);
        }
        self.zone(x, y - 11, w, 22, a);
    }

    pub(crate) fn glyph(&self, x: i32, y: i32, id: usize, size: i32, color: u32) {
        crate::render::glyph(
            self.dc,
            self.px(x),
            self.px(y),
            id,
            self.px(size),
            size,
            crate::glass::ink(color),
        )
    }
    pub(crate) fn icon(&mut self, x: i32, y: i32, id: usize, size: i32, act: Action, on: bool) {
        let hot = self.hover == Some(act);
        self.glyph(
            x,
            y,
            id,
            size + i32::from(hot),
            if on || hot && crate::glass::glass_pastel() {
                ACCENT
            } else if hot {
                TEXT
            } else {
                DIM
            },
        );
        self.zone(x - 16, y - 16, 32, 32, act);
    }
    /// Même cible sur toute la ligne, y compris si le pointeur arrive directement sur les points.
    pub(crate) fn track_dots(
        &mut self,
        x: i32,
        y: i32,
        source: crate::track_menu::Source,
        hot: bool,
    ) {
        let action = TrackDots(source);
        let over = self.hover == Some(action);
        if over || hot {
            if over {
                self.fill(x - 14, y - 14, 28, 28, 14, 0x424242);
            }
            self.glyph(
                x,
                y,
                g::MORE,
                if over { 19 } else { 18 },
                if over && crate::glass::glass_pastel() {
                    ACCENT
                } else {
                    TEXT
                },
            );
        }
        self.zone(x - 16, y - 16, 32, 32, action);
    }
    pub(crate) fn heart(&self, a: &App, x: i32, y: i32, n: i32) {
        if let Some(accent) = crate::glass::pastel() {
            self.swatch(x, y, n, n, (n / 13).clamp(4, 16), accent);
            self.glyph(x + n / 2, y + n / 2, g::HEART, n * 35 / 100, BG);
            return;
        } else if crate::glass::enabled() {
            self.fill(x, y, n, n, (n / 10).clamp(4, 18), 0x202020);
            crate::render::rim(
                self.dc,
                self.rect(x, y, n, n),
                self.px((n / 10).clamp(4, 18)),
            );
        } else {
            self.picture(x, y, n, &a.library.liked);
        }
        self.glyph(x + n / 2, y + n / 2, g::HEART, n * 35 / 100, TEXT);
    }
    pub(crate) fn blend_cover(&self, a: &App, x: i32, y: i32, n: i32, url: &str) {
        if !url.is_empty() && a.library.loaded(url) {
            self.cover(a, x, y, n, url, 1);
            return;
        }
        self.fill(x, y, n, n, 5, 0x211425);
        let d = n * 47 / 100;
        self.fill(x + n * 35 / 100, y + n * 18 / 100, d, d, d / 2, 0xf8486d);
        self.fill(x + n * 17 / 100, y + n * 36 / 100, d, d, d / 2, 0xb42b60);
        if n >= 90 {
            self.text(
                x + n / 12,
                y + n * 82 / 100,
                n * 8 / 10,
                n / 6,
                "Blend",
                n / 10,
                800,
                TEXT,
                0,
            );
        }
    }
    pub(crate) fn cover(&self, a: &App, x: i32, y: i32, n: i32, url: &str, index: usize) {
        if a.demo || !url.is_empty() && a.library.loaded(url) {
            self.picture(x, y, n, a.library.get(url, index));
        } else {
            self.fill(x, y, n, n, 4, 0x262626);
            self.glyph(
                x + n / 2,
                y + n / 2,
                g::NOTE,
                (n / 3).clamp(15, 66),
                0x8c8c8c,
            );
        }
    }
    fn backdrop(&self, a: &App, left: i32) {
        let w = self.w;

        self.fill(
            0,
            0,
            w,
            self.h,
            0,
            if crate::glass::enabled() {
                0x010101
            } else {
                BG
            },
        );
        if crate::glass::enabled() {
            let p = crate::layout::Panes::at(a, w, self.h);
            for (x, n) in [(7, left - 15), (left, p.end - left), (p.end + 8, p.right)] {
                if n > 0 {
                    self.fill(x - 2, TOP + 1, n + 4, p.bottom - TOP + 3, 10, 0x090909);
                    self.fill(x - 1, TOP + 1, n + 2, p.bottom - TOP + 1, 9, 0x080808);
                }
            }
        }
    }
    // Snap the window strokes once at device resolution. Leave both interiors
    // untouched so the desktop remains visible through the glass.
    fn caption_icon(&self, center: i32, action: Action, maximized: bool) {
        let side = self.px(10).max(7);
        let stroke = self.px(1).max(1);
        let x = self.px(center) - side / 2;
        let y = self.px(31) - side / 2;
        let line = |left, top, w, h| {
            crate::render::fill(
                self.dc,
                RECT {
                    left,
                    top,
                    right: left + w,
                    bottom: top + h,
                },
                0,
                TEXT,
            );
        };
        match action {
            Minimize => line(x, self.px(31), side, stroke),
            Maximize => {
                let offset = if maximized {
                    self.px(2).max(2 * stroke)
                } else {
                    0
                };
                let n = side - offset;
                if maximized {
                    line(x + offset, y, n, stroke);
                    line(x + side - stroke, y, stroke, n);
                    line(x + offset, y, stroke, offset);
                    line(x + n, y + n - stroke, offset, stroke);
                }
                line(x, y + offset, n, stroke);
                line(x, y + side - stroke, n, stroke);
                line(x, y + offset, stroke, n);
                line(x + n - stroke, y + offset, stroke, n);
            }
            _ => self.glyph(center, 31, g::CLOSE, 14, TEXT),
        }
    }
    /// Champ de recherche de l'en-tête : bord gauche et largeur.
    /// Il se resserre pour laisser sa place au bouton de mise à jour.
    pub(crate) fn search_field(&self, a: &App) -> (i32, i32) {
        let width = (self.w - 560).clamp(236, 474);
        let shift = if TRAIL > 0 { (900 - self.w).max(0) } else { 0 };
        let x = (self.w - width) / 2 + 28 - shift;
        if !a.updater.offered() {
            return (x, width);
        }
        (x, width.min(self.update_right() - UPDATE - 12 - x))
    }
    /// Bord droit du bouton de mise à jour, avant les icônes de l'en-tête.
    fn update_right(&self) -> i32 {
        self.w - TRAIL - if self.w >= 1040 { 158 } else { 118 }
    }
    /// Présent seulement si une version plus récente attend.
    fn update_button(&mut self, a: &App, right: i32) {
        if !a.updater.offered() {
            return;
        }
        let x = right - UPDATE;
        let hot = self.hover == Some(Update) && !a.updating();
        let back = if hot { 0x444444 } else { 0x2a2a2a };
        self.fill(x, 15, UPDATE, 32, 16, back);
        let label = a.update_label();
        self.text(x, 15, UPDATE, 32, &label, 13, 700, TEXT, DT_CENTER);
        self.zone(x, 15, UPDATE, 32, Update);
    }
    pub(crate) fn shell(&mut self, a: &App, left: i32) {
        let w = self.w;
        self.backdrop(a, left);
        self.icon(
            LEAD + 35,
            31,
            g::MORE,
            22,
            if a.prefs || a.demo || a.jam_open || a.view == View::Preferences {
                Back
            } else {
                Settings
            },
            false,
        );
        for (x, id, act, available) in [
            (LEAD + 82, g::BACK, NavBack, !a.previous.is_empty()),
            (LEAD + 116, g::FORWARD, NavNext, !a.forward.is_empty()),
        ] {
            let hot = available && self.hover == Some(act);
            if hot {
                self.fill(x - 15, 16, 30, 30, 15, HOVER);
            }
            self.glyph(
                x,
                31,
                id,
                24,
                if !available {
                    if crate::glass::enabled() {
                        0xadadad
                    } else {
                        0x777777
                    }
                } else if hot || crate::glass::enabled() {
                    TEXT
                } else {
                    DIM
                },
            );
            if available {
                self.zone(x - 15, 11, 30, 40, act);
            }
        }
        let (x, width) = self.search_field(a);
        let enabled = a.ready() && !a.prefs && a.view != View::Login;
        self.fill(
            x - 56,
            7,
            48,
            48,
            24,
            if self.hover == Some(Home) {
                HOVER
            } else {
                0x1f1f1f
            },
        );
        self.icon(x - 32, 31, g::HOME, 24, Home, false);
        let focused = enabled && a.online.focus;
        let hot = matches!(self.hover, Some(Global | ClearGlobal)) && enabled;
        if crate::glass::enabled() {
            if focused || hot {
                let bounds = self.rect(x, 7, width, 48);
                let radius = (bounds.bottom - bounds.top) / 2;
                crate::render::rim(self.dc, bounds, radius);
                if focused {
                    crate::render::rim(self.dc, bounds, radius);
                }
            }
        } else if focused {
            self.fill(x - 1, 6, width + 2, 50, 25, TEXT);
        } else if self.hover == Some(Global) {
            self.fill(x - 1, 6, width + 2, 50, 25, 0x555555);
        }
        self.fill(
            x,
            7,
            width,
            48,
            24,
            if focused || hot { HOVER } else { 0x1f1f1f },
        );
        self.glyph(
            x + 23,
            31,
            g::SEARCH,
            22,
            if focused || hot { TEXT } else { DIM },
        );
        let prompt = if !enabled {
            tr("Ta bibliothèque Spotify")
        } else if width > 388 {
            tr("Que souhaitez-vous écouter ou regarder ?")
        } else {
            tr("Rechercher sur Spotify")
        };
        self.search_text(
            a,
            self.rect(x + 45, 7, width - 113, 48),
            if enabled { &a.online.text } else { "" },
            prompt,
            16,
            focused,
        );
        self.fill(
            x + width - 52,
            18,
            1,
            26,
            0,
            if crate::glass::enabled() {
                0x444444
            } else {
                0x717171
            },
        );
        if enabled {
            self.zone(x, 7, width - 53, 48, Global);
            self.icon(
                x + width - 27,
                31,
                if a.online.text.is_empty() {
                    g::BROWSE
                } else {
                    g::CLOSE
                },
                22,
                if a.online.text.is_empty() {
                    Paste
                } else {
                    ClearGlobal
                },
                false,
            );
        } else {
            self.icon(x + width - 27, 31, g::SPOTIFY, 22, OpenDesktop, false);
        }
        self.update_button(a, self.update_right());
        if w >= 1040 {
            self.icon(
                w - TRAIL - 136,
                31,
                g::HISTORY,
                17,
                History,
                a.panel && a.pane == Pane::History,
            );
        }
        self.icon(w - TRAIL - 96, 31, g::FRIENDS, 18, Jam, a.jam_open);
        let profile = if a.ready() { ProfileMenu } else { Settings };
        let hot = self.hover == Some(profile);
        self.fill(
            w - TRAIL - 72,
            7,
            48,
            48,
            24,
            if hot { HOVER } else { 0x202020 },
        );
        let avatar = a.web.avatar();
        if !a.demo && !avatar.is_empty() && a.library.loaded(avatar) {
            let radius = if hot { 18 } else { 17 };
            crate::render::picture(
                self.dc,
                self.rect(w - TRAIL - 48 - radius, 31 - radius, radius * 2, radius * 2),
                self.px(radius),
                a.library.get(avatar, 0),
            );
        } else {
            self.fill(w - TRAIL - 64, 15, 32, 32, 16, 0x373737);
            self.glyph(
                w - TRAIL - 48,
                31,
                g::PERSON,
                18 + i32::from(hot),
                if a.web.connected && !a.demo {
                    ACCENT
                } else if hot {
                    TEXT
                } else {
                    DIM
                },
            );
        }
        self.zone(w - TRAIL - 72, 7, 48, 48, profile);
        self.window_buttons(a);
        self.sidebar(a, left);
    }
    fn window_buttons(&mut self, a: &App) {
        // Le Mac dessine ses propres boutons à gauche.
        if cfg!(target_os = "macos") {
            return;
        }
        use Action::*;
        let w = self.w;
        for (center, action) in [(w - 111, Minimize), (w - 66, Maximize), (w - 22, Quit)] {
            if self.hover == Some(action) {
                self.fill(
                    center - 22,
                    0,
                    44,
                    62,
                    0,
                    if action == Quit { 0xc42b1c } else { HOVER },
                );
            }
            self.zone(center - 22, 0, 44, 62, action);
            self.caption_icon(center, action, a.maximized);
        }
    }
    pub(crate) fn page_title(a: &App) -> &str {
        let playlist = if let View::Playlist(i) = a.view {
            a.web.lists.items.get(i)
        } else {
            None
        };
        let title = match a.view {
            View::Results if !a.online.text.is_empty() => &a.online.text,
            View::Results => tr("Titres"),
            View::Likes => tr("Titres likés"),
            View::Lists => tr("Mes playlists"),
            View::Playlist(_) => playlist.map(|l| l.name.as_str()).unwrap_or(tr("Playlist")),
            View::History => tr("Historique"),
            View::Pins => tr("Épinglés"),
            _ => tr("File d’attente"),
        };
        title
    }
    pub(crate) fn hero_title(&self, a: &App, left: i32, end: i32, hh: i32) {
        let x = left + spacing(end - left);
        let n = (hh * 76 / 100).min(232).min((end - left) / 3);
        let origin = 63 - a.page.pos;
        let y = origin + hh - 24 - n;
        let p = &a.player;
        let playlist = if let View::Playlist(i) = a.view {
            a.web.lists.items.get(i)
        } else {
            None
        };
        let likes = a.view == View::Likes;
        let title = Self::page_title(a);
        let tone = match a.view {
            View::Likes => 0x503b9b,
            View::Lists => 0x24584f,
            View::History => 0x314d6b,
            View::Queue => 0x404040,
            View::Pins => 0x52407b,
            _ => 0x694452,
        };
        self.gradient(
            left,
            origin,
            end - left,
            hh,
            tone,
            crate::art::mix(tone, 0x080808, 0.54),
        );
        self.gradient(
            left,
            origin + hh,
            end - left,
            232,
            crate::art::mix(tone, 0x0d0d0d, 0.67),
            CARD,
        );
        if likes {
            self.heart(a, x, y, n);
        } else if let Some(list) = playlist {
            if crate::blends::is(&list.uri) {
                self.blend_cover(a, x, y, n, &list.cover)
            } else {
                self.cover(a, x, y, n, &list.cover, 1);
            }
        } else if a.view == View::Queue && !p.item.name.is_empty() {
            self.cover(a, x, y, n, &p.item.cover, 0);
        } else {
            self.fill(x, y, n, n, 5, 0x282828);
            self.glyph(
                x + n / 2,
                y + n / 2,
                match a.view {
                    View::History => g::HISTORY,
                    View::Pins => g::PIN,
                    View::Lists => g::LIBRARY,
                    View::Results => g::SEARCH,
                    _ => g::QUEUE,
                },
                n / 3,
                0xcdcdcd,
            );
        }
        let t = x + n + spacing(end - left);
        let width = end - t - 20;
        let bottom = y + n;
        let size = (((width as f32 * 1.93) / (title.chars().count().max(1) as f32)) as i32)
            .clamp(22, (n * 42 / 100).clamp(22, 96));
        // Cette règle est réglée sur les titres français. Dans une autre langue,
        // un titre de l'app plus large, comme « Liked Songs », doit rester entier.
        let own = playlist.is_none() && a.view != View::Results;
        let size = if own && crate::langue::actuelle() != crate::langue::Langue::Francais {
            let mut size = size;
            loop {
                let real = crate::lettering::measure(self.dc, title, self.px(size), (size, 900));
                if real < self.px(width) || size <= 22 {
                    break size;
                }
                size = (size - 1).min(size * self.px(width) / real).max(22);
            }
        } else {
            size
        };
        if n > 115 {
            self.text(
                t,
                bottom - size - 78,
                width,
                22,
                if a.web.blend_view(a.view) {
                    "Blend"
                } else if likes && a.web.connected && a.web.local_likes() {
                    if a.web.desktop_backup {
                        tr("Limite Spotify · Copie Spotilight")
                    } else {
                        tr("Limite Spotify · Secours local")
                    }
                } else if likes && a.web.desktop_backup {
                    tr("Copie locale · Spotilight")
                } else if likes && a.web.local_likes() {
                    crate::os!(
                        tr("Spotify Desktop · Sur ce PC"),
                        tr("Spotify Desktop · Sur ce Mac")
                    )
                } else if likes || playlist.is_some() {
                    tr("Playlist")
                } else if a.view == View::Results {
                    tr("Résultats de recherche")
                } else {
                    tr("Bibliothèque")
                },
                13,
                600,
                TEXT,
                0,
            );
        }
        self.text(
            t - 3,
            bottom - size - 51,
            width + 3,
            size + 18,
            title,
            size,
            900,
            TEXT,
            0,
        );
        let data = a.web.data(a.view);
        let count = data.map(|c| c.total).unwrap_or_else(|| {
            if a.favorites {
                a.pins.len()
            } else {
                a.items().len()
            }
        });
        let mut meta = match (a.view, count) {
            (View::Lists, 1) => trf!("{n} playlist", n = count),
            (View::Lists, _) => trf!("{n} playlists", n = count),
            (_, 1) => trf!("{n} titre", n = count),
            _ => trf!("{n} titres", n = count),
        };

        if a.view != View::Lists && !a.favorites && count > 0 && data.is_none_or(|d| !d.more) {
            let time = a.items().iter().map(|t| t.duration / 1000).sum::<u64>() / 60;
            if time > 0 {
                if time >= 60 {
                    meta.push_str(&trf!(", {h} h {min} min", h = time / 60, min = time % 60));
                } else {
                    meta.push_str(&trf!(", {n} min", n = time));
                }
            }
        }
        if let Some(list) = playlist {
            if a.web.blend_view(a.view) && count == 0 {
                meta = tr("Spotify  ·  À synchroniser").into();
            } else {
                meta = format!("{}  ·  {}", list.artist, meta);
            }
        }
        if a.demo && width > 265 {
            meta = trf!("Aperçu   ·   {suite}", suite = meta);
        }
        self.glyph(t + 10, bottom - 12, g::SPOTIFY, 20, TEXT);
        self.text(
            t + 28,
            bottom - 26,
            width - 30,
            26,
            &meta,
            14,
            600,
            0xdddddd,
            0,
        );
    }
    pub(crate) fn play(
        &mut self,
        x: i32,
        y: i32,
        n: i32,
        action: Action,
        paused: bool,
        green: bool,
    ) {
        let r = n / 2 + i32::from(self.hover == Some(action));
        self.fill(
            x - r,
            y - r,
            2 * r,
            2 * r,
            r,
            if green || crate::glass::glass_pastel() {
                if self.hover == Some(action) {
                    0x3be477
                } else {
                    ACCENT
                }
            } else {
                TEXT
            },
        );
        self.glyph(
            x + i32::from(paused),
            y,
            if paused { g::PLAY } else { g::PAUSE },
            n * 44 / 100,
            0,
        );
        self.zone(x - r, y - r, n, n, action);
    }
    pub(crate) fn pill(
        &mut self,
        x: i32,
        y: i32,
        width: i32,
        id: usize,
        title: &str,
        action: Action,
    ) {
        let hot = self.hover == Some(action);
        let strong = hot && crate::glass::glass_pastel();
        let fg = if strong { BG } else { TEXT };
        self.fill(
            x,
            y,
            width,
            32,
            16,
            if strong {
                ACCENT
            } else if hot {
                0x49474f
            } else {
                0x333139
            },
        );
        self.glyph(
            x + 19,
            y + 16,
            id,
            15,
            if !hot && crate::glass::glass_pastel() {
                ACCENT
            } else {
                fg
            },
        );
        self.text(x + 33, y, width - 36, 32, title, 14, 700, fg, 0);
        self.zone(x, y, width, 32, action);
    }
    pub(crate) fn search_text(
        &self,
        a: &App,
        mut r: RECT,
        value: &str,
        hint: &str,
        size: i32,
        focused: bool,
    ) {
        if r.right <= r.left {
            return;
        }
        let font = (size, 400);
        let cursor = self.px(1).max(1);
        let mut cx = r.left;
        if value.is_empty() {
            if focused {
                r.left += self.px(3);
            }
            crate::lettering::paint(
                self.dc,
                r,
                hint,
                self.px(size),
                font,
                crate::glass::ink(DIM),
                DT_LEFT,
            );
        } else if focused {
            r.right -= cursor;
            cx += crate::lettering::edit_text(self.dc, r, value, self.px(size), font, a.select_all);
        } else {
            crate::lettering::paint(self.dc, r, value, self.px(size), font, TEXT, DT_LEFT);
        }
        if focused && a.caret_visible && !a.select_all {
            let h = self.px(size + 4).min(r.bottom - r.top);
            let top = (r.top + r.bottom - h) / 2;
            crate::render::fill(
                self.dc,
                RECT {
                    left: cx,
                    top,
                    right: cx + cursor,
                    bottom: top + h,
                },
                0,
                TEXT,
            );
        }
    }

    fn filter_width(a: &App, full: i32) -> i32 {
        let mut t = a.filter_progress.clamp(0., 1.);
        if crate::glass::enabled() && a.searching {
            let u = t - 1.;
            t = 1. + u * u * (2.15 * u + 1.15);
        }
        32 + ((full - 32) as f32 * t).round() as i32
    }

    fn filter_field(&mut self, a: &App, edge: i32, cy: i32, full: i32) {
        let w = Self::filter_width(a, full);
        let x = edge - w;
        let y = cy - 16;
        let hot = self.hover == Some(Search);
        if w == 32 {
            if hot {
                self.fill(x, y, 32, 32, 16, HOVER);
            }
            self.icon(edge - 16, cy, g::SEARCH, 16, Search, false);
            return;
        }

        let radius = 5 + (11. * (1. - a.filter_progress)).round() as i32;
        let focused = a.searching;
        if crate::glass::enabled() && (focused || hot) {
            crate::render::rim(
                self.dc,
                self.rect(x - 1, y - 1, w + 2, 34),
                self.px(radius + 1),
            );
        } else if focused || hot {
            self.fill(
                x - 1,
                y - 1,
                w + 2,
                34,
                radius + 1,
                if focused { 0xe6e6e6 } else { 0x777777 },
            );
        }
        self.fill(
            x,
            y,
            w,
            32,
            radius,
            if focused || hot { 0x363636 } else { HOVER },
        );
        self.glyph(x + 16, cy, g::SEARCH, 16, if focused { TEXT } else { DIM });

        let clear = !a.query.is_empty() && w >= 74;
        let reserve = if clear { 30 } else { 6 };
        let available = w - reserve - 30;
        if available > 1 {
            let hint = if full < 113 {
                tr("Filtrer")
            } else if full < 176 {
                tr("Rechercher")
            } else {
                tr("Filtrer cette playlist")
            };
            if a.query.is_empty() && w < full {
                // Révéler le texte en même temps que le champ, sans points de suspension mobiles.
                self.clipped(x + 30, y, available, 32, |canvas| {
                    canvas.search_text(
                        a,
                        canvas.rect(x + 30, y, full - 36, 32),
                        "",
                        hint,
                        13,
                        focused,
                    );
                });
            } else {
                self.search_text(
                    a,
                    self.rect(x + 30, y, available, 32),
                    &a.query,
                    hint,
                    13,
                    focused,
                );
            }
        }
        self.zone(x, y, w - if clear { 28 } else { 0 }, 32, Search);
        if clear {
            self.glyph(
                edge - 14,
                cy,
                g::CLOSE,
                13,
                if self.hover == Some(Clear) { TEXT } else { DIM },
            );
            self.zone(edge - 28, y, 28, 32, Clear);
        }
    }
    pub(crate) fn tracks(&mut self, a: &App, left: i32, end: i32) {
        let sticky = crate::layout::first_row(self.h) - a.page.pos - 48 <= 123;
        let y = if sticky { 155 } else { 63 };
        self.clipped(left, y, end - left, self.h - 111 - y, |canvas| {
            canvas.track_content(a, left, end)
        });
        if sticky {
            let x = left + spacing(end - left);
            let color = if a.view == View::Likes {
                0x2d2058
            } else {
                0x242424
            };
            // Rows are clipped below the header. Keep the rounded glass underneath.
            if !crate::glass::enabled() {
                self.gradient(left, 63, end - left, 60, color, color);
            }
            if a.view == View::Lists {
                self.icon(x + 21, 93, g::REFRESH, 24, Refresh, false);
            } else {
                self.play(
                    x + 21,
                    93,
                    42,
                    if a.view == View::Queue {
                        Play
                    } else {
                        StartList
                    },
                    a.view != View::Queue || !a.player.playing(),
                    true,
                );
            }
            let filter_max = (end - left - 180).clamp(115, 210);
            self.text(
                x + 58,
                63,
                end - x - 94 - Self::filter_width(a, filter_max),
                60,
                Self::page_title(a),
                24,
                800,
                TEXT,
                0,
            );
            self.filter_field(a, end - 24, 93, filter_max);
            if !crate::glass::enabled() {
                self.fill(left, 123, end - left, 32, 0, 0x1b1b1b);
            }
            self.table_head(a, left, end, 123);
        }
    }
    fn contributors(&self, a: &App, blend: &str, song: &str, x: i32, center: i32) {
        let mut members = a.web.blends.contributors(blend, song);
        let mut dx = x;
        let size = if a.dense { 20 } else { 24 };
        let y = center - size / 2;
        for member in members.by_ref().take(3) {
            self.fill(dx - 1, y - 1, size + 2, size + 2, size / 2 + 1, 0x191919);
            if !member.image.is_empty() && a.library.loaded(&member.image) {
                crate::render::picture(
                    self.dc,
                    self.rect(dx, y, size, size),
                    self.px(size / 2),
                    a.library.get(&member.image, 0),
                );
            } else {
                self.fill(dx, y, size, size, size / 2, 0x454545);
                if member.initial.is_empty() {
                    self.glyph(dx + size / 2, center, g::PERSON, 13, DIM);
                } else {
                    self.text(dx, y, size, size, &member.initial, 12, 600, TEXT, DT_CENTER);
                }
            }
            dx += size - 5;
        }
        let extra = members.count();
        if extra > 0 {
            self.text(dx + 7, y, 22, size, &format!("+{extra}"), 12, 500, DIM, 0);
        }
        if dx == x {
            self.text(dx, y, 36, size, "—", 14, 400, DIM, 0);
        }
    }
    pub(crate) fn table_head(&self, a: &App, left: i32, end: i32, top: i32) {
        let x = left + spacing(end - left);
        let width = end - left - 2 * spacing(end - left);
        let lists = a.view == View::Lists;
        let playlist = matches!(a.view, View::Playlist(_));
        let columns = TrackColumns::new(a, x, end, width, playlist);
        let TrackColumns {
            ax,
            dx,
            date,
            show_album,
            blend,
        } = columns;
        self.text(x + 12, top, 27, 24, "#", 15, 400, DIM, DT_CENTER);
        self.label(x + 49, top, 146, 24, tr("Titre"));
        if show_album {
            self.label(
                ax,
                top,
                125,
                24,
                if lists { tr("Contenu") } else { tr("Album") },
            );
        }
        if date {
            self.label(dx, top, 144, 24, tr("Date d’ajout"));
        } else if blend.is_some() {
            self.label(dx, top, 100, 24, tr("Ajouté par"));
        }
        self.glyph(end - 81, top + 12, g::CLOCK, 16, DIM);
    }
    pub(crate) fn track_content(&mut self, a: &App, left: i32, end: i32) {
        let x = left + spacing(end - left);
        let width = end - x - spacing(end - left);
        let hh = crate::layout::hero(self.h);
        let y = 63 + hh - a.page.pos;
        let list = a.visible(0);
        if a.page.pos < hh + 232 {
            self.hero_title(a, left, end, hh);
        }
        let center = y + if self.h < 735 { 35 } else { 51 };
        let big = if self.h < 735 { 46 } else { 56 };
        let playlist = matches!(a.view, View::Playlist(_));
        let lists = a.view == View::Lists;
        if lists {
            self.icon(x + 25, center, g::REFRESH, 28, Refresh, false);
        } else {
            self.play(
                x + 28,
                center,
                big,
                if a.view == View::Queue {
                    Play
                } else {
                    StartList
                },
                a.view != View::Queue || !a.player.playing(),
                true,
            );
            self.icon(x + 96, center, g::SHUFFLE, 30, Shuffle, a.shuffling());
            if a.web.data(a.view).is_some() {
                self.icon(x + 152, center, g::REFRESH, 26, Refresh, false);
            } else {
                self.icon(x + 152, center, g::LINK, 23, Paste, false);
            }
        }
        self.filter_field(a, end - 116, center, (end - left - 328).clamp(76, 188));
        self.text(
            end - 113,
            center - 16,
            65,
            32,
            if a.dense { tr("Compact") } else { tr("Liste") },
            13,
            600,
            if self.hover == Some(Density) {
                TEXT
            } else {
                DIM
            },
            DT_RIGHT,
        );
        self.zone(end - 114, center - 16, 68, 32, Density);
        self.icon(end - 32, center, g::LIST, 16, Density, a.dense);
        let chips = y + crate::layout::gap(self.h);
        let data = a.web.data(a.view);
        let loading = !a.web.background && a.web.pending == Some(a.view)
            || a.view == View::Results && a.online.waiting;
        let err = a.web.error == Some(a.view) && data.is_none_or(|d| d.fetched == 0);
        self.pill(x, chips, 90, g::FILTER, tr("Filtrer"), Search);
        let order = match a.sort {
            1 => tr("Titre"),
            2 => tr("Inversé"),
            _ => tr("Trier"),
        };
        // Un mot un peu plus long, comme « Reverse », élargit son bouton.
        let real = crate::lettering::measure(self.dc, order, self.px(14), (14, 700));
        let room = ((real as f32 / self.scale).ceil() as i32 + 41 - 94).clamp(0, 6);
        self.pill(x + 98, chips, 94 + room, g::SORT, order, Sort);
        if width >= 475 || !(loading || a.load_all || data.is_some_and(|d| d.more && !err)) {
            self.pill(x + 200 + room, chips, 106, g::PIN, tr("Épinglés"), Pins);
        }
        if width > 595 {
            self.pill(x + 314 + room, chips, 78, g::FRIENDS, tr("Jam"), Jam);
        }
        if let Some(data) = data {
            if a.load_all {
                self.pill(end - 159, chips, 135, g::PAUSE, tr("Interrompre"), More);
            } else if loading {
                self.text(
                    end - 166,
                    chips,
                    137,
                    32,
                    tr("Chargement…"),
                    13,
                    500,
                    DIM,
                    DT_RIGHT,
                );
            } else if data.more && !err {
                self.pill(end - 159, chips, 135, g::DOWN, tr("Tout charger"), More);
            }
        }
        let top = chips + 48;
        let columns = TrackColumns::new(a, x, end, width, playlist);
        let TrackColumns {
            ax,
            dx,
            date,
            show_album,
            blend,
        } = columns;
        if top > 123 {
            self.table_head(a, left, end, top);
            self.fill(x, top + 30, width, 1, 0, LINE);
        }
        let y = top + 48;
        let n = a.row_count();
        if err {
            self.text(x, y, width - 110, 34, &a.web.message, 14, 500, 0xffcfad, 0);
            if a.view == View::Likes && a.web.local_likes() {
                self.button(end - 125, y, 100, tr("Actualiser"), Refresh, false);
            } else {
                self.button(end - 125, y, 100, tr("Compte"), Go(View::Login), false);
            }
            return;
        }
        if n == 0 {
            let msg = if a.web.blend_view(a.view) && a.query.is_empty() {
                tr("Lance le Blend sur Spotilight pour afficher les titres ici.")
            } else if loading || a.web.pending.is_some() && data.is_some() {
                if a.view == View::Likes && a.web.local_likes() {
                    tr("Lecture du cache Spotify Desktop…")
                } else {
                    tr("Chargement depuis Spotify…")
                }
            } else if a.view == View::Results {
                tr("Aucun morceau trouvé.")
            } else if !a.query.is_empty()
                && data.is_some_and(|d| d.more)
                && matches!(a.view, View::Likes | View::Playlist(_))
                && !err
            {
                tr("Recherche dans les titres suivants…")
            } else if !a.query.is_empty() {
                tr("Aucun résultat dans les titres chargés.")
            } else if a.favorites {
                tr("Utilise la punaise pour mémoriser le titre en cours sur ton PC.")
            } else if a.view == View::Queue {
                crate::os!(
                    tr("La file est vide. Colle un lien avec Ctrl + V ou ouvre tes titres likés."),
                    tr("La file est vide. Colle un lien avec ⌘ V ou ouvre tes titres likés.")
                )
            } else {
                tr("Aucun élément à afficher.")
            };
            self.text(x, y, width, 44, msg, 14, 500, DIM, DT_CENTER);
        }
        for (row, &i) in list.iter().enumerate() {
            let yy = y + (row + a.offset) as i32 * a.row_height();
            let rh = a.row_height() - 2;
            if i >= crate::catalog::UNAVAILABLE {
                self.text(
                    x + 1,
                    yy,
                    40,
                    rh,
                    &(row + a.offset + 1).to_string(),
                    14,
                    400,
                    DIM,
                    DT_RIGHT,
                );
                if i == crate::catalog::MISSING {
                    if !a.dense {
                        self.fill(x + 49, yy + 7, 40, 40, 4, 0x242424);
                    }
                    self.fill(
                        x + 101,
                        yy + rh / 2 - 5,
                        (ax - x - 121).clamp(35, 145),
                        10,
                        5,
                        0x292929,
                    );
                } else {
                    self.label(x + 52, yy, width - 70, rh, tr("Titre indisponible"));
                }
                continue;
            }
            let act = Launch(i);
            let source = crate::track_menu::Source::Row(i);
            let hot = [
                act,
                Like(i),
                OpenArtist(i),
                OpenAlbum(i),
                TrackDots(source),
                Remove(i),
            ]
            .into_iter()
            .any(|b| self.hover == Some(b));
            if hot {
                self.fill(x, yy, width, rh, 5, HOVER);
            }
            let content;
            let (name, artist, album, cover, duration, added, current) = if a.favorites {
                (
                    a.pins[i].1.as_str(),
                    crate::os!(tr("Épinglé sur ce PC"), tr("Épinglé sur ce Mac")),
                    "—",
                    "",
                    0,
                    "",
                    false,
                )
            } else {
                let t = &a.items()[i];
                (
                    t.name.as_str(),
                    t.artist.as_str(),
                    if a.view == View::Lists {
                        content = crate::langue::contenu(&t.album);
                        &*content
                    } else {
                        t.album.as_str()
                    },
                    t.cover.as_str(),
                    t.duration,
                    t.added.as_str(),
                    !t.uri.is_empty() && t.uri == a.player.item.uri,
                )
            };
            if hot {
                self.glyph(x + 24, yy + rh / 2, g::PLAY, 14, TEXT);
            } else {
                self.text(
                    x - 4,
                    yy,
                    39,
                    rh,
                    &(row + a.offset + 1).to_string(),
                    if row + a.offset >= 999 { 14 } else { 15 },
                    400,
                    if current { ACCENT } else { DIM },
                    DT_RIGHT,
                );
            }
            self.zone(x, yy, width, rh, act);
            let links = !lists && !a.favorites;
            if a.dense && links && !artist.is_empty() {
                let available = ax - x - 64;
                let artist_width = (available * 2 / 5).max(46);
                let title_width = available - artist_width - 12;
                self.text(
                    x + 49,
                    yy,
                    title_width,
                    rh,
                    name,
                    14,
                    500,
                    if current { ACCENT } else { TEXT },
                    0,
                );
                self.music_link(
                    [
                        x + 49 + title_width + 12,
                        yy + (rh - 22) / 2,
                        artist_width,
                        22,
                    ],
                    artist,
                    13,
                    OpenArtist(i),
                );
            } else if a.dense {
                let summary = if artist.is_empty() {
                    name.to_owned()
                } else {
                    format!("{name}  ·  {artist}")
                };
                self.text(
                    x + 49,
                    yy,
                    ax - x - 64,
                    rh,
                    &summary,
                    14,
                    500,
                    if current { ACCENT } else { TEXT },
                    0,
                );
            } else {
                self.cover(a, x + 49, yy + 7, 40, cover, 1 + i % 6);
                self.text(
                    x + 101,
                    yy + 4,
                    ax - x - 119,
                    24,
                    name,
                    16,
                    600,
                    if current { ACCENT } else { TEXT },
                    0,
                );
                if links {
                    self.music_link(
                        [x + 101, yy + 27, ax - x - 119, 21],
                        artist,
                        14,
                        OpenArtist(i),
                    );
                    if !album.is_empty() {
                        self.zone(x + 49, yy + 7, 40, 40, OpenAlbum(i));
                    }
                } else {
                    self.text(x + 101, yy + 27, ax - x - 119, 21, artist, 14, 400, DIM, 0);
                }
            }
            if show_album {
                if links {
                    self.music_link(
                        [ax, yy + (rh - 24) / 2, dx - ax - 15, 24],
                        album,
                        14,
                        OpenAlbum(i),
                    );
                } else {
                    self.text(ax, yy, dx - ax - 15, rh, album, 14, 400, DIM, 0);
                }
            }
            if date {
                let day = crate::dates::added(added);
                self.text(dx, yy, end - 146 - dx, rh, &day, 14, 400, DIM, 0);
            } else if let Some(uri) = blend.filter(|_| links) {
                self.contributors(a, uri, &a.items()[i].uri, dx, yy + rh / 2);
            }
            if hot && !lists && !a.favorites {
                let liked = a.liked(&a.items()[i].uri);
                self.icon(
                    end - 125,
                    yy + rh / 2,
                    if liked { g::TICK } else { g::PLUS },
                    17,
                    Like(i),
                    liked,
                );
            }
            if !lists {
                let uri = if a.favorites {
                    &a.pins[i].0
                } else {
                    &a.items()[i].uri
                };
                if uri.starts_with("spotify:track:") {
                    self.track_dots(x + width - 17, yy + rh / 2, source, hot);
                }
            }
            if a.favorites {
                self.icon(end - 75, yy + rh / 2, g::CLOSE, 15, Remove(i), false);
            } else if duration > 0 {
                self.text(
                    end - 122,
                    yy,
                    57,
                    rh,
                    &clock(duration),
                    14,
                    400,
                    DIM,
                    DT_RIGHT,
                );
            } else if lists {
                self.glyph(end - 75, yy + rh / 2, g::FORWARD, 14, DIM);
            }
        }
    }
    pub(crate) fn footer(&mut self, a: &App) {
        let w = self.w;
        let y = self.h - 108;
        let cx = w / 2;
        let p = &a.player;
        {
            self.draw_waves(a.options.waves);
            self.cover(a, 15, y + 13, 56, &p.item.cover, 0);
            let label = if p.item.name.is_empty() {
                tr("Aucun titre")
            } else {
                &p.item.name
            };
            let text_w = ((label.chars().count() as i32 * 8) + 16).clamp(82, (w / 4 - 94).max(82));
            self.text(84, y + 17, text_w, 24, label, 14, 600, TEXT, 0);
            self.zone(15, y + 10, text_w + 70, 60, OpenItem);
            self.music_link([84, y + 41, text_w, 20], &p.item.artist, 12, CurrentArtist);
            if !p.item.cover.is_empty() || a.demo {
                self.zone(15, y + 13, 56, 56, Portrait);
            }
            let liked = a.liked(&p.item.uri);
            self.icon(
                99 + text_w,
                y + 41,
                if liked { g::TICK } else { g::PLUS },
                16,
                LikeCurrent,
                liked,
            );
            if self.hover == Some(OpenItem) || self.hover == Some(Pin) {
                self.icon(
                    131 + text_w,
                    y + 41,
                    g::PIN,
                    16,
                    Pin,
                    a.pins.iter().any(|e| e.0 == p.item.uri),
                );
            }
            self.icon(cx - 88, y + 33, g::SHUFFLE, 16, Shuffle, a.shuffling());
            if a.shuffling() {
                self.fill(cx - 90, y + 45, 4, 4, 2, ACCENT);
            }
            self.icon(cx - 48, y + 33, g::PREV, 16, Prev, false);
            self.play(cx, y + 33, 32, Play, !p.playing(), false);
            self.icon(cx + 48, y + 33, g::NEXT, 16, Next, false);
            self.icon(
                cx + 88,
                y + 33,
                if p.repeat == "track" {
                    g::REPEAT_ONE
                } else {
                    g::REPEAT
                },
                16,
                Repeat,
                matches!(p.repeat.as_str(), "track" | "context"),
            );
            let half = (w / 4 - 80).min(304);
            let ms = if let Some((Seek, pct)) = a.preview_slider {
                p.item.duration.saturating_mul(pct) / crate::player::SEEK_SCALE
            } else {
                p.position()
            };
            self.bar(
                cx - half,
                y + 61,
                half * 2,
                ms.saturating_mul(crate::player::SEEK_SCALE)
                    .checked_div(p.item.duration)
                    .unwrap_or(0),
                Seek,
            );
            self.text(
                cx - half - 55,
                y + 49,
                46,
                24,
                &clock(ms),
                12,
                400,
                DIM,
                DT_RIGHT,
            );
            self.text(
                cx + half + 8,
                y + 49,
                55,
                24,
                &format!("-{}", clock(p.item.duration.saturating_sub(ms))),
                12,
                400,
                DIM,
                0,
            );
            self.mini_button(w - 90, y + 42);
            let vol = if w < 1030 { 60 } else { 94 };
            self.icon(
                w - 24,
                y + 42,
                if a.maximized { g::RESTORE } else { g::FULL },
                16,
                Maximize,
                false,
            );
            self.icon(
                w - 57,
                y + 42,
                if a.panel { g::PANEL } else { g::EXPAND },
                16,
                Panel,
                a.panel && a.pane == Pane::Now,
            );
            let volume = if let Some((Volume, pct)) = a.preview_slider {
                pct
            } else {
                p.display_volume()
            };
            self.bar(w - 111 - vol, y + 42, vol, volume, Volume);
            let vx = w - 129 - vol;
            self.icon(
                vx,
                y + 42,
                match volume {
                    0 => g::MUTED,
                    1..=33 => g::QUIET,
                    34..=65 => g::MID,
                    _ => g::LOUD,
                },
                16,
                Mute,
                false,
            );
            self.icon(
                vx - 32,
                y + 42,
                g::DEVICES,
                16,
                Jam,
                a.panel && a.pane == Pane::Connect,
            );
            self.icon(
                vx - 64,
                y + 42,
                g::QUEUE,
                16,
                Queue,
                a.panel && matches!(a.pane, Pane::Queue | Pane::History),
            );
            self.icon(
                vx - 96,
                y + 42,
                g::MICROPHONE,
                17,
                Lyrics,
                a.panel && a.pane == Pane::Lyrics,
            );
        }
        let active = p.active && !a.demo;
        let ink = if active && !crate::glass::enabled() {
            BG
        } else {
            DIM
        };
        // Sur le verre du Mac, une bande teintée couperait le bas de la fenêtre.
        if cfg!(windows) || !crate::glass::enabled() {
            self.fill(
                7,
                self.h - 31,
                w - 14,
                24,
                4,
                if active && !crate::glass::enabled() {
                    ACCENT
                } else {
                    0x202020
                },
            );
        }
        self.text(
            21,
            self.h - 31,
            365,
            24,
            &if a.options.memory {
                trf!("Mémoire utilisée : {n}", n = megabytes(a.ram + a.audio_ram))
            } else {
                String::new()
            },
            12,
            600,
            ink,
            0,
        );
        if a.options.memory {
            self.zone(14, self.h - 31, 190, 24, Memory);
        }
        let status = if a.demo {
            tr("Aperçu sans son")
        } else if let Some(d) = &a.connect.selected {
            &d.name
        } else if active {
            tr("Lecture en cours sur Spotilight")
        } else if a.ready() {
            crate::os!(tr("Écouter sur ce PC"), tr("Écouter sur ce Mac"))
        } else {
            tr("Spotify Connect")
        };
        let icon = if a.connect.selected.is_some() {
            g::SPEAKER
        } else {
            g::PC
        };
        self.status(status, icon, ink, a.ready());
    }
    /// État en bas à droite. L'icône et la zone cliquable suivent la largeur réelle du texte.
    pub(crate) fn status(&mut self, value: &str, icon: usize, ink: u32, clickable: bool) {
        let end = self.w - 25;
        let y = self.h - 31;
        // Deux pixels de marge pour les arrondis du tracé.
        let (text, pixels) =
            crate::lettering::fit(self.dc, value, self.px(STATUS - 2), self.px(12), (12, 700));
        let left = end - (pixels as f32 / self.scale).ceil() as i32;
        // L'enceinte est plus étroite que l'écran : même blanc avant le texte.
        let center = left - if icon == g::SPEAKER { 12 } else { 14 };
        self.glyph(center, y + 12, icon, 15, ink);
        self.text(end - STATUS, y, STATUS, 24, &text, 12, 700, ink, DT_RIGHT);
        if clickable {
            self.zone(left - 30, y, end + 41 - left, 24, Activate);
        }
    }
    pub fn draw(&mut self, a: &App) {
        self.draw_region(a, false);
    }
    // Keep only the top and bottom of the glass panel. The rows between
    // the two rounded ends are identical, regardless of the track list.
    pub(crate) fn restore_glass(&self, a: &App, r: RECT, region: crate::Redraw) -> bool {
        if !crate::glass::enabled() {
            return false;
        }
        let large = a.large_lyrics();
        let panes = crate::layout::Panes::at(a, self.w, self.h);
        use crate::render::Surface;
        type Matte = (
            (i32, i32, i32, i32, u32, i32, i32, bool, crate::Redraw),
            Surface,
        );
        thread_local! {static MATTE:std::cell::RefCell<Option<Matte>>=const{std::cell::RefCell::new(None)};}
        let w = r.right - r.left;
        let h = r.bottom - r.top;
        let band = self.px(16).max(1);
        if h <= 2 * band + 1 {
            return false;
        }
        MATTE.with_borrow_mut(|cache| unsafe {
            let key = (
                r.left,
                r.right,
                r.top,
                r.bottom,
                self.scale.to_bits(),
                self.w,
                self.h,
                large,
                region,
            );
            if !matches!(cache,Some((k,_)) if *k==key) {
                let Some(tile) = Surface::new(w, 2 * band + 1, |px| px.fill(0)) else {
                    return false;
                };
                let c = Canvas {
                    dc: tile.dc,
                    w: self.w,
                    h: self.h,
                    scale: self.scale,
                    hover: None,
                    hits: vec![],
                };
                for (offset, top, bottom) in
                    [(0, 0, band + 1), (h - 2 * band - 1, band + 1, 2 * band + 1)]
                {
                    let id = SaveDC(tile.dc);
                    if id == 0 {
                        return false;
                    }
                    IntersectClipRect(tile.dc, 0, top, w, bottom);
                    SetViewportOrgEx(tile.dc, -r.left, -r.top - offset, std::ptr::null_mut());
                    if large {
                        c.fill(0, 0, c.w, c.h, 0, 0x010101);
                        c.fill(7, TOP, c.w - 15, panes.bottom - TOP, 12, CARD);
                        crate::render::rim(
                            c.dc,
                            c.rect(7, TOP, c.w - 15, panes.bottom - TOP),
                            c.px(12),
                        );
                    } else {
                        c.backdrop(a, panes.left);
                        if region == crate::Redraw::Now {
                            c.fill(panes.end + 8, TOP, panes.right, panes.bottom - TOP, 0, CARD);
                        } else {
                            c.fill(
                                panes.left,
                                TOP,
                                panes.end - panes.left,
                                panes.bottom - TOP,
                                8,
                                CARD,
                            );
                        }
                    }
                    RestoreDC(tile.dc, id);
                }
                *cache = Some((key, tile));
            }
            let dc = cache.as_ref().unwrap().1.dc;
            BitBlt(self.dc, r.left, r.top, w, band, dc, 0, 0, SRCCOPY) != 0
                && StretchBlt(
                    self.dc,
                    r.left,
                    r.top + band,
                    w,
                    h - 2 * band,
                    dc,
                    0,
                    band,
                    w,
                    1,
                    SRCCOPY,
                ) != 0
                && BitBlt(
                    self.dc,
                    r.left,
                    r.bottom - band,
                    w,
                    band,
                    dc,
                    0,
                    band + 1,
                    SRCCOPY,
                ) != 0
        })
    }
    pub fn now_region(&self, a: &App) -> RECT {
        if a.large_lyrics() {
            return self.large_lyrics_rect();
        }
        let p = crate::layout::Panes::at(a, self.w, self.h);
        self.rect(p.end + 8, TOP, p.right, p.bottom - TOP)
    }
    pub fn draw_now_region(&mut self, a: &App) {
        self.draw_sections(a, crate::Redraw::Now);
    }
    pub fn draw_region(&mut self, a: &App, page_only: bool) {
        self.draw_sections(
            a,
            if page_only {
                crate::Redraw::Page
            } else {
                crate::Redraw::Full
            },
        );
    }
    fn draw_sections(&mut self, a: &App, region: crate::Redraw) {
        let page_only = region == crate::Redraw::Page;
        let now_only = region == crate::Redraw::Now;
        crate::glass::set_pastel(
            crate::preferences::preview_pastel(a),
            a.options.pastel_intensity,
        );
        crate::fonts::set_mode(a.options.font);
        unsafe {
            SetBkMode(self.dc, TRANSPARENT as i32);
        }
        use crate::layout::{scroll_thumb, Handle, Panes};
        crate::render::RESIZING.set(
            a.slide.active()
                || matches!(
                    a.drag.map(|d| d.handle),
                    Some(Handle::Left | Handle::Right)
                ),
        );
        if !a.ready() {
            self.welcome(a);
            // Aussi à l'accueil : une mise à jour peut débloquer la connexion.
            let preview = a.engine.is_none() && a.guide.installing.is_none();
            self.update_button(a, self.w - TRAIL - if preview { 198 } else { 34 });
            self.window_buttons(a);
        } else if a.large_lyrics() {
            if now_only {
                self.scroll_large_lyrics(a);
                crate::render::RESIZING.set(false);
                return;
            }
            self.large_lyrics(a);
            self.window_buttons(a);
        } else {
            let Panes {
                left,
                end,
                right,
                bottom,
            } = Panes::at(a, self.w, self.h);
            let mut cached_panel = false;
            if page_only || now_only {
                let r = if now_only {
                    self.now_region(a)
                } else {
                    self.rect(left, TOP, end - left, bottom - TOP)
                };
                self.hits.retain(|hit| {
                    hit.rect.left < r.left
                        || hit.rect.right > r.right
                        || hit.rect.top < r.top
                        || hit.rect.bottom > r.bottom
                });
                if now_only {
                    cached_panel = self.restore_glass(a, r, region);
                    if !cached_panel {
                        self.backdrop(a, left);
                    }
                } else if !self.restore_glass(a, r, region) {
                    self.backdrop(a, left);
                    self.fill(left, TOP, end - left, bottom - TOP, 8, CARD);
                }
            } else {
                self.shell(a, left);
                self.fill(left, TOP, end - left, bottom - TOP, 8, CARD);
            }
            if !now_only {
                if a.prefs {
                    self.setup(a, left);
                } else if a.view == View::Results && a.ready() {
                    self.clipped(left, 63, end - left, bottom - 63, |c| {
                        c.results_page(a, left, end)
                    });
                } else if a.view == View::Preferences && a.ready() {
                    self.clipped(left, 63, end - left, bottom - 63, |c| {
                        c.preferences(a, left, end)
                    });
                } else if a.view == View::Login && a.ready() {
                    self.login(a, left);
                } else if a.ready() && matches!(a.view, View::Artist | View::Album) {
                    self.clipped(left, 63, end - left, bottom - 63, |c| {
                        c.discography(a, left, end)
                    });
                } else {
                    self.tracks(a, left, end);
                }
            }
            if right > 0 && !page_only {
                self.clipped(end + 8, 63, right, bottom - 63, |c| {
                    if cached_panel {
                        c.panel_content(a, end + 8, a.now_scroll.pos)
                    } else {
                        c.right_panel(a, end + 8, a.now_scroll.pos)
                    }
                });
            }
            let active = a.drag.map(|d| d.handle).or(a.hot_handle);
            for (handle, x) in [(Handle::Left, left - 5), (Handle::Right, end + 3)] {
                if active == Some(handle) && (handle == Handle::Left || right > 0) {
                    self.fill(
                        x,
                        68,
                        2,
                        bottom - 73,
                        1,
                        if a.drag.is_some() { TEXT } else { DIM },
                    );
                }
            }
            if a.tracks_visible() {
                for (handle, x, m) in [
                    (Handle::Page, end, &a.page),
                    (Handle::Now, self.w - 8, &a.now_scroll),
                ] {
                    if m.max == 0
                        || (now_only && handle == Handle::Page)
                        || (handle == Handle::Now && (right == 0 || page_only))
                    {
                        continue;
                    }
                    let (y, len) = if handle == Handle::Now {
                        scroll_thumb(m, 127, bottom - 4)
                    } else {
                        scroll_thumb(m, 66, bottom - 3)
                    };
                    let focused = active == Some(handle);
                    if !focused && a.hot_scroll != Some(handle) && m.pos == m.target {
                        continue;
                    }
                    let alpha = if a.drag.is_some() && focused {
                        179
                    } else if focused {
                        128
                    } else {
                        77
                    };
                    crate::render::scrollbar(self.dc, self.rect(x - 8, y, 8, len), alpha);
                }
            }
            if crate::glass::enabled() {
                for (x, n) in [(7, left - 15), (left, end - left), (end + 8, right)] {
                    if n > 0 && (!page_only || x == left) && (!now_only || x == end + 8) {
                        let r = self.rect(x, TOP, n, bottom - TOP);
                        if x == end + 8 {
                            crate::render::glass_corners(self.dc, r, self.px(8));
                        }
                        crate::render::rim(self.dc, r, self.px(8));
                    }
                }
            }
            if page_only || now_only {
                crate::render::RESIZING.set(false);
                return;
            }
        }
        if a.ready() {
            self.footer(a);
        }
        if a.profile_menu && a.ready() {
            self.profile_dropdown(a);
        }
        crate::render::RESIZING.set(false);
        if !a.notice.is_empty() {
            let w = (self.w - 40).min(620);
            let y = if a.ready() { self.h - 164 } else { self.h - 62 };
            self.fill((self.w - w) / 2, y, w, 42, 10, 0xeeeeee);
            self.text(
                (self.w - w) / 2 + 10,
                y,
                w - 20,
                42,
                &a.notice,
                14,
                600,
                0x161616,
                DT_CENTER,
            );
        }
    }
}
struct TrackColumns<'a> {
    ax: i32,
    dx: i32,
    date: bool,
    show_album: bool,
    blend: Option<&'a str>,
}
impl<'a> TrackColumns<'a> {
    fn new(a: &'a App, x: i32, end: i32, width: i32, playlist: bool) -> Self {
        let blend = match a.view {
            View::Playlist(i) => a
                .web
                .lists
                .items
                .get(i)
                .map(|p| p.uri.as_str())
                .filter(|uri| crate::blends::is(uri)),
            _ => None,
        };
        let date = width >= 738 && (a.view == View::Likes || playlist && blend.is_none());
        let show_album = if blend.is_some() {
            width >= 580
        } else {
            width >= 465
        };
        let dx = if blend.is_some() {
            (x + width * 70 / 100).min(end - 234)
        } else if date {
            x + width * 70 / 100
        } else {
            end - 142
        };
        let ax = if !show_album {
            if blend.is_some() {
                dx
            } else {
                end - 134
            }
        } else {
            x + width * if date || blend.is_some() { 44 } else { 56 } / 100
        };
        Self {
            ax,
            dx,
            date,
            show_album,
            blend,
        }
    }
}
fn spacing(width: i32) -> i32 {
    16 + ((width - 600).clamp(0, 424) * 8 + 212) / 424
}
