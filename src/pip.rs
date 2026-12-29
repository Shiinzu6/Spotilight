//! Native always-on-top mini player. The existing HWND keeps its audio and composition session.
use super::*;
use crate::langue::tr;
#[cfg(windows)]
type Saved = WINDOWPLACEMENT;
#[cfg(target_os = "macos")]
type Saved = platform::app::Placement;
use crate::{
    formats::{Formats, Item, Plan, MIN},
    icons as g,
    player::clock,
    ui::{ACCENT, BG, CARD, DIM, HOVER, TEXT},
};
#[derive(Default)]
pub(super) struct Mini {
    saved: Option<Saved>,
    /// Dernière place du mini-lecteur, avec l'échelle de l'écran.
    last: Option<(RECT, f32)>,
    formats: Formats,
    pub volume: volume::Popup,
}
impl Mini {
    pub fn active(&self) -> bool {
        self.saved.is_some()
    }
    pub fn moving(&self) -> bool {
        self.active() && self.formats.moving()
    }
    pub fn plan(&mut self, w: i32, h: i32, a: &App) -> Plan {
        self.formats.show(w, h, likeable(a))
    }
    fn size((w, h): (i32, i32), scale: f32) -> POINT {
        POINT {
            x: (w as f32 * scale).ceil() as i32,
            y: (h as f32 * scale).ceil() as i32,
        }
    }
    pub fn minimum(scale: f32) -> POINT {
        Self::size(MIN, scale)
    }
    fn bounds(&self, area: RECT, scale: f32) -> RECT {
        let px = |n: i32| (n as f32 * scale).round() as i32;
        let min = Self::minimum(scale);
        let width = (area.right - area.left).max(1);
        let height = (area.bottom - area.top).max(1);
        let last = self.last;
        let (w, h) = match last {
            // L'écran a pu changer depuis : garder la taille apparente.
            Some((r, old)) => {
                let fit = |n: i32| (n as f32 * scale / old).round() as i32;
                (fit(r.right - r.left), fit(r.bottom - r.top))
            }
            None => (px(336), px(514).min(height - px(32))),
        };
        let (w, h) = (w.max(min.x).min(width), h.max(min.y).min(height));
        let left = last
            .map_or(area.right - w - px(16), |(r, _)| r.left)
            .clamp(area.left, area.right - w);
        let top = last
            .map_or(area.bottom - h - px(16), |(r, _)| r.top)
            .clamp(area.top, area.bottom - h);
        RECT {
            left,
            top,
            right: left + w,
            bottom: top + h,
        }
    }
    #[cfg(target_os = "macos")]
    unsafe fn toggle(&mut self, hwnd: HWND, scale: f32) -> bool {
        if let Some(saved) = self.saved {
            self.last = Some((platform::app::frame(hwnd), scale));
            platform::app::restore(hwnd, &saved);
            self.saved = None;
        } else {
            let saved = platform::app::placement(hwnd);
            let Some(area) = platform::app::work_area(hwnd) else {
                return false;
            };
            self.saved = Some(saved);
            let r = self.bounds(area, scale);
            platform::app::float(hwnd, r, Self::minimum(scale));
        }
        true
    }
    #[cfg(windows)]
    unsafe fn toggle(&mut self, hwnd: HWND, scale: f32) -> bool {
        if let Some(saved) = self.saved {
            let mut r = RECT::default();
            if GetWindowRect(hwnd, &mut r) != 0 && IsZoomed(hwnd) == 0 {
                self.last = Some((r, scale));
            }
            if SetWindowPos(
                hwnd,
                HWND_NOTOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            ) == 0
            {
                return false;
            }
            if SetWindowPlacement(hwnd, &saved) == 0 {
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
                return false;
            }
            self.saved = None;
        } else {
            let mut saved = WINDOWPLACEMENT {
                length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetWindowPlacement(hwnd, &mut saved) == 0
                || GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi) == 0
            {
                return false;
            }
            let r = self.bounds(mi.rcWork, scale);
            if IsZoomed(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            }
            if SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOACTIVATE,
            ) == 0
            {
                SetWindowPlacement(hwnd, &saved);
                return false;
            }
            self.saved = Some(saved);
        }
        true
    }
}
/// Cadre de la fenêtre et zone libre de son écran.
#[cfg(target_os = "macos")]
pub(super) unsafe fn on_screen(hwnd: HWND) -> Option<(RECT, RECT)> {
    Some((platform::app::frame(hwnd), platform::app::work_area(hwnd)?))
}
#[cfg(windows)]
pub(super) unsafe fn on_screen(hwnd: HWND) -> Option<(RECT, RECT)> {
    let mut now = RECT::default();
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    (GetWindowRect(hwnd, &mut now) != 0
        && GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi) != 0)
        .then_some((now, mi.rcWork))
}
impl Window {
    pub(super) unsafe fn toggle_mini(&mut self, hwnd: HWND) {
        if !self.pip.toggle(hwnd, self.scale) {
            #[cfg(target_os = "macos")]
            if platform::app::leaving_full_screen() {
                return;
            }
            self.app
                .tell(tr("Impossible de changer le mode de fenêtre."));
        }
        self.reset_mini(hwnd);
    }
    unsafe fn reset_mini(&mut self, hwnd: HWND) {
        self.scale = platform::sys::UI::HiDpi::GetDpiForWindow(hwnd).max(96) as f32 / 96.;
        self.hover = None;
        self.app.hot_handle = None;
        self.app.hot_scroll = None;
        self.app.profile_menu = false;
        self.app.picker = None;
        self.app.online.focus = false;
        self.app.searching = false;
        self.hits.clear();
        self.pip.formats.reset();
        self.close_volume();
        tips::reset();
        self.repaint(hwnd);
    }
}
/// Seuls les titres ont un cœur, comme dans la barre du bas.
fn likeable(a: &App) -> bool {
    a.player.item.uri.starts_with("spotify:track:")
}
impl Canvas {
    pub(crate) fn mini_button(&mut self, x: i32, y: i32) {
        let color = if self.hover == Some(Action::Mini) {
            ACCENT
        } else {
            DIM
        };
        for (dx, dy, w, h) in [
            (-9, -7, 18, 1),
            (-9, 6, 18, 1),
            (-9, -6, 1, 12),
            (8, -6, 1, 12),
            (-1, -1, 7, 5),
        ] {
            self.fill(x + dx, y + dy, w, h, 0, color);
        }
        self.zone(x - 16, y - 16, 32, 32, Action::Mini);
    }
    /// Le mini-lecteur au repos.
    pub(super) fn mini_player(&mut self, a: &App) {
        self.mini_plan(a, &Plan::new(self.w, self.h, likeable(a)));
    }
    pub(super) fn mini_plan(&mut self, a: &App, plan: &Plan) {
        crate::glass::set_pastel(
            crate::preferences::preview_pastel(a),
            a.options.pastel_intensity,
        );
        crate::fonts::set_mode(a.options.font);
        unsafe {
            SetBkMode(self.dc, TRANSPARENT as i32);
        }
        let (w, h) = (self.w, self.h);
        let glass = crate::glass::enabled();
        self.fill(0, 0, w, h, 0, if glass { 0x010101 } else { BG });
        self.fill(0, 0, w, h, 12, CARD);
        if glass {
            crate::render::rim(self.dc, self.rect(0, 0, w, h), self.px(12));
        }
        for item in crate::formats::ITEMS {
            let s = plan.at(item);
            if s.opacity <= 0 {
                continue;
            }
            let area = match item {
                Item::Cover | Item::Mark | Item::Name | Item::Title | Item::Artist => {
                    self.rect(s.x, s.y, s.w, s.h)
                }
                Item::Before | Item::After => self.rect(s.x, s.y, s.w, s.h),
                Item::Bar | Item::Volume => self.rect(s.x - 6, s.y - 8, s.w + 12, 16),
                _ => {
                    let r = s.w.max(32) / 2 + 2;
                    self.rect(s.x - r, s.y - r, 2 * r, 2 * r)
                }
            };
            let area = RECT {
                left: area.left.max(0),
                top: area.top.max(0),
                right: area.right.min(self.px(w)),
                bottom: area.bottom.min(self.px(h)),
            };
            if area.left < area.right && area.top < area.bottom {
                self.faded(area, s.opacity, |c| c.mini_item(a, plan, item));
            }
        }
    }
    fn mini_item(&mut self, a: &App, plan: &Plan, item: Item) {
        use Action::*;
        let p = &a.player;
        let s = plan.at(item);
        let song = &p.item;
        let ms = if let Some((Seek, pct)) = a.preview_slider {
            song.duration.saturating_mul(pct) / player::SEEK_SCALE
        } else {
            p.position()
        };
        let vol = if let Some((Volume, value)) = a.preview_slider {
            value
        } else {
            p.display_volume()
        };
        match item {
            Item::Cover => {
                self.cover(a, s.x, s.y, s.w, &song.cover, 0);
                // Sans place pour le bouton, la pochette ramène à Spotilight.
                if plan.at(Item::Exit).opacity == 0 {
                    if self.hover == Some(ExitMini) {
                        let r = self.rect(s.x, s.y, s.w, s.h);
                        crate::render::shape(self.dc, r, self.px(4), 0xa0000000);
                        self.glyph(s.x + s.w / 2, s.y + s.h / 2, g::FULL, 18, TEXT);
                    }
                    self.zone(s.x, s.y, s.w, s.h, ExitMini);
                }
            }
            Item::Mark => {
                for (i, n) in [7, 15, 11, 6].into_iter().enumerate() {
                    self.fill(s.x + i as i32 * 4, s.y + 8 - n / 2, 2, n, 1, ACCENT);
                }
            }
            Item::Name => self.text(s.x, s.y, s.w, s.h, "Spotilight", s.size, 700, TEXT, 0),
            Item::Title => {
                let title = if song.name.is_empty() {
                    tr("Aucun titre")
                } else {
                    &song.name
                };
                self.text(s.x, s.y, s.w, s.h, title, s.size, 700, TEXT, 0);
            }
            Item::Artist => self.text(s.x, s.y, s.w, s.h, &song.artist, s.size, 500, DIM, 0),
            Item::Before => self.text(s.x, s.y, s.w, s.h, &clock(ms), s.size, 500, DIM, 0),
            Item::After => {
                let end = clock(song.duration);
                self.text(s.x, s.y, s.w, s.h, &end, s.size, 500, DIM, DT_RIGHT);
            }
            Item::Bar => {
                let done = ms
                    .saturating_mul(player::SEEK_SCALE)
                    .checked_div(song.duration)
                    .unwrap_or(0);
                self.bar(s.x, s.y, s.w, done, Seek);
            }
            Item::Play => self.play(s.x, s.y, s.w, Play, !p.playing(), true),
            Item::Prev => self.icon(s.x, s.y, g::PREV, s.size, Prev, false),
            Item::Next => self.icon(s.x, s.y, g::NEXT, s.size, Next, false),
            Item::Shuffle => self.icon(s.x, s.y, g::SHUFFLE, s.size, Shuffle, a.shuffling()),
            Item::Repeat => {
                let one = p.repeat == "track";
                let glyph = if one { g::REPEAT_ONE } else { g::REPEAT };
                self.icon(
                    s.x,
                    s.y,
                    glyph,
                    s.size,
                    Repeat,
                    one || p.repeat == "context",
                );
            }
            Item::Like => {
                let liked = a.liked(&song.uri);
                let glyph = if liked { g::TICK } else { g::PLUS };
                self.icon(s.x, s.y, glyph, s.size, LikeCurrent, liked);
            }
            Item::Mute => {
                let glyph = match vol {
                    0 => g::MUTED,
                    1..=33 => g::QUIET,
                    34..=65 => g::MID,
                    _ => g::LOUD,
                };
                self.icon(s.x, s.y, glyph, s.size, Mute, false);
            }
            Item::Volume => self.bar(s.x, s.y, s.w, vol, Volume),
            Item::Exit => {
                if self.hover == Some(ExitMini) {
                    self.fill(s.x - 15, s.y - 15, 30, 30, 15, HOVER);
                }
                self.icon(s.x, s.y, g::FULL, s.size, ExitMini, false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    fn native_mini_round_trip() {
        unsafe {
            use crate::{platform::sys::System::LibraryLoader::GetModuleHandleW, ui::wide};
            let class = wide("SillageMiniTest");
            let instance = GetModuleHandleW(null());
            let wc = WNDCLASSW {
                lpfnWndProc: Some(crate::platform::app::proc),
                hInstance: instance,
                lpszClassName: class.as_ptr(),
                ..Default::default()
            };
            assert_ne!(RegisterClassW(&wc), 0);
            let h = CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                WS_POPUP | WS_THICKFRAME | WS_SYSMENU,
                12,
                16,
                910,
                610,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            assert!(!h.is_null());
            let mut m = Mini::default();
            assert!(m.toggle(h, 1.));
            assert_ne!(GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST, 0);
            let mut rect = RECT::default();
            GetClientRect(h, &mut rect);
            assert_eq!(rect.right, 336);
            assert!(rect.bottom >= 202);
            m.saved.as_mut().unwrap().showCmd = SW_HIDE as u32;
            assert!(m.toggle(h, 1.));
            GetClientRect(h, &mut rect);
            assert_eq!((rect.right, rect.bottom), (910, 610));
            assert_eq!(GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST, 0);
            DestroyWindow(h);
            UnregisterClassW(class.as_ptr(), instance);
        }
    }
    /// Toutes les formes, dans les deux apparences : rien ne se touche ni ne sort.
    #[test]
    fn every_size_keeps_its_controls_apart() {
        let mut a = App::new(false);
        a.act(Action::Demo, 0, None);
        let dir = std::env::var_os("SILLAGE_MINI_TEST").map(std::path::PathBuf::from);
        let widths = [
            176, 200, 216, 228, 240, 260, 272, 303, 304, 336, 380, 420, 470, 519, 520, 560, 700,
            1000, 1600,
        ];
        let heights = [
            56, 60, 76, 96, 111, 112, 130, 150, 180, 201, 202, 240, 272, 300, 331, 332, 400, 514,
            700, 1000,
        ];
        for glass in [false, true] {
            crate::glass::enable(glass);
            for (w, h) in widths.into_iter().flat_map(|w| heights.map(|h| (w, h))) {
                for scale in if w < 600 && h < 340 {
                    &[1., 1.25, 1.5, 2.][..]
                } else {
                    &[1.]
                } {
                    let pw = (w as f32 * scale).ceil() as i32;
                    let ph = (h as f32 * scale).ceil() as i32;
                    let frame = render::Surface::new(pw, ph, |p| p.fill(0)).unwrap();
                    let mut c = Canvas {
                        dc: frame.dc,
                        w,
                        h,
                        scale: *scale,
                        hits: vec![],
                        hover: None,
                    };
                    c.mini_player(&a);
                    let has = |act| c.hits.iter().any(|b| b.action == act);
                    assert!(has(Action::Play) && has(Action::Seek));
                    assert!(has(Action::ExitMini), "{w} × {h}");
                    assert!(has(Action::Mute) || h < 112 && w < 254, "{w} × {h}");
                    for (i, b) in c.hits.iter().enumerate() {
                        let r = b.rect;
                        assert!(
                            r.left >= 0 && r.top >= 0 && r.right <= pw && r.bottom <= ph,
                            "{:?} {w} × {h}",
                            b.action
                        );
                        for o in &c.hits[i + 1..] {
                            let q = o.rect;
                            assert!(
                                r.right <= q.left
                                    || q.right <= r.left
                                    || r.bottom <= q.top
                                    || q.bottom <= r.top,
                                "{:?} {:?} {w} × {h} × {scale}",
                                b.action,
                                o.action
                            );
                        }
                    }
                    if let Some(dir) = dir.as_ref().filter(|_| *scale == 1.) {
                        let n = (pw * ph * 4) as usize;
                        let raw = unsafe {
                            GdiFlush();
                            std::slice::from_raw_parts(frame.bits.cast::<u8>(), n)
                        };
                        let name = format!("g{}-{w}-{h}.bgra", u8::from(glass));
                        std::fs::write(dir.join(name), raw).unwrap();
                    }
                }
            }
        }
        crate::glass::enable(false);
    }
    #[test]
    fn sizes_follow_the_screen_scale() {
        let area = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        // Laissé sur une ligne, il part sur un écran deux fois moins dense.
        let r = RECT {
            left: 200,
            top: 100,
            right: 200 + 544,
            bottom: 100 + 120,
        };
        let m = Mini {
            last: Some((r, 2.)),
            ..Default::default()
        };
        let r = m.bounds(area, 1.);
        assert_eq!((r.right - r.left, r.bottom - r.top), (272, 60));
    }
    /// Tirer les bords très vite, dans tous les sens : la disposition en cours
    /// vise une taille qui change sans arrêt, et tout reste dessinable.
    #[test]
    fn frantic_resizing_always_draws() {
        let mut a = App::new(false);
        a.act(Action::Demo, 0, None);
        a.player.item.name = "Un titre très long 👩‍🚀 qui ne tient jamais en entier".into();
        a.player.item.artist = "Une artiste, un groupe et leurs nombreux invités".into();
        a.options.pastel = Some(0xb9a7ef);
        a.options.pastel_intensity = 60;
        let mut seed = 7u32;
        let mut random = |n: i32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed % n as u32) as i32
        };
        let steps = std::env::var("SILLAGE_PIP").map_or(1500, |n| n.parse().unwrap());
        let mut f = Formats::default();
        for step in 0..steps {
            crate::glass::enable(step % 100 < 50);
            let wide = random(3) == 0;
            let w = MIN.0 + random(if wide { 1100 } else { 220 });
            let h = MIN.1 + random(if wide { 500 } else { 130 });
            f.elapse(random(120) as u64);
            let plan = f.show(w, h, random(12) > 0);
            for item in crate::formats::ITEMS {
                let s = plan.at(item);
                assert!((0..=255).contains(&s.opacity), "{item:?} {s:?} {w} × {h}");
                assert!(s.opacity == 0 || s.w > 0, "{item:?} {s:?} {w} × {h}");
            }
            let frame = render::Surface::new(w, h, |p| p.fill(0)).unwrap();
            let mut c = Canvas {
                dc: frame.dc,
                w,
                h,
                scale: 1.,
                hits: vec![],
                hover: [None, Some(Action::ExitMini), Some(Action::Seek)][random(3) as usize],
            };
            render::RESIZING.set(f.moving());
            c.mini_plan(&a, &plan);
            render::RESIZING.set(false);
        }
        crate::glass::enable(false);
        crate::glass::set_pastel(None, 60);
    }
    #[test]
    fn mini_controls_and_dimensions() {
        let mut a = App::new(false);
        a.act(Action::Demo, 0, None);
        a.options.pastel = Some(0xb9a7ef);
        a.options.pastel_intensity = 60;
        for (w, h, scale) in [
            (304, 202, 1.),
            (336, 514, 1.),
            (400, 218, 1.),
            (304, 332, 1.5),
            (420, 600, 1.25),
        ] {
            let pw = (w as f32 * scale) as i32;
            let ph = (h as f32 * scale) as i32;
            let frame = render::Surface::new(pw, ph, |p| p.fill(0)).unwrap();
            let mut c = Canvas {
                dc: frame.dc,
                w,
                h,
                scale,
                hits: vec![],
                hover: None,
            };
            c.mini_player(&a);
            for act in [
                Action::Play,
                Action::Prev,
                Action::Next,
                Action::Volume,
                Action::Seek,
                Action::ExitMini,
                Action::Mute,
                Action::Repeat,
                Action::Shuffle,
            ] {
                let b = c.hits.iter().find(|b| b.action == act).unwrap().rect;
                assert!(b.top >= 0 && b.bottom <= ph && b.left >= 0 && b.right <= pw);
                assert_eq!(
                    c.hits
                        .iter()
                        .filter(|v| v.hit((b.left + b.right) / 2, (b.top + b.bottom) / 2))
                        .count(),
                    1
                );
            }
            for (i, a) in c.hits.iter().enumerate() {
                for b in &c.hits[i + 1..] {
                    let (a, b) = (a.rect, b.rect);
                    assert!(
                        a.right <= b.left
                            || b.right <= a.left
                            || a.bottom <= b.top
                            || b.bottom <= a.top,
                        "{w} × {h}"
                    );
                }
            }
            if let Some(dir) = std::env::var_os("SILLAGE_MINI_TEST") {
                unsafe {
                    GdiFlush();
                    let raw =
                        std::slice::from_raw_parts(frame.bits.cast::<u8>(), (pw * ph * 4) as usize);
                    std::fs::write(
                        std::path::PathBuf::from(dir).join(format!("{pw}-{ph}.bgra")),
                        raw,
                    )
                    .unwrap();
                }
            }
        }
        crate::glass::set_pastel(None, 60);
    }
}
