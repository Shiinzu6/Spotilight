//! Native always-on-top mini player. The existing HWND keeps its audio and composition session.
use super::*;
use crate::langue::tr;
#[cfg(windows)]
type Saved = WINDOWPLACEMENT;
#[cfg(target_os = "macos")]
type Saved = platform::app::Placement;
use crate::{
    icons as g,
    player::clock,
    ui::{ACCENT, BG, CARD, DIM, HOVER, TEXT},
};
const MIN_W: i32 = 304;
const MIN_H: i32 = 202;

#[derive(Default)]
pub(super) struct Mini {
    saved: Option<Saved>,
    last: Option<RECT>,
}
impl Mini {
    pub fn active(&self) -> bool {
        self.saved.is_some()
    }
    pub fn minimum(scale: f32) -> POINT {
        POINT {
            x: (MIN_W as f32 * scale).ceil() as i32,
            y: (MIN_H as f32 * scale).ceil() as i32,
        }
    }
    fn bounds(&self, area: RECT, scale: f32) -> RECT {
        let px = |n: i32| (n as f32 * scale).round() as i32;
        let min = Self::minimum(scale);
        let width = (area.right - area.left).max(1);
        let height = (area.bottom - area.top).max(1);
        let w = self
            .last
            .map_or(px(336), |r| r.right - r.left)
            .max(min.x)
            .min(width);
        let h = self
            .last
            .map_or(px(514).min(height - px(32)), |r| r.bottom - r.top)
            .max(min.y)
            .min(height);
        let left = self
            .last
            .map_or(area.right - w - px(16), |r| r.left)
            .clamp(area.left, area.right - w);
        let top = self
            .last
            .map_or(area.bottom - h - px(16), |r| r.top)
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
            self.last = Some(platform::app::frame(hwnd));
            platform::app::restore(hwnd, &saved);
            self.saved = None;
        } else {
            let saved = platform::app::placement(hwnd);
            let Some(area) = platform::app::work_area(hwnd) else {
                return false;
            };
            let min = Self::minimum(scale);
            platform::app::float(hwnd, self.bounds(area, scale), min);
            self.saved = Some(saved);
        }
        true
    }
    #[cfg(windows)]
    unsafe fn toggle(&mut self, hwnd: HWND, scale: f32) -> bool {
        if let Some(saved) = self.saved {
            let mut r = RECT::default();
            if GetWindowRect(hwnd, &mut r) != 0 && IsZoomed(hwnd) == 0 {
                self.last = Some(r);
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
        self.scale = platform::sys::UI::HiDpi::GetDpiForWindow(hwnd).max(96) as f32 / 96.;
        self.hover = None;
        self.app.hot_handle = None;
        self.app.hot_scroll = None;
        self.app.profile_menu = false;
        self.app.online.focus = false;
        self.app.searching = false;
        self.hits.clear();
        tips::reset();
        self.repaint(hwnd);
    }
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
    pub(super) fn mini_player(&mut self, a: &App) {
        use Action::*;
        crate::glass::set_pastel(
            crate::preferences::preview_pastel(a),
            a.options.pastel_intensity,
        );
        crate::fonts::set_mode(a.options.font);
        unsafe {
            SetBkMode(self.dc, TRANSPARENT as i32);
        }
        let (w, h) = (self.w, self.h);
        let p = &a.player;
        let glass = crate::glass::enabled();
        self.fill(0, 0, w, h, 0, if glass { 0x010101 } else { BG });
        self.fill(0, 0, w, h, 12, CARD);
        if glass {
            crate::render::rim(self.dc, self.rect(0, 0, w, h), self.px(12));
        }
        // Drag the title or the artwork. Leave all control hit areas independent.
        for (i, n) in [7, 15, 11, 6].into_iter().enumerate() {
            self.fill(17 + i as i32 * 4, 22 - n / 2, 2, n, 1, ACCENT);
        }
        self.text(40, 5, w - 210, 34, "Spotilight", 14, 700, TEXT, 0);
        let vol = if let Some((Volume, value)) = a.preview_slider {
            value
        } else {
            p.display_volume()
        };
        self.icon(
            w - 143,
            22,
            match vol {
                0 => g::MUTED,
                1..=33 => g::QUIET,
                34..=65 => g::MID,
                _ => g::LOUD,
            },
            15,
            Mute,
            false,
        );
        self.bar(w - 124, 22, 70, vol, Volume);
        if self.hover == Some(ExitMini) {
            self.fill(w - 40, 7, 30, 30, 15, HOVER);
        }
        self.icon(w - 25, 22, g::FULL, 17, ExitMini, false);
        let compact = h < 332;
        let size = if compact {
            (h - 139).clamp(54, 118).min(w / 3)
        } else {
            (h - 212).min(w - 32)
        };
        let base = if compact {
            (h - 139 - size) / 2 + 43
        } else {
            (h - 212 - size) / 2 + 43
        };
        let left = if compact { 16 } else { (w - size) / 2 };
        self.cover(a, left, base, size, &p.item.cover, 0);
        let tx = if compact { left + size + 14 } else { 16 };
        let ty = if compact {
            base + (size - 48) / 2
        } else {
            base + size + 11
        };
        let right = w - 16;
        let like = p.item.uri.starts_with("spotify:track:") && !a.demo;
        let space = right - tx - if like { 35 } else { 0 };
        let title = if p.item.name.is_empty() {
            tr("Aucun titre")
        } else {
            &p.item.name
        };
        self.text(
            tx,
            ty,
            space,
            26,
            title,
            if compact { 16 } else { 19 },
            700,
            TEXT,
            0,
        );
        self.text(tx, ty + 26, space, 21, &p.item.artist, 14, 500, DIM, 0);
        if like {
            let liked = a.liked(&p.item.uri);
            self.icon(
                right - 13,
                ty + 23,
                if liked { g::TICK } else { g::PLUS },
                21,
                LikeCurrent,
                liked,
            );
        }
        let cy = if compact { h - 38 } else { h - 47 };
        let y = if compact { cy - 39 } else { cy - 53 };
        let ms = if let Some((Seek, pct)) = a.preview_slider {
            p.item.duration.saturating_mul(pct) / player::SEEK_SCALE
        } else {
            p.position()
        };
        let duration = p.item.duration;
        self.text(14, y - 10, 46, 20, &clock(ms), 12, 500, DIM, 0);
        self.text(
            w - 63,
            y - 10,
            48,
            20,
            &clock(duration),
            12,
            500,
            DIM,
            DT_RIGHT,
        );
        self.bar(
            62,
            y,
            w - 124,
            ms.saturating_mul(player::SEEK_SCALE)
                .checked_div(duration)
                .unwrap_or(0),
            Seek,
        );
        let x = w / 2;
        let step = ((w - 72) / 4).min(64);
        self.icon(x - 2 * step, cy, g::SHUFFLE, 17, Shuffle, a.shuffling());
        self.icon(x - step, cy, g::PREV, 19, Prev, false);
        self.play(
            x,
            cy,
            if compact { 42 } else { 48 },
            Play,
            !p.playing(),
            true,
        );
        self.icon(x + step, cy, g::NEXT, 19, Next, false);
        self.icon(
            x + 2 * step,
            cy,
            if p.repeat == "track" {
                g::REPEAT_ONE
            } else {
                g::REPEAT
            },
            17,
            Repeat,
            matches!(p.repeat.as_str(), "track" | "context"),
        );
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
            assert!(rect.bottom >= MIN_H);
            m.saved.as_mut().unwrap().showCmd = SW_HIDE as u32;
            assert!(m.toggle(h, 1.));
            GetClientRect(h, &mut rect);
            assert_eq!((rect.right, rect.bottom), (910, 610));
            assert_eq!(GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST, 0);
            DestroyWindow(h);
            UnregisterClassW(class.as_ptr(), instance);
        }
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
