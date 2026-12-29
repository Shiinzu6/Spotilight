//! Ondes derrière les commandes du lecteur. Crêtes et graves de Soloist.
use crate::platform::sys::{Foundation::RECT, Graphics::Gdi::GdiFlush};
use crate::{
    app::App,
    glass,
    platform::{bass, wave},
    render::{rgba, Surface},
    ui::{Canvas, ACCENT, BG},
};
use std::{cell::RefCell, f32::consts::TAU, time::Instant};

#[path = "silk_live.rs"]
mod silk_live;
use silk_live::Silk;
pub(crate) const LIVE: u8 = silk_live::STYLE;
#[derive(Default)]
struct Ripple {
    silk: Silk,
    fading: bool,
    pid: u32,
    demo: bool,
    last: Option<Instant>,

    strip: Option<Surface>,
}
thread_local! { static STATE:RefCell<Ripple> = RefCell::new(Ripple::default()); }

thread_local! { static UNTIL:std::cell::Cell<Option<Instant>>=const{std::cell::Cell::new(None)}; }
pub fn preview(mode: u8) {
    UNTIL.set((mode > 0).then(|| Instant::now() + std::time::Duration::from_secs(5)));
}
pub const REFUSED: &str = crate::langue::a_traduire(
    "Son bloqué pour Soie Live : Réglages → Confidentialité → Audio système.",
);
/// Vrai une seule fois par refus, quand un son audible ne parvient pas à Soie Live.
pub fn refused(a: &App) -> bool {
    thread_local! {static TOLD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };}
    let now = a.options.waves == LIVE
        && a.player.playing()
        && a.player.volume > 0
        && a.connect.selected.is_none()
        && bass::refused();
    now && !TOLD.replace(true)
}
pub fn toggle(a: &App, visible: bool) -> Option<bool> {
    let pid = if visible
        && a.options.waves != 0
        && a.ready()
        && a.player.playing()
        && a.connect.selected.is_none()
        && !a.demo
    {
        a.engine.as_ref().map_or(0, |e| e.pid())
    } else {
        0
    };
    if pid == 0 || a.options.waves != LIVE {
        bass::level(0);
    }
    let demo = pid == 0
        && visible
        && a.options.waves != 0
        && a.view == crate::catalog::View::Preferences
        && UNTIL.get().is_some_and(|t| t > Instant::now());
    STATE.with_borrow_mut(|s| {
        if visible && a.options.waves == LIVE && pid == 0 && !demo && s.silk.opacity > 0. {
            if !s.fading {
                s.fading = true;
                s.pid = 0;
                s.demo = false;
                wave::level(0);
            }
            return None;
        }
        if s.pid == pid && s.demo == demo && !s.fading {
            return None;
        }
        *s = Ripple {
            silk: if a.options.waves == LIVE && (pid != 0 || demo) {
                s.silk
            } else {
                Silk::default()
            },
            pid,
            demo,
            ..Default::default()
        };
        if !demo {
            wave::level(pid);
        }
        Some(pid != 0 || demo)
    })
}

/// Une image de la soie avec un son simulé, pour filmer la démonstration.
#[cfg(test)]
pub fn film(peak: f32, low: f32, dt: f32) {
    STATE.with_borrow_mut(|s| {
        s.silk.low_band(low, dt);
        s.silk.step(peak, dt, false);
    });
}
pub fn active() -> bool {
    STATE.with_borrow(|s| s.pid != 0 || s.demo || s.fading)
}
pub fn recently_drawn() -> bool {
    STATE.with_borrow(|s| s.last.is_some_and(|last| last.elapsed().as_millis() < 32))
}
pub fn sample(a: &App) -> bool {
    STATE.with_borrow_mut(|s| {
        if !s.demo && !s.fading && s.pid == 0 {
            return false;
        }
        let now = Instant::now();
        if a.options.waves == LIVE
            && s.last
                .is_some_and(|last| now.duration_since(last).as_millis() < 2)
        {
            return false;
        }
        let dt = s.last.replace(now).map_or(0.016, |last| {
            now.duration_since(last).as_secs_f32().min(0.06)
        });
        let peak = if s.fading {
            0.
        } else if s.demo {
            0.44 + 0.32 * (s.silk.phase * 4.).sin() + 0.10 * (s.silk.phase * 9.).cos()
        } else {
            wave::level(s.pid)
        };
        if a.options.waves != LIVE {
            return false;
        }
        s.silk.low_band(bass::level(s.pid), dt);
        s.silk.step(peak, dt, s.fading);
        true
    })
}

struct Preview {
    color: u32,
    surface: Surface,
}
thread_local! {
    static PREVIEW:RefCell<Option<Preview>>=const{RefCell::new(None)};
}
const HEIGHT: i32 = 76;

impl Canvas {
    pub fn wave_rect(&self) -> RECT {
        self.rect(0, self.h - 108, self.w, HEIGHT)
    }
    pub fn refresh_wave(&mut self, a: &App) {
        glass::set_pastel(
            crate::preferences::preview_pastel(a),
            a.options.pastel_intensity,
        );
        crate::fonts::set_mode(a.options.font);
        self.fill(
            0,
            self.h - 108,
            self.w,
            HEIGHT,
            0,
            if glass::enabled() { 0x010101 } else { BG },
        );
        let count = self.hits.len();
        self.footer(a);
        self.hits.truncate(count);
    }
    pub fn wave_swatch(&self, x: i32, y: i32, w: i32, on: bool) {
        let color = glass::ink(if on { ACCENT } else { crate::ui::DIM });
        let r = self.rect(x, y, w, 32);
        let (pw, ph) = (r.right - r.left, r.bottom - r.top);
        PREVIEW.with_borrow_mut(|cache| {
            if !cache
                .as_ref()
                .is_some_and(|p| p.color == color && p.surface.w == pw && p.surface.h == ph)
            {
                *cache = Surface::new(pw, ph, |pixels| {
                    paint(pixels, pw, ph, color, self.scale, true, Silk::preview())
                })
                .map(|surface| Preview { color, surface });
            }
            if let Some(p) = cache {
                p.surface.place(self.dc, r);
            }
        });
    }
    pub fn draw_waves(&self, style: u8) {
        if style != LIVE {
            return;
        }
        STATE.with_borrow_mut(|s| {
            if s.silk.opacity <= 0. {
                return;
            }
            let b = self.wave_rect();
            let (w, h) = (b.right - b.left, b.bottom - b.top);
            if !matches!(&s.strip,Some(img) if img.w==w && img.h==h) {
                s.strip = Surface::new(w, h, |p| p.fill(0));
            }
            let Some(image) = &s.strip else {
                return;
            };
            let color = glass::ink(ACCENT);
            let pixels = unsafe {
                GdiFlush();
                std::slice::from_raw_parts_mut(image.bits, (w * h) as usize)
            };
            paint(pixels, w, h, color, self.scale, false, s.silk);
            image.place(self.dc, b);
        })
    }
}

fn paint(pixels: &mut [u32], w: i32, h: i32, color: u32, scale: f32, mini: bool, silk: Silk) {
    pixels.fill(0);
    let width = if mini { 1. } else { scale };
    for x in 0..w {
        let u = x as f32 / w as f32;
        let t = u * TAU;
        let fade = (u.min(1. - u) * 18.).min(1.);
        let mut stroke = |mid: f32, radius: f32, alpha: f32| {
            let y = h as f32 * mid;
            let strength = if mini { (alpha * 2.7).min(1.) } else { alpha };
            for j in ((y - radius - 1.) as i32).max(0)..((y + radius + 1.).ceil() as i32).min(h) {
                let cover = (radius + 0.5 - (j as f32 + 0.5 - y).abs()).clamp(0., 1.);
                let px = &mut pixels[(j * w + x) as usize];
                let prev = *px >> 24;
                let alpha = prev + ((255 - prev) as f32 * cover * strength * fade) as u32;
                *px = rgba(color, alpha.min(if mini { 245 } else { 128 }));
            }
        };
        silk.lines(t, |y, r, a| stroke(y, r * width, a));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn waves_span_footer_and_preserve_controls() {
        let mut a = App::new(false);
        a.act(crate::app::Action::Demo, 0, None);
        a.player.status = "playing".into();
        for scale in [0.85, 1., 1.25, 2.] {
            let frame = Surface::new(2800, 1600, |p| p.fill(0)).unwrap();
            let mut c = Canvas {
                dc: frame.dc,
                w: 1400,
                h: 800,
                scale,
                hover: None,
                hits: vec![],
            };
            STATE.with_borrow_mut(|s| s.silk = Silk::preview());
            c.draw_waves(LIVE);
            let r = c.wave_rect();
            unsafe {
                GdiFlush();
            }
            let pixels = unsafe { std::slice::from_raw_parts(frame.bits, 2800 * 1600) };
            for x in [r.right / 10, r.right / 2, r.right * 9 / 10] {
                assert!((r.top..r.bottom).any(|y| pixels[(y * 2800 + x) as usize] != 0));
            }
            c.footer(&a);
            let hits = c.hits.len();
            c.refresh_wave(&a);
            assert_eq!(hits, c.hits.len());
            assert!(c
                .hits
                .iter()
                .any(|b| b.action == crate::app::Action::Seek && b.hit(c.px(700), c.px(753))));
            if let Some(path) = std::env::var_os("SILLAGE_WAVE_TEST").filter(|_| scale == 1.) {
                unsafe {
                    GdiFlush();
                }
                let mut bytes = Vec::new();
                for y in r.top..r.bottom {
                    bytes.extend_from_slice(unsafe {
                        std::slice::from_raw_parts(
                            frame.bits.add((y * 2800) as usize).cast::<u8>(),
                            5600,
                        )
                    });
                }
                std::fs::write(path, bytes).unwrap();
            }
            STATE.with_borrow_mut(|s| *s = Ripple::default());
        }
    }
}

#[test]
#[ignore = "Mesure locale du pied de page"]
fn bench_live() {
    let mut a = App::new(false);
    a.act(crate::app::Action::Demo, 0, None);
    a.options.waves = LIVE;
    let frame = Surface::new(1920, 1080, |p| p.fill(0)).unwrap();
    let mut c = Canvas {
        dc: frame.dc,
        w: 1920,
        h: 1080,
        scale: 1.,
        hover: None,
        hits: vec![],
    };
    for glass in [false, true] {
        crate::glass::enable(glass);
        a.options.glass = glass;
        let mut times = vec![];
        for i in 0..220 {
            let start = Instant::now();
            STATE.with_borrow_mut(|s| {
                s.silk
                    .step(0.55 + 0.35 * (i as f32 * 0.04).sin(), 1. / 240., false)
            });
            c.refresh_wave(&a);
            unsafe {
                GdiFlush();
            }
            if i >= 20 {
                times.push(start.elapsed().as_micros());
            }
        }
        times.sort();
        println!(
            "glass={glass} footer us p50={} p95={}",
            times[100], times[190]
        );
    }
    crate::glass::enable(false);
}
