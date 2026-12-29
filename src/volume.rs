//! Curseur de volume vertical : il s'ouvre au-dessus ou en dessous de l'icône
//! du son quand le mini-lecteur n'a pas la place du curseur horizontal.
use super::*;
use crate::{
    platform::popup::{self, Event},
    ui::{ACCENT, HOVER, TEXT},
};
use std::time::{Duration, Instant};

const SIZE: (i32, i32) = (40, 136);
/// Course du curseur, depuis le haut du menu.
const TRACK: (i32, i32) = (34, 120);
/// Le temps de passer de l'icône au menu.
const GRACE: Duration = Duration::from_millis(260);

struct Open {
    anchor: RECT,
    scale: f32,
    over: bool,
    held: bool,
    left: Option<Instant>,
    /// Valeur dessinée, et curseur mis en avant.
    shown: (u64, bool),
}
#[derive(Default)]
pub(super) struct Popup(Option<Open>);
impl Popup {
    pub fn open(&self) -> bool {
        self.0.is_some()
    }
}

fn place(icon: RECT, area: RECT, scale: f32) -> RECT {
    let px = |n: i32| (n as f32 * scale).round() as i32;
    let (w, h) = (px(SIZE.0), px(SIZE.1));
    let left = ((icon.left + icon.right - w) / 2).clamp(area.left, (area.right - w).max(area.left));
    // Contre la zone de l'icône : le pointeur passe de l'une à l'autre sans trou.
    let top = if icon.top - h >= area.top {
        icon.top - h
    } else {
        icon.bottom.min(area.bottom - h)
    };
    RECT {
        left,
        top,
        right: left + w,
        bottom: top + h,
    }
}
fn value(y: i32, scale: f32) -> u64 {
    let y = y as f32 / scale;
    let (top, bottom) = (TRACK.0 as f32, TRACK.1 as f32);
    ((bottom - y) * 100. / (bottom - top))
        .clamp(0., 100.)
        .round() as u64
}
fn draw(a: &App, scale: f32, volume: u64, hot: bool) -> Option<render::Surface> {
    let px = |n: i32| (n as f32 * scale).round() as i32;
    let (w, h) = (px(SIZE.0), px(SIZE.1));
    let image = render::Surface::new(w, h, |p| p.fill(0))?;
    crate::glass::enable(false);
    crate::glass::set_pastel(
        crate::preferences::preview_pastel(a),
        a.options.pastel_intensity,
    );
    unsafe {
        SetBkMode(image.dc, TRANSPARENT as i32);
    }
    let c = Canvas {
        dc: image.dc,
        w: SIZE.0,
        h: SIZE.1,
        scale,
        hits: vec![],
        hover: None,
    };
    c.fill(0, 0, SIZE.0, SIZE.1, 0, HOVER);
    c.text(
        2,
        8,
        SIZE.0 - 4,
        18,
        &volume.to_string(),
        12,
        600,
        TEXT,
        DT_CENTER,
    );
    let (top, bottom) = TRACK;
    let y = bottom - (bottom - top) * volume.min(100) as i32 / 100;
    let x = SIZE.0 / 2;
    c.fill(x - 2, top, 4, bottom - top, 2, 0x707070);
    let color = if hot { ACCENT } else { TEXT };
    c.fill(x - 2, y, 4, bottom - y, 2, color);
    c.fill(x - 6, y - 6, 12, 12, 6, TEXT);
    // Coins arrondis et liseré, en alpha prémultiplié.
    let pixels = unsafe {
        GdiFlush();
        std::slice::from_raw_parts_mut(image.bits, (w * h) as usize)
    };
    let r = 10. * scale;
    for (i, p) in pixels.iter_mut().enumerate() {
        let (x, y) = ((i as i32 % w) as f32 + 0.5, (i as i32 / w) as f32 + 0.5);
        let dx = (r - x.min(w as f32 - x)).max(0.);
        let dy = (r - y.min(h as f32 - y)).max(0.);
        let edge = if dx > 0. && dy > 0. {
            r - (dx * dx + dy * dy).sqrt()
        } else {
            x.min(w as f32 - x).min(y.min(h as f32 - y))
        };
        let cover = (edge + 0.5).clamp(0., 1.);
        let rim = 26. * (scale + 0.5 - edge).clamp(0., 1.);
        let channel = |shift: u32| {
            let v = ((*p >> shift) & 255) as f32 + rim;
            ((v.min(255.) * cover).round() as u32) << shift
        };
        *p = ((255. * cover).round() as u32) << 24 | channel(16) | channel(8) | channel(0);
    }
    Some(image)
}

impl Window {
    fn volume_level(&self) -> u64 {
        match self.app.preview_slider {
            Some((Action::Volume, value)) => value,
            _ => self.app.player.display_volume(),
        }
    }
    /// Icône du son à l'écran, quand son curseur n'est pas déjà affiché.
    unsafe fn volume_anchor(&self, hwnd: HWND) -> Option<(RECT, RECT)> {
        let find = |act| self.hits.iter().find(|h| h.action == act);
        if !self.pip.active() || find(Action::Volume).is_some() {
            return None;
        }
        let icon = find(Action::Mute)?.rect;
        let (frame, area) = pip::on_screen(hwnd)?;
        let anchor = RECT {
            left: frame.left + icon.left,
            top: frame.top + icon.top,
            right: frame.left + icon.right,
            bottom: frame.top + icon.bottom,
        };
        Some((anchor, area))
    }
    pub(super) fn close_volume(&mut self) {
        if let Some(open) = self.pip.volume.0.take() {
            if open.held {
                self.app.preview_slider = None;
            }
            popup::hide();
        }
    }
    /// 25 fois par seconde : ouvre, met à jour ou ferme le menu.
    pub(super) unsafe fn volume_tick(&mut self, hwnd: HWND) {
        let over_icon = self.hover == Some(Action::Mute);
        if self.pip.volume.0.is_none() && !over_icon {
            return;
        }
        let Some((anchor, area)) = self.volume_anchor(hwnd) else {
            self.close_volume();
            return;
        };
        let level = self.volume_level();
        let scale = self.scale;
        let same = |a: RECT, b: RECT| {
            (a.left, a.top, a.right, a.bottom) == (b.left, b.top, b.right, b.bottom)
        };
        let mut shown = None;
        if let Some(open) = &mut self.pip.volume.0 {
            let away = !(over_icon || open.over || open.held);
            let since = away.then(|| *open.left.get_or_insert_with(Instant::now));
            open.left = since;
            let moved = !same(open.anchor, anchor) || open.scale != scale;
            if since.is_some_and(|t| moved || t.elapsed() > GRACE) {
                self.close_volume();
                return;
            }
            shown = (!moved).then_some(open.shown);
        } else {
            tips::reset();
            self.pip.volume.0 = Some(Open {
                anchor,
                scale,
                over: false,
                held: false,
                left: None,
                shown: (level, false),
            });
        }
        let Some(open) = &mut self.pip.volume.0 else {
            return;
        };
        let look = (level, open.over || open.held);
        if shown != Some(look) {
            open.anchor = anchor;
            open.scale = scale;
            open.shown = look;
            if let Some(image) = draw(&self.app, scale, look.0, look.1) {
                popup::show(hwnd, place(anchor, area, scale), &image);
            }
        }
    }
    pub(super) unsafe fn volume_event(&mut self, hwnd: HWND, event: Event, y: i32) {
        let Some(open) = &mut self.pip.volume.0 else {
            return;
        };
        let level = value(y, open.scale);
        match event {
            Event::Leave => open.over = false,
            Event::Wheel => return self.volume_wheel(hwnd, y),
            Event::Move | Event::Down => {
                open.over = true;
                open.held |= event == Event::Down;
                if open.held {
                    self.app.preview_drag(Action::Volume, level);
                    self.repaint(hwnd);
                }
            }
            Event::Up if std::mem::take(&mut open.held) => {
                self.app.preview_slider = None;
                self.action(hwnd, Action::Volume, level);
                self.repaint(hwnd);
            }
            Event::Up => {}
        }
        self.volume_tick(hwnd);
    }
    /// Molette sur l'icône, le curseur ou le menu.
    pub(super) unsafe fn volume_wheel(&mut self, hwnd: HWND, dy: i32) {
        if dy == 0 || self.app.preview_slider.is_some() || !wheel_step(-dy) {
            return;
        }
        let now = self.app.player.display_volume();
        let level = if dy > 0 {
            (now + 5).min(100)
        } else {
            now.saturating_sub(5)
        };
        self.action(hwnd, Action::Volume, level);
        self.repaint(hwnd);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn menu_touches_its_icon_and_stays_on_screen() {
        let area = RECT {
            left: 0,
            top: 25,
            right: 1440,
            bottom: 900,
        };
        for scale in [1., 1.5, 2.] {
            for x in (0..1400).step_by(20) {
                for y in 25..868 {
                    let icon = RECT {
                        left: x,
                        top: y,
                        right: x + 32,
                        bottom: y + 32,
                    };
                    let r = place(icon, area, scale);
                    assert!(r.left >= area.left && r.right <= area.right);
                    assert!(r.top >= area.top && r.bottom <= area.bottom);
                    assert!(r.bottom == icon.top || r.top == icon.bottom);
                }
            }
        }
    }
    #[test]
    fn pointer_sets_the_whole_range() {
        for scale in [1., 2.] {
            let at = |y: i32| value((y as f32 * scale) as i32, scale);
            assert_eq!((at(0), at(TRACK.0), at(77)), (100, 100, 50));
            assert_eq!((at(TRACK.1), at(SIZE.1)), (0, 0));
        }
    }
    #[test]
    fn menu_draws_in_every_look() {
        let mut a = App::new(false);
        a.act(Action::Demo, 0, None);
        for (i, pastel) in [None, Some(0xb9a7ef)].into_iter().enumerate() {
            a.options.pastel = pastel;
            for level in [0, 34, 100] {
                let s = draw(&a, 2., level, i == 1).unwrap();
                let n = (s.w * s.h) as usize;
                let pixels = unsafe { std::slice::from_raw_parts(s.bits, n) };
                assert_eq!(pixels[0] >> 24, 0);
                assert_eq!(pixels[n / 2 + 40] >> 24, 255);
                if let Some(dir) = std::env::var_os("SILLAGE_MINI_TEST") {
                    let raw = unsafe { std::slice::from_raw_parts(s.bits.cast::<u8>(), n * 4) };
                    let name = format!("v{i}-{level}.bgra");
                    std::fs::write(std::path::PathBuf::from(dir).join(name), raw).unwrap();
                }
            }
        }
        crate::glass::set_pastel(None, 60);
    }
}
