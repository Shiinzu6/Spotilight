//! Saisie sur le thread de la fenêtre. WM_CHAR fournit des unités UTF-16.
use crate::platform::sys::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::InvalidateRect,
};
use crate::{app::App, catalog::View, layout::Panes, Action, Window, TOP};
use std::{cell::Cell, ptr::null};

thread_local! {static HIGH: Cell<Option<u16>> = const { Cell::new(None) };}

pub fn reset_input() {
    HIGH.set(None);
}

pub fn character(unit: u16) -> Option<char> {
    let high = HIGH.take();
    let ch = match unit {
        0xd800..=0xdbff => {
            HIGH.set(Some(unit));
            return None;
        }
        0xdc00..=0xdfff => char::decode_utf16([high?, unit]).next()?.ok()?,
        _ => char::from_u32(unit as u32)?,
    };
    // Les raccourcis Ctrl+A et Ctrl+V produisent aussi des caractères de contrôle.
    (ch == '\u{8}' || !ch.is_control()).then_some(ch)
}

impl App {
    pub fn can_filter(&self) -> bool {
        self.tracks_visible()
            && matches!(
                self.view,
                View::Queue
                    | View::History
                    | View::Pins
                    | View::Likes
                    | View::Lists
                    | View::Playlist(_)
                    | View::Results
            )
    }

    pub fn select_editor(&mut self, select: bool) {
        self.select_all = select
            && if self.online.focus {
                !self.online.text.is_empty()
            } else {
                self.searching && !self.query.is_empty()
            };
        self.reset_caret();
    }
}

impl Window {
    /// La saisie globale met à jour l’en-tête et la liste flottante.
    /// Le filtre local ne touche que la colonne centrale.
    pub unsafe fn editor_input(&mut self, hwnd: HWND, input: &str) {
        self.pending = Some(crate::Redraw::Full);
        let view = self.app.view;
        let global = self.app.online.focus;
        self.app.edit(input);
        if view != self.app.view || (global && view == View::Results) {
            InvalidateRect(hwnd, null(), 0);
            return;
        }
        let (w, h, scale) = self.dimensions(hwnd);
        let px = |x: i32| (x as f32 * scale).round() as i32;
        let rect = if global {
            // Inclure le panneau précédent quand il disparaît ou se réduit à « Recherche en cours ».
            let old = self
                .hits
                .iter()
                .filter(|hit| hit.action == Action::Global)
                .map(|hit| hit.rect.bottom)
                .max()
                .unwrap_or_default();
            RECT {
                left: 0,
                top: 0,
                right: px(w),
                bottom: old.max(px(TOP + 94)) + px(12) + 1,
            }
        } else {
            let p = Panes::at(&self.app, w, h);
            RECT {
                left: px(p.left),
                top: px(TOP),
                right: px(p.end),
                bottom: px(p.bottom),
            }
        };
        InvalidateRect(hwnd, &rect, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unicode_and_shortcut_characters() {
        reset_input();
        assert_eq!(character(1), None);
        assert_eq!(character(22), None);
        assert_eq!(character(8), Some('\u{8}'));
        let text: String = "Été 🐦".encode_utf16().filter_map(character).collect();
        assert_eq!(text, "Été 🐦");
    }

    #[test]
    fn replacing_and_erasing_selection_in_each_editor() {
        let mut a = App::new(false);
        a.act(Action::Demo, 0, None);
        for field in [Action::Search, Action::Global] {
            a.act(field, 0, None);
            a.edit("avant");
            a.select_editor(true);
            assert!(a.select_all);
            a.edit("été 🐦");
            assert!(!a.select_all);
            let current = if field == Action::Search {
                &a.query
            } else {
                &a.online.text
            };
            assert_eq!(current, "été 🐦");
            a.select_editor(true);
            a.edit("\u{8}");
            assert!(!a.select_all);
            assert!(a.query.is_empty() && a.online.text.is_empty());
            assert!(a.searching || a.online.focus);
        }
        for view in [View::Artist, View::Album] {
            a.view = view;
            assert!(!a.can_filter());
        }
    }

    #[test]
    fn typing_repaints_header_without_changing_click_targets() {
        use crate::platform::sys::Graphics::Gdi::{
            GdiFlush, GetPixel, IntersectClipRect, RestoreDC, SaveDC,
        };
        use crate::{render::Surface, ui::Canvas};
        use std::time::Instant;
        let mut a = App::new(false);
        a.act(Action::Demo, 0, None);
        a.act(Action::Global, 0, None);
        let (w, h) = (1920, 1020);
        let target = Surface::new(w, h, |_| {}).unwrap();
        let dc = target.dc;
        let mut canvas = Canvas {
            dc,
            w,
            h,
            scale: 1.,
            hover: None,
            hits: Vec::new(),
        };
        let mut timings = [Vec::new(), Vec::new()];
        for i in 0..15 {
            a.edit("a");
            let mut first = Vec::new();
            for pass in 0..2 {
                let clip = (i + pass) % 2;
                let t = Instant::now();
                let saved = unsafe { SaveDC(dc) };
                if clip == 1 {
                    unsafe {
                        IntersectClipRect(dc, 0, 0, w, TOP + 107);
                    }
                }
                a.fit(w, h);
                canvas.hits.clear();
                canvas.draw(&a);
                canvas.suggestions(&a);
                unsafe {
                    RestoreDC(dc, saved);
                    GdiFlush();
                }
                if i >= 3 {
                    timings[clip].push(t.elapsed().as_micros());
                }
                if pass == 0 {
                    first.extend(canvas.hits.iter().map(|h| h.action));
                } else {
                    assert!(first
                        .iter()
                        .copied()
                        .eq(canvas.hits.iter().map(|h| h.action)));
                }
            }
        }
        for t in &mut timings {
            t.sort_unstable();
        }
        println!(
            "Saisie, rendu médian hors écran 1920 × 1020, complet {} µs, partiel {} µs",
            timings[0][6], timings[1][6]
        );
        a.select_editor(true);
        canvas.hits.clear();
        canvas.draw(&a);
        let field = canvas
            .hits
            .iter()
            .find(|h| h.action == Action::Global)
            .unwrap();
        // Le fond coloré commence avec le texte et s'arrête avant le bord du champ.
        let x = field.rect.left + 45;
        assert_eq!(unsafe { GetPixel(dc, x, 20) }, 0xb96119);
        assert_ne!(unsafe { GetPixel(dc, field.rect.right - 20, 20) }, 0xb96119);
    }
}
