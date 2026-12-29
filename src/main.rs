#![cfg_attr(windows, windows_subsystem = "windows")]
/// Texte propre au système : version Windows, puis version Mac.
#[macro_export]
macro_rules! os {
    ($windows:expr, $mac:expr) => {
        if cfg!(windows) {
            $windows
        } else {
            $mac
        }
    };
}
// En tête : la macro `trf!` sert dans tous les modules suivants.
#[macro_use]
mod langue;
mod account;
mod app;
mod art;
mod audio;
mod blend_input;
mod blends;
mod cast;
mod catalog;
mod connect;
mod dates;
mod discography;
mod editing;
mod engine;
mod explore;
mod features;
mod fonts;
mod formats;
mod glass;
mod icons;
mod jam;
mod layout;
mod lettering;
mod library_order;
mod lyrics;
mod menu_input;
mod mix;
mod now;
mod onboarding;
mod palette;
mod panels;
mod preferences;
mod remote;
mod render;
mod results;
mod sidebar;
mod soloist_key;
mod slide;
mod suggestions;
mod tips;
mod track_actions;
mod track_menu;
use crate::langue::tr;
use layout::{Drag, Handle, Panes, FOOT, TOP};
#[cfg(test)]
mod film;
mod pip;
mod platform;
mod player;
mod playlist_picker;
mod queue_drag;
mod queue_edit;
mod ripple;
#[cfg(test)]
mod screens;
mod ui;
mod update;
mod volume;
use crate::platform::{
    app::{clipboard, copy_text, fallback, open_url, precise_wheel, wheel_step},
    sys::{
        Foundation::*,
        Graphics::Gdi::*,
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};
use app::{Action, App};
use std::{
    cell::RefCell,
    ptr::{null, null_mut},
};
use ui::{Canvas, Hit};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Redraw {
    Tip,
    Wave,
    Full,
    Page,
    Now,
}

struct Window {
    pip: pip::Mini,
    pending: Option<Redraw>,
    animation: Option<std::time::Instant>,
    scene: Option<glass::Scene>,
    frame: Option<(i32, i32, render::Surface)>,
    slider: Option<Hit>,
    queue_drag: Option<queue_drag::Drag>,
    app: App,
    hits: Vec<Hit>,
    hover: Option<Action>,
    scale: f32,
}

thread_local! {static WINDOW:RefCell<Option<Window>>=const{RefCell::new(None)};}
unsafe fn copy_redirect(hwnd: HWND) -> bool {
    copy_text(hwnd, account::REDIRECT)
}
impl Window {
    fn live_glass(&self) -> bool {
        self.app.options.glass
            && self.app.options.waves == ripple::LIVE
            && !self.pip.active()
            && self.app.ready()
            && ripple::active()
            && self
                .scene
                .as_ref()
                .and_then(glass::Scene::frame_signal)
                .is_some()
    }
    fn frame_signal(&self) -> Option<HANDLE> {
        if self.app.options.glass
            && !self.pip.active()
            && (tips::animating()
                || self.app.slide.active()
                || self.app.page.pos != self.app.page.target
                || (self.app.panel && self.app.now_scroll.pos != self.app.now_scroll.target))
        {
            self.scene.as_ref()?.frame_signal()
        } else {
            None
        }
    }
    unsafe fn animation_frame(&mut self, hwnd: HWND) {
        let now = std::time::Instant::now();
        let ms = self
            .animation
            .replace(now)
            .map_or(0., |prev| now.duration_since(prev).as_secs_f32() * 1000.);
        let page = self.app.page.advance(ms);
        let now = if self.app.pane == panels::Pane::Lyrics && self.app.lyrics.following() {
            self.app.now_scroll.lyric_step(ms)
        } else {
            self.app.now_scroll.advance(ms)
        };
        let preview = self.app.panel
            && self.app.pane == panels::Pane::Now
            && self.app.lyrics.preview.lyric_step(ms);
        let other = self.app.cover_color.advance(ms)
            | self.app.advance_filter()
            | self.app.slide.active()
            | self.pip.moving()
            | preview
            | self.app.rail.advance(ms);
        let tip = tips::advance();
        if other || (page && now) || (tip && (page || now)) {
            self.repaint(hwnd);
        } else if now {
            self.request_region(hwnd, Redraw::Now);
        } else if page {
            self.scroll_frame(hwnd);
        } else if tip {
            self.request_region(hwnd, Redraw::Tip);
        } else {
            KillTimer(hwnd, 2);
            self.animation = None;
        }
    }
    unsafe fn animate(&mut self, hwnd: HWND) {
        if self.animation.is_none() {
            self.animation = Some(std::time::Instant::now());
            SetTimer(hwnd, 2, 10, None);
        }
    }
    unsafe fn repaint(&mut self, hwnd: HWND) {
        self.pending = Some(Redraw::Full);
        InvalidateRect(hwnd, null(), 0);
    }
    unsafe fn scroll_frame(&mut self, hwnd: HWND) {
        // A pending full repaint always wins (cover, resize, playback…).
        self.request_region(hwnd, Redraw::Page);
    }
    unsafe fn request_region(&mut self, hwnd: HWND, region: Redraw) {
        let pending = self.pending.get_or_insert(region);
        if *pending != region {
            *pending = Redraw::Full;
        }
        InvalidateRect(hwnd, null(), 0);
    }
    unsafe fn action(&mut self, hwnd: HWND, a: Action, pct: u64) {
        editing::reset_input();
        if matches!(a, Action::Mini | Action::ExitMini) {
            if self.slider.is_none() && self.app.drag.is_none() {
                self.toggle_mini(hwnd);
            }
            return;
        }
        if let Action::SuggestStep(forward) = a {
            self.app.step_popup(self.dimensions(hwnd).1, forward);
            self.repaint(hwnd);
            return;
        }
        let system = match a {
            Action::Minimize => Some(SC_MINIMIZE),
            Action::Maximize => Some(if IsZoomed(hwnd) != 0 {
                SC_RESTORE
            } else {
                SC_MAXIMIZE
            }),
            Action::Quit => Some(SC_CLOSE),
            _ => None,
        };
        if let Some(cmd) = system {
            PostMessageW(hwnd, WM_SYSCOMMAND, cmd as usize, 0);
            return;
        }
        if a == Action::CopyRedirect {
            self.app.guide.copied = copy_redirect(hwnd);
            if !self.app.guide.copied {
                self.app
                    .tell(tr("Copie l’adresse affichée dans Redirect URIs."));
            }
        }
        if matches!(a, Action::KeyPage | Action::Download) {
            let url = if a == Action::KeyPage {
                "https://developer.spotify.com/dashboard/soloist"
            } else {
                "https://developer.spotify.com/personal/documentation/soloist/reference/downloads-and-updates"
            };
            if !open_url(hwnd, url) {
                self.app.tell(tr("Impossible d’ouvrir le navigateur."));
            } else if a == Action::KeyPage {
                self.app.guide.key_opened = true;
            }
        } else {
            let s = if matches!(
                a,
                Action::Paste
                    | Action::PasteBlend
                    | Action::Join
                    | Action::SignIn
                    | Action::PasteKey
                    | Action::PasteLyrics
            ) {
                clipboard(hwnd)
            } else {
                None
            };
            let action = if a == Action::Paste && s.as_deref().and_then(jam::invitation).is_some() {
                Action::Join
            } else {
                a
            };
            let (w, h, _) = self.dimensions(hwnd);
            let panes = Panes::at(&self.app, w, h);
            if action == Action::Sidebar {
                if panes.left == layout::MINI && self.app.expanded && panes.right > 0 {
                    self.app.panel = false;
                    self.app.expanded = false;
                }
            }
            if action == Action::ExpandLibrary {
                let target = if panes.left >= layout::INSET + layout::MAX {
                    320
                } else {
                    layout::MAX
                };
                self.app.resize(Handle::Left, layout::INSET + target, w, h);
                self.app.slide.glide(panes.left - layout::INSET);
                self.app.save_layout();
                self.repaint(hwnd);
                return;
            }
            self.app.act(action, pct, s);
            if action == Action::Sidebar {
                self.app.slide.glide(panes.left - layout::INSET);
            }
            if self.app.advance_filter() {
                self.animate(hwnd);
            }
            if matches!(
                action,
                Action::Panel
                    | Action::Sidebar
                    | Action::ToggleGrid
                    | Action::Density
                    | Action::ExpandLibrary
                    | Action::ArtMode
            ) {
                self.app.save_layout()
            }
        }
        self.hover = None;
        self.repaint(hwnd);
    }
    unsafe fn paint(&mut self, hwnd: HWND) {
        let mut ps = PAINTSTRUCT::default();
        let region = self.pending.take().unwrap_or(Redraw::Full);
        let screen = BeginPaint(hwnd, &mut ps);
        let mut rect = RECT::default();
        GetClientRect(hwnd, &mut rect);
        if rect.right < 1 || rect.bottom < 1 {
            EndPaint(hwnd, &ps);
            return;
        }
        let (w, h, scale) = self.dimensions(hwnd);
        self.app.maximized = IsZoomed(hwnd) != 0;
        if !self.pip.active() && region != Redraw::Wave {
            self.app.fit(w, h);
            if self.app.slide.active() {
                self.animate(hwnd);
            }
            // A stationary pointer must not pin a tooltip to a moving lyric.
            if self.app.pane == panels::Pane::Lyrics
                && self.app.now_scroll.pos != self.app.now_scroll.target
                && matches!(self.hover, Some(Action::LyricAt(_)))
            {
                self.hover = None;
                tips::reset();
            }
        }
        if !self.pip.active()
            && self.app.panel
            && ((self.app.pane == panels::Pane::Lyrics
                && self.app.now_scroll.pos != self.app.now_scroll.target)
                || (self.app.pane == panels::Pane::Now
                    && self.app.lyrics.preview.pos != self.app.lyrics.preview.target))
        {
            self.animate(hwnd);
        }
        // Tampon libéré au repos : le relire évite de tout redessiner.
        #[cfg(target_os = "macos")]
        if self.frame.is_none() {
            self.frame = self
                .scene
                .as_ref()
                .and_then(|s| s.restore(rect.right, rect.bottom))
                .map(|b| (rect.right, rect.bottom, b));
        }
        let new_frame =
            !matches!(&self.frame,Some((fw,fh,_)) if *fw==rect.right && *fh==rect.bottom);
        if new_frame {
            self.frame = None;
            self.frame = render::Surface::new(rect.right, rect.bottom, |pixels| pixels.fill(0))
                .map(|b| (rect.right, rect.bottom, b));
        }
        let mem = self
            .frame
            .as_ref()
            .map(|(_, _, frame)| frame.dc)
            .unwrap_or(screen);
        let now_only = region == Redraw::Now;
        let partial = match region {
            Redraw::Full | Redraw::Wave | Redraw::Tip => false,
            Redraw::Page => {
                !self.app.large_lyrics()
                    && self.scene.is_some()
                    && self.app.options.glass
                    && matches!(
                        self.app.view,
                        catalog::View::Likes
                            | catalog::View::Playlist(_)
                            | catalog::View::Preferences
                    )
            }
            Redraw::Now if self.app.large_lyrics() => self.app.lyrics.has_lines(),
            Redraw::Now => {
                Panes::at(&self.app, w, h).right > 0
                    && matches!(
                        self.app.pane,
                        panels::Pane::Queue | panels::Pane::History | panels::Pane::Lyrics
                    )
            }
        } && !self.pip.active()
            && self.app.tracks_visible()
            && !self.app.online.focus
            && !self.app.profile_menu
            && self.app.track_menu.is_none()
            && self.app.picker.is_none()
            && self.app.import.is_none()
            && self.app.notice.is_empty()
            && (now_only || self.hover.is_none())
            && !self.hits.is_empty()
            && mem != screen
            && !new_frame;
        let tip_rect =
            tips::region().filter(|_| region == Redraw::Tip && !new_frame && mem != screen);
        let wave_only = region == Redraw::Wave
            && !new_frame
            && mem != screen
            && !self.pip.active()
            && self.app.ready();
        let live_frame = self.live_glass() && IsIconic(hwnd) == 0;
        if live_frame {
            ripple::sample(&self.app);
        }
        let mut canvas = Canvas {
            dc: mem,
            scale,
            w,
            h,
            hover: self.hover,
            hits: {
                if !partial && !wave_only && tip_rect.is_none() {
                    self.hits.clear();
                }
                std::mem::take(&mut self.hits)
            },
        };
        // BeginPaint limite l'écran, mais le tampon mémoire a son propre clip.
        // Une frappe n'a pas à redessiner les pochettes hors de la zone invalidée.
        // No-redirection windows can return an empty GDI paint rect even
        // when the composition surface needs a complete repaint.
        let dirty = if let Some(r) = tip_rect {
            r
        } else if wave_only {
            canvas.wave_rect()
        } else if partial && now_only {
            canvas.now_region(&self.app)
        } else if partial {
            let p = Panes::at(&self.app, w, h);
            canvas.rect(p.left, TOP, p.end - p.left, p.bottom - TOP)
        } else if self.scene.is_some() {
            rect
        } else {
            ps.rcPaint
        };
        let saved = if mem != screen { SaveDC(mem) } else { 0 };
        if saved != 0 {
            IntersectClipRect(mem, dirty.left, dirty.top, dirty.right, dirty.bottom);
        }
        glass::enable(self.scene.is_some() && self.app.options.glass);
        // `enable` oublie le Pastel. Le voile de la fenêtre en dépend, même quand
        // seule une infobulle est redessinée.
        glass::set_pastel(
            preferences::preview_pastel(&self.app),
            self.app.options.pastel_intensity,
        );
        #[cfg(target_os = "macos")]
        {
            platform::glass::set_look(self.app.options.blur, self.app.options.tint);
            let r = canvas.wave_rect();
            let mini = self.pip.active();
            let top = r.top.max(0);
            platform::glass::set_band(top, if mini { top } else { r.bottom });
        }
        if tip_rect.is_some() && saved != 0 {
            tips::repaint(&canvas);
        } else if wave_only && saved != 0 {
            canvas.refresh_wave(&self.app);
            tips::paint_region(&mut canvas, &self.app, dirty);
        } else if partial && saved != 0 {
            if now_only {
                canvas.draw_now_region(&self.app);
                tips::paint_region(&mut canvas, &self.app, dirty);
            } else {
                canvas.draw_region(&self.app, true);
            }
        } else {
            canvas.hits.clear();
            if self.pip.active() {
                let plan = self.pip.plan(w, h, &self.app);
                render::RESIZING.set(self.pip.moving());
                canvas.mini_plan(&self.app, &plan);
                render::RESIZING.set(false);
            } else {
                // Les rafraîchissements complets peuvent retarder WM_TIMER pendant un glisser.
                if !live_frame && self.app.options.waves == ripple::LIVE && self.app.ready() {
                    ripple::sample(&self.app);
                }
                canvas.draw(&self.app);
                canvas.suggestions(&self.app);
                canvas.track_menu(&self.app);
                canvas.playlist_picker(&self.app);
                canvas.import_box(&self.app);
            }
            tips::paint(&mut canvas, &self.app);
        }
        if self.pip.moving() {
            self.animate(hwnd);
        }
        if saved != 0 {
            RestoreDC(mem, saved);
        }
        // Deux zones modifiées, une seule présentation DXGI.
        let mut extra = None;
        if live_frame && (partial || tip_rect.is_some()) && saved != 0 {
            let r = canvas.wave_rect();
            let clip = SaveDC(mem);
            if clip != 0 {
                IntersectClipRect(mem, r.left, r.top, r.right, r.bottom);
                canvas.refresh_wave(&self.app);
                tips::paint_region(&mut canvas, &self.app, r);
                RestoreDC(mem, clip);
                extra = Some(r);
            }
        }
        self.hits = canvas.hits;
        let mut presented = false;
        if let (Some(scene), Some((_, _, frame))) = (&mut self.scene, &self.frame) {
            match scene.present(frame, dirty, extra, self.app.options.opacity) {
                Ok(()) => presented = true,
                Err(_) => {
                    self.scene = None;
                    self.app.options.glass_unavailable = true;
                    glass::enable(false);
                    fallback(hwnd);
                    self.app
                        .tell(tr("Verre indisponible. Affichage classique activé."));
                    self.repaint(hwnd);
                }
            }
        }
        if mem != screen && !presented {
            BitBlt(
                screen,
                dirty.left,
                dirty.top,
                dirty.right - dirty.left,
                dirty.bottom - dirty.top,
                mem,
                dirty.left,
                dirty.top,
                SRCCOPY,
            );
        }
        EndPaint(hwnd, &ps);
    }
    unsafe fn dimensions(&self, hwnd: HWND) -> (i32, i32, f32) {
        let mut r = RECT::default();
        GetClientRect(hwnd, &mut r);
        let (desired, mw, mh) = if self.pip.active() {
            let (w, h) = formats::MIN;
            (self.scale, w as f32, h as f32)
        } else {
            (self.scale * self.app.options.zoom as f32 / 100., 850., 570.)
        };
        let scale = desired
            .min(r.right as f32 / mw)
            .min(r.bottom as f32 / mh)
            .max(0.01);
        (
            (r.right as f32 / scale).round() as i32,
            (r.bottom as f32 / scale).round() as i32,
            scale,
        )
    }
    fn begin_drag(&mut self, kind: Handle, p: Panes, x: i32, y: i32) {
        if kind == Handle::Now {
            self.app.lyrics.manual();
        }
        let delta = match kind {
            Handle::Left => x - p.left,
            Handle::Right => x - p.end,
            Handle::Page | Handle::Rail | Handle::Now => {
                let (m, start, end) = self.scroll_area(kind, p);
                let (top, len) = layout::scroll_thumb(m, start, end);
                if (top..top + len).contains(&y) {
                    y - top
                } else {
                    len / 2
                }
            }
        };
        self.app.drag = Some(Drag {
            handle: kind,
            delta,
        });
        self.app.hot_handle = Some(kind);
        self.hover = None;
    }
    fn drag_to(&mut self, d: Drag, w: i32, h: i32, x: i32, y: i32, moved: bool) {
        let p = Panes::at(&self.app, w, h);
        match d.handle {
            Handle::Left | Handle::Right => {
                if moved {
                    self.app.resize(d.handle, x - d.delta, w, h);
                    if d.handle == Handle::Left {
                        self.app.slide.hold(x - d.delta - layout::INSET);
                    }
                }
            }
            Handle::Page | Handle::Rail | Handle::Now => {
                let (m, start, end) = self.scroll_area(d.handle, p);
                let (_, len) = layout::scroll_thumb(m, start, end);
                let span = (end - start - len).max(1);
                m.jump(
                    ((y - d.delta - start).clamp(0, span) as i64 * m.max as i64 / span as i64)
                        as i32,
                );
            }
        }
    }
    fn finish_drag(&mut self) {
        if let Some(drag) = self.app.drag.take() {
            self.app.slide.release();
            if matches!(drag.handle, Handle::Left | Handle::Right) {
                self.app.save_layout()
            }
        }
        self.app.hot_handle = None;
    }
    fn scroll_area(&mut self, handle: Handle, p: Panes) -> (&mut layout::Motion, i32, i32) {
        match handle {
            Handle::Rail => (&mut self.app.rail, p.rail_top(), p.bottom - 8),
            Handle::Now => (&mut self.app.now_scroll, TOP + 64, p.bottom - 4),
            _ => (&mut self.app.page, TOP + 3, p.bottom - 3),
        }
    }
    unsafe fn handle(&mut self, hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_SETCURSOR
                if lp as u16 == HTCLIENT as u16
                    && matches!(self.app.hot_handle, Some(Handle::Left | Handle::Right)) =>
            {
                SetCursor(LoadCursorW(null_mut(), IDC_SIZEWE));
                return Some(1);
            }
            WM_NCHITTEST => {
                let mut p = POINT {
                    x: lp as i16 as i32,
                    y: (lp >> 16) as i16 as i32,
                };
                ScreenToClient(hwnd, &mut p);
                let mut r = RECT::default();
                GetClientRect(hwnd, &mut r);
                let d = (5. * self.scale).round() as i32;
                let edge = if IsZoomed(hwnd) != 0 {
                    0
                } else {
                    match (p.x < d, p.x >= r.right - d, p.y < d, p.y >= r.bottom - d) {
                        (true, _, true, _) => HTTOPLEFT,
                        (_, true, true, _) => HTTOPRIGHT,
                        (true, _, _, true) => HTBOTTOMLEFT,
                        (_, true, _, true) => HTBOTTOMRIGHT,
                        (true, _, _, _) => HTLEFT,
                        (_, true, _, _) => HTRIGHT,
                        (_, _, true, _) => HTTOP,
                        (_, _, _, true) => HTBOTTOM,
                        _ => 0,
                    }
                };
                if edge != 0 {
                    return Some(edge as isize);
                }
                if (self.pip.active() || p.y < (self.dimensions(hwnd).2 * 62.) as i32)
                    && !self.hits.iter().any(|b| b.hit(p.x, p.y))
                {
                    return Some(HTCAPTION as isize);
                }
                return Some(HTCLIENT as isize);
            }
            WM_NCLBUTTONDBLCLK if self.pip.active() && wp == HTCAPTION as usize => {
                self.toggle_mini(hwnd);
            }
            WM_SYSCOMMAND if self.pip.active() && wp & 0xfff0 == SC_MAXIMIZE as usize => {
                self.toggle_mini(hwnd)
            }
            WM_PAINT => self.paint(hwnd),
            WM_SIZE => {
                if wp == SIZE_MINIMIZED as usize {
                    self.frame = None;
                }
                self.repaint(hwnd);
            }
            WM_GETMINMAXINFO => {
                let info = &mut *(lp as *mut MINMAXINFO);
                info.ptMinTrackSize = if self.pip.active() {
                    pip::Mini::minimum(self.scale)
                } else {
                    POINT { x: 790, y: 555 }
                };
            }
            WM_ERASEBKGND => return Some(1),
            WM_TIMER if wp == 2 => {
                // The normal timer remains a fallback for other panes and modal loops.
                if self.frame_signal().is_some()
                    && self.animation.is_some_and(|t| t.elapsed().as_millis() < 40)
                {
                    return Some(0);
                }
                self.animation_frame(hwnd);
            }
            WM_TIMER if wp == 3 => {
                if IsIconic(hwnd) == 0
                    && !self.pip.active()
                    && self.pending.is_none()
                    && self.app.ready()
                    && (self.app.options.waves == ripple::LIVE
                        || (self.slider.is_none()
                            && self.app.drag.is_none()
                            && self.animation.is_none()
                            && !self.app.online.focus
                            && !self.app.profile_menu))
                    && !(self.live_glass() && ripple::recently_drawn())
                    && ripple::sample(&self.app)
                {
                    self.request_region(hwnd, Redraw::Wave);
                }
            }
            WM_TIMER => {
                if self.app.updater.take_quit() {
                    PostMessageW(hwnd, WM_SYSCOMMAND, SC_CLOSE as usize, 0);
                }
                #[cfg(target_os = "macos")]
                if self.pending.is_none() && self.scene.as_mut().is_some_and(|s| s.rest()) {
                    self.frame = None;
                }
                self.volume_tick(hwnd);
                let hover = self.hover.filter(|_| !self.pip.volume.open());
                let changed = self.app.tick() | tips::tick(hover);
                let visible = IsIconic(hwnd) == 0 && !self.pip.active();
                if let Some(start) = ripple::toggle(&self.app, visible) {
                    if start {
                        SetTimer(hwnd, 3, 16, None);
                    } else {
                        KillTimer(hwnd, 3);
                        if visible {
                            self.repaint(hwnd);
                        }
                    }
                }
                if ripple::refused(&self.app) {
                    self.app.tell(tr(ripple::REFUSED));
                    self.repaint(hwnd);
                }
                if (tips::animating() || self.app.cover_color.animating()) && IsIconic(hwnd) == 0 {
                    self.animate(hwnd);
                }
                if changed && IsIconic(hwnd) == 0 {
                    self.repaint(hwnd);
                }
            }
            0x02a3 => {
                // WM_MOUSELEAVE
                tips::reset();
                self.hover = None;
                self.repaint(hwnd);
            }
            WM_CANCELMODE | WM_CAPTURECHANGED => {
                self.app.order.drag = None;
                self.queue_drag = None;
                tips::reset();
                self.slider = None;
                self.app.preview_slider = None;
                self.finish_drag();
                if msg == WM_CANCELMODE && GetCapture() == hwnd {
                    ReleaseCapture();
                }
                self.repaint(hwnd);
            }
            WM_RBUTTONUP if self.queue_drag.is_some() => return Some(0),
            WM_RBUTTONUP | WM_MOUSEWHEEL if self.app.import.is_some() => return Some(0),
            WM_RBUTTONUP | WM_MOUSEWHEEL | WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP
            | WM_CHAR | WM_KEYDOWN
                if self.app.picker.is_some() =>
            {
                self.picker_message(hwnd, msg, wp, lp);
                return Some(0);
            }
            WM_RBUTTONUP
                if !self.pip.active() && self.app.drag.is_none() && self.slider.is_none() =>
            {
                let px = lp as i16 as i32;
                let py = (lp >> 16) as i16 as i32;
                let (_, height, scale) = self.dimensions(hwnd);
                let y = (py as f32 / scale).floor() as i32;
                if self.app.ready()
                    && self.app.track_menu.is_none()
                    && (height - 108..height - 32).contains(&y)
                {
                    tips::reset();
                    self.action(hwnd, Action::Adjust(preferences::Setting::Waves), 0);
                    self.app.tell(if self.app.options.waves == ripple::LIVE {
                        tr("Soie Live activée")
                    } else {
                        tr("Soie Live désactivée")
                    });
                    return Some(0);
                }
                if self.app.track_menu.is_some() {
                    self.menu_input(hwnd, Action::DismissTrackMenu);
                } else if let Some(hit) = self.hits.iter().rev().find(|h| h.hit(px, py)) {
                    if let Action::Go(catalog::View::Playlist(i)) = hit.action {
                        if (px as f32 / scale)
                            < Panes::at(&self.app, self.dimensions(hwnd).0, height).left as f32
                        {
                            tips::reset();
                            self.app.toggle_playlist_pin(i);
                            self.hover = None;
                            self.repaint(hwnd);
                            return Some(0);
                        }
                    }
                    self.open_track_menu(
                        hwnd,
                        hit.action,
                        (px as f32 / scale) as i32,
                        (py as f32 / scale) as i32,
                    );
                }
                return Some(0);
            }
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP => {
                if msg == WM_MOUSEMOVE {
                    tips::pointer(lp as i16 as i32, (lp >> 16) as i16 as i32);
                    TrackMouseEvent(&mut TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    });
                } else {
                    tips::reset();
                }
                let (w, h, scale) = self.dimensions(hwnd);
                let px = lp as i16 as i32;
                let py = (lp >> 16) as i16 as i32;
                let x = (px as f32 / scale).floor() as i32;
                let y = (py as f32 / scale).floor() as i32;
                let p = Panes::at(&self.app, w, h);
                if self.app.import.is_some() {
                    use Action::*;
                    let action = self
                        .hits
                        .iter()
                        .rev()
                        .find(|h| h.hit(px, py))
                        .map(|h| h.action)
                        .filter(|a| matches!(a, CloseBlend | PasteBlend | SaveBlend | BlendField))
                        .unwrap_or(CloseBlend);
                    if msg == WM_MOUSEMOVE {
                        SetCursor(LoadCursorW(
                            null_mut(),
                            if action == BlendField {
                                IDC_IBEAM
                            } else {
                                IDC_HAND
                            },
                        ));
                        if self.hover != Some(action) {
                            self.hover = Some(action);
                            self.repaint(hwnd);
                        }
                    } else if msg == WM_LBUTTONUP {
                        self.action(hwnd, action, 0);
                    }
                    return Some(0);
                }
                if self.app.track_menu.is_some() {
                    let action = self
                        .hits
                        .iter()
                        .rev()
                        .find(|h| h.hit(px, py))
                        .map_or(Action::DismissTrackMenu, |h| h.action);
                    if msg == WM_MOUSEMOVE {
                        SetCursor(LoadCursorW(
                            null_mut(),
                            if action == Action::DismissTrackMenu {
                                IDC_ARROW
                            } else {
                                IDC_HAND
                            },
                        ));
                        if self.hover != Some(action) {
                            self.hover = Some(action);
                            self.repaint(hwnd);
                        }
                    } else if msg == WM_LBUTTONUP {
                        self.menu_input(hwnd, action);
                    }
                    return Some(0);
                }
                let over_popup = self.app.online.focus
                    && self
                        .hits
                        .iter()
                        .rev()
                        .find(|hit| hit.hit(px, py))
                        .is_some_and(|h| {
                            matches!(
                                h.action,
                                Action::Global
                                    | Action::TrackDots(track_menu::Source::Search(_))
                                    | Action::SuggestLike(_)
                                    | Action::SuggestAlbum(_)
                                    | Action::SuggestArtist(_)
                                    | Action::SuggestStep(_)
                                    | Action::SuggestPlay(_)
                                    | Action::ShowResults
                            )
                        });
                let handle = if self.pip.active() || over_popup || self.app.profile_menu {
                    None
                } else {
                    p.handle(&self.app, x, y)
                };
                if self.queue_drag.is_some()
                    || (msg == WM_LBUTTONDOWN
                        && handle.is_none()
                        && !self.app.profile_menu
                        && !self.app.online.focus
                        && !self.pip.active()
                        && self.app.panel
                        && self.app.pane == panels::Pane::Queue
                        && self.app.can_edit_queue())
                {
                    let hit = self
                        .hits
                        .iter()
                        .rev()
                        .find(|h| h.hit(px, py))
                        .map(|h| h.action);
                    if msg == WM_LBUTTONDOWN {
                        self.queue_drag = queue_drag::Drag::begin(&self.app, hit, x, y);
                        if self.queue_drag.is_some() {
                            SetCapture(hwnd);
                        }
                    }
                    if let Some(drag) = self.queue_drag.as_mut() {
                        let drop = drag.update(&self.app, hit, x, y);
                        let moving = drag.moving;
                        if msg == WM_LBUTTONUP {
                            let drag = self.queue_drag.take().unwrap();
                            self.hover = None;
                            ReleaseCapture();
                            if let Some(action) = drag.finish(&mut self.app, drop) {
                                self.action(hwnd, action, 0);
                            }
                            self.repaint(hwnd);
                        } else if moving {
                            tips::reset();
                            SetCursor(LoadCursorW(null_mut(), IDC_SIZEALL));
                            let near = if y < TOP + 92 {
                                -48
                            } else if y > p.bottom - 28 {
                                48
                            } else {
                                0
                            };
                            if near != 0
                                && drop.is_some()
                                && (self.app.now_scroll.target - self.app.now_scroll.pos).abs() < 45
                            {
                                self.app.now_scroll.aim(near);
                                self.animate(hwnd);
                            }
                            if self.hover != drop {
                                self.hover = drop;
                                self.repaint(hwnd);
                            }
                        }
                        return Some(0);
                    }
                }
                if self.app.order.drag.is_some()
                    || (msg == WM_LBUTTONDOWN
                        && handle.is_none()
                        && !self.app.profile_menu
                        && !self.pip.active()
                        && !self.app.online.focus
                        && x < p.left)
                {
                    let card = self
                        .hits
                        .iter()
                        .rev()
                        .find(|h| h.hit(px, py))
                        .filter(|_| x < p.left)
                        .map(|h| h.action);
                    if msg == WM_LBUTTONDOWN {
                        if let Some(Action::Go(catalog::View::Playlist(i))) = card {
                            self.app.start_card(i, x, y);
                            SetCapture(hwnd);
                        }
                    }
                    if self.app.order.drag.is_some() {
                        let moving = self.app.move_card(x, y, card);
                        if msg == WM_LBUTTONUP {
                            let click = self.app.drop_card();
                            ReleaseCapture();
                            self.hover = None;
                            if let Some(action) = click {
                                self.action(hwnd, action, 0);
                            } else {
                                self.repaint(hwnd);
                            }
                        } else if moving {
                            tips::reset();
                            SetCursor(LoadCursorW(null_mut(), IDC_SIZEALL));
                            let near = if y < p.rail_top() + 20 {
                                -48
                            } else if y > p.bottom - 28 {
                                48
                            } else {
                                0
                            };
                            if near != 0
                                && x < p.left
                                && (self.app.rail.target - self.app.rail.pos).abs() < 45
                            {
                                self.app.slide_rail(near);
                                self.animate(hwnd);
                            }
                            if self.hover != card {
                                self.hover = card;
                                self.repaint(hwnd);
                            }
                        }
                        return Some(0);
                    }
                }
                if msg == WM_LBUTTONDOWN && handle.is_none() && !self.app.profile_menu {
                    self.slider = self
                        .hits
                        .iter()
                        .rev()
                        .find(|hit| {
                            matches!(
                                hit.action,
                                Action::Seek | Action::Volume | Action::Opacity | Action::PastelHue
                            ) && hit.hit(px, py)
                        })
                        .copied();
                    if self.slider.is_some() {
                        SetCapture(hwnd);
                    }
                }
                if let Some(slider) = self.slider {
                    let pct = slider.pct(px);
                    if msg == WM_LBUTTONUP {
                        self.slider = None;
                        self.app.preview_slider = None;
                        ReleaseCapture();
                        self.action(hwnd, slider.action, pct);
                    } else {
                        self.hover = Some(slider.action);
                        self.app.preview_drag(slider.action, pct);
                        self.repaint(hwnd);
                    }
                    return Some(0);
                }
                if msg == WM_LBUTTONDOWN {
                    if let Some(kind) = handle {
                        self.begin_drag(kind, p, x, y);
                        SetCapture(hwnd);
                    }
                }
                if let Some(d) = self.app.drag {
                    if matches!(d.handle, Handle::Left | Handle::Right) {
                        SetCursor(LoadCursorW(null_mut(), IDC_SIZEWE));
                    }
                    self.drag_to(d, w, h, x, y, msg != WM_LBUTTONDOWN);
                    if msg == WM_LBUTTONUP {
                        if d.handle == Handle::Rail && self.app.rail.pos == self.app.rail.max {
                            self.app.slide_rail(1);
                        }
                        self.finish_drag();
                        ReleaseCapture();
                    }
                    if d.handle == Handle::Now && msg == WM_MOUSEMOVE {
                        self.request_region(hwnd, Redraw::Now);
                    } else if d.handle == Handle::Page && msg == WM_MOUSEMOVE {
                        self.scroll_frame(hwnd);
                    } else {
                        self.repaint(hwnd);
                    }
                    return Some(0);
                }
                let hit = self
                    .hits
                    .iter()
                    .rev()
                    .find(|h| h.hit(px, py))
                    .copied()
                    .filter(|_| handle.is_none());
                if msg == WM_MOUSEMOVE {
                    let action = hit.map(|hit| hit.action);
                    let cursor = match handle {
                        Some(Handle::Left | Handle::Right) => IDC_SIZEWE,
                        _ if action == Some(Action::Global) && y < TOP
                            || action == Some(Action::Search) && self.app.searching =>
                        {
                            IDC_IBEAM
                        }
                        _ if action == Some(Action::Memory) => IDC_ARROW,
                        _ if action.is_some() => IDC_HAND,
                        _ => IDC_ARROW,
                    };
                    SetCursor(LoadCursorW(null_mut(), cursor));
                    let region = if self.pip.active() || y < TOP || y >= p.bottom || x < p.left {
                        None
                    } else if x < p.end {
                        Some(Handle::Page)
                    } else {
                        Some(Handle::Now)
                    };
                    if ((region == Some(Handle::Page) && self.app.page.pos != self.app.page.target)
                        || ((region == Some(Handle::Now) || self.app.large_lyrics())
                            && self.app.now_scroll.pos != self.app.now_scroll.target))
                        && self.frame_signal().is_some()
                        && handle.is_none()
                    {
                        return Some(0);
                    }
                    if action != self.hover
                        || handle != self.app.hot_handle
                        || region != self.app.hot_scroll
                    {
                        self.app.hot_scroll = region;
                        if self.hover != action {
                            tips::tick(action);
                        }
                        self.hover = action;
                        self.app.hot_handle = handle;
                        self.repaint(hwnd);
                    }
                } else if msg == WM_LBUTTONUP {
                    if self.app.online.focus
                        && !self.app.online.text.trim().is_empty()
                        && !over_popup
                        && (TOP..p.bottom).contains(&y)
                    {
                        self.app.online.focus = false;
                        self.app.online.selected = None;
                        self.app.select_all = false;
                        self.repaint(hwnd);
                        return Some(0);
                    }
                    if let Some(hit) = hit {
                        if matches!(hit.action, Action::TrackDots(_)) {
                            self.open_track_menu(hwnd, hit.action, x, y);
                        } else if let Some(item) = self
                            .app
                            .liked_track(hit.action)
                            .filter(|_| !self.pip.active())
                        {
                            self.app.open_picker(item, x, y);
                            self.hover = None;
                            self.repaint(hwnd);
                        } else {
                            self.action(hwnd, hit.action, hit.pct(px));
                        }
                    } else if self.app.searching || self.app.online.focus {
                        self.app.online.focus = false;
                        self.app.searching = false;
                        self.app.select_all = false;
                        if self.app.advance_filter() {
                            self.animate(hwnd);
                        }
                        self.repaint(hwnd);
                    }
                }
            }
            WM_MOUSEWHEEL
                if self.pip.active()
                    && matches!(self.hover, Some(Action::Mute | Action::Volume)) =>
            {
                self.volume_wheel(hwnd, (wp >> 16) as i16 as i32);
                return Some(0);
            }
            WM_MOUSEWHEEL if self.pip.active() || self.app.track_menu.is_some() => return Some(0),
            WM_MOUSEWHEEL => {
                if self.app.profile_menu {
                    return Some(0);
                }
                if self.app.drag.is_some() || self.slider.is_some() {
                    return Some(0);
                }
                let mut pt = POINT {
                    x: lp as i16 as i32,
                    y: (lp >> 16) as i16 as i32,
                };
                ScreenToClient(hwnd, &mut pt);
                let (w, h, scale) = self.dimensions(hwnd);
                let x = (pt.x as f32 / scale) as i32;
                let y = (pt.y as f32 / scale) as i32;
                let p = Panes::at(&self.app, w, h);
                if !(TOP..p.bottom).contains(&y) {
                    return Some(0);
                }
                let dy = -((wp >> 16) as i16 as i32);
                if self.app.online.focus
                    && self
                        .hits
                        .iter()
                        .rev()
                        .find(|hit| hit.hit(pt.x, pt.y))
                        .is_some_and(|h| {
                            matches!(
                                h.action,
                                Action::Global
                                    | Action::TrackDots(track_menu::Source::Search(_))
                                    | Action::SuggestLike(_)
                                    | Action::SuggestAlbum(_)
                                    | Action::SuggestArtist(_)
                                    | Action::SuggestStep(_)
                                    | Action::SuggestPlay(_)
                                    | Action::ShowResults
                            )
                        })
                {
                    if !wheel_step(dy) {
                        return Some(0);
                    }
                    self.app.step_popup(h, dy > 0);
                    self.hover = None;
                    self.repaint(hwnd);
                    return Some(0);
                }
                let clean = self.hover.take().is_none();
                tips::reset();
                if self.app.large_lyrics() {
                    if self.app.lyrics.following() {
                        self.repaint(hwnd);
                    }
                    self.app.lyrics.manual();
                    if precise_wheel() {
                        self.app.now_scroll.glide(dy);
                        self.request_region(hwnd, Redraw::Now);
                    } else {
                        self.app.now_scroll.aim(dy);
                        self.animate(hwnd);
                    }
                } else if x < p.left {
                    if precise_wheel() {
                        self.app.glide_rail(dy);
                        self.repaint(hwnd);
                    } else {
                        self.app.slide_rail(dy);
                        self.animate(hwnd);
                    }
                } else if self.app.tracks_visible() {
                    let now = x >= p.end && p.right > 0;
                    let scroll = if now {
                        self.app.lyrics.manual();
                        &mut self.app.now_scroll
                    } else {
                        &mut self.app.page
                    };
                    if precise_wheel() {
                        scroll.glide(dy);
                        self.request_region(hwnd, if now { Redraw::Now } else { Redraw::Page });
                    } else {
                        scroll.aim(dy);
                        self.animate(hwnd);
                    }
                }
                if !clean {
                    self.repaint(hwnd);
                }
            }
            WM_KILLFOCUS => {
                if self.app.track_menu.is_some() {
                    self.menu_input(hwnd, Action::DismissTrackMenu);
                }
                tips::reset();
                editing::reset_input();
                return None;
            }
            WM_CHAR if self.app.import.is_some() => {
                if let Some(c) = editing::character(wp as u16) {
                    self.app.input_blend(c);
                    self.repaint(hwnd);
                }
                return Some(0);
            }
            WM_KEYDOWN if self.queue_drag.is_some() && wp as u16 == VK_ESCAPE => {
                self.queue_drag.as_mut().unwrap().cancelled = true;
                self.hover = None;
                self.repaint(hwnd);
                return Some(0);
            }
            WM_KEYDOWN if self.app.order.drag.is_some() && wp as u16 == VK_ESCAPE => {
                // Keep capture until button-up so a cancelled drag cannot trigger a track.
                self.app.order.cancel_card();
                self.repaint(hwnd);
                return Some(0);
            }
            WM_KEYDOWN if self.app.import.is_some() => {
                let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
                match wp as u16 {
                    VK_ESCAPE => self.action(hwnd, Action::CloseBlend, 0),
                    VK_RETURN => self.action(hwnd, Action::SaveBlend, 0),
                    VK_V if ctrl => self.action(hwnd, Action::PasteBlend, 0),
                    VK_A if ctrl => {
                        self.app.select_all = true;
                        self.repaint(hwnd);
                    }
                    VK_DELETE if self.app.select_all => {
                        self.app.input_blend(char::from(8));
                        self.repaint(hwnd);
                    }
                    _ => {}
                }
                return Some(0);
            }
            WM_CHAR if self.app.track_menu.is_some() => return Some(0),
            WM_KEYDOWN if self.app.track_menu.is_some() => {
                if wp as u16 == VK_ESCAPE {
                    self.menu_input(
                        hwnd,
                        if self
                            .app
                            .track_menu
                            .as_ref()
                            .is_some_and(|m| m.sub.is_some())
                        {
                            Action::TrackMenuBack
                        } else {
                            Action::DismissTrackMenu
                        },
                    );
                }
                return Some(0);
            }
            WM_CHAR if self.app.searching || self.app.online.focus => {
                if let Some(ch) = editing::character(wp as u16) {
                    self.editor_input(hwnd, ch.encode_utf8(&mut [0; 4]));
                }
            }
            WM_KEYDOWN => {
                use Action::*;
                let ctrl = GetKeyState(VK_CONTROL as i32) < 0 && GetKeyState(VK_MENU as i32) >= 0;
                let typing = self.app.online.focus || self.app.searching;
                let (action, pct) = match wp as u16 {
                    VK_M if ctrl && (self.pip.active() || self.app.ready()) => {
                        if lp & (1 << 30) != 0 {
                            return Some(0);
                        }
                        (Mini, 0)
                    }
                    VK_ESCAPE if self.pip.active() => (ExitMini, 0),
                    VK_SPACE if self.pip.active() => (Play, 0),
                    VK_LEFT if self.pip.active() => (Prev, 0),
                    VK_RIGHT if self.pip.active() => (Next, 0),
                    VK_UP if self.pip.active() => {
                        (Volume, (self.app.player.display_volume() + 5).min(100))
                    }
                    VK_DOWN if self.pip.active() => {
                        (Volume, self.app.player.display_volume().saturating_sub(5))
                    }
                    _ if self.pip.active() => return None,
                    VK_ESCAPE if self.app.large_lyrics() => (ExpandLyrics, 0),
                    VK_ESCAPE if self.app.profile_menu => (CloseMenu, 0),
                    VK_OEM_COMMA if ctrl && self.app.ready() => (Preferences, 0),
                    VK_OEM_PLUS | VK_ADD if ctrl => (Adjust(preferences::Setting::ZoomStep(10)), 0),
                    VK_OEM_MINUS | VK_SUBTRACT if ctrl => {
                        (Adjust(preferences::Setting::ZoomStep(-10)), 0)
                    }
                    VK_0 if ctrl => (Adjust(preferences::Setting::Zoom(100)), 0),
                    VK_A if typing && ctrl => {
                        self.app.select_editor(true);
                        self.repaint(hwnd);
                        return Some(0);
                    }
                    VK_DELETE if typing => {
                        if self.app.select_all {
                            self.editor_input(hwnd, "\u{8}");
                        }
                        return Some(0);
                    }
                    VK_LEFT | VK_RIGHT | VK_END if typing && self.app.select_all => {
                        self.app.select_editor(false);
                        self.repaint(hwnd);
                        return Some(0);
                    }
                    VK_ESCAPE if self.app.online.focus => {
                        self.app.online.focus = false;
                        self.app.online.selected = None;
                        self.app.select_all = false;
                        self.repaint(hwnd);
                        return Some(0);
                    }
                    VK_ESCAPE if self.app.searching => (Clear, 0),
                    VK_L if ctrl => (Global, 0),
                    VK_V if ctrl && typing => {
                        if let Some(text) =
                            clipboard(hwnd).filter(|s| s.chars().any(|c| !c.is_control()))
                        {
                            self.editor_input(hwnd, &text);
                        }
                        return Some(0);
                    }
                    VK_UP | VK_DOWN if self.app.online.focus => {
                        self.app
                            .step_popup(self.dimensions(hwnd).1, wp as u16 == VK_DOWN);
                        self.hover = None;
                        self.repaint(hwnd);
                        return Some(0);
                    }
                    VK_RETURN if self.app.online.focus => {
                        let count = self.app.popup_count(self.dimensions(hwnd).1);
                        (
                            self.app
                                .online
                                .selected
                                .filter(|i| *i < count)
                                .map(SuggestPlay)
                                .unwrap_or(ShowResults),
                            0,
                        )
                    }
                    _ if self.app.online.focus => return None,
                    VK_ESCAPE
                        if self.app.panel
                            && self.app.pane == panels::Pane::Now
                            && self.app.portrait =>
                    {
                        (Portrait, 0)
                    }
                    VK_ESCAPE if self.app.jam_open => (Back, 0),
                    VK_ESCAPE if self.app.view == catalog::View::Preferences => (Back, 0),
                    VK_J if ctrl && self.app.ready() => (Jam, 0),
                    VK_V if ctrl && self.app.jam_open => (Join, 0),

                    VK_V if ctrl && self.app.key_entry() => (PasteKey, 0),
                    VK_RETURN if self.app.key_entry() && self.app.guide.key.key.is_some() => {
                        (SaveKey, 0)
                    }
                    VK_ESCAPE if self.app.searching || !self.app.query.is_empty() => (Clear, 0),
                    VK_ESCAPE if self.app.prefs || self.app.demo => (Back, 0),
                    _ if !self.app.ready() || self.app.prefs => return None,
                    VK_F if ctrl && self.app.can_filter() => (Search, 0),
                    VK_ESCAPE
                        if self.app.view == catalog::View::Login && self.app.web.authorizing() =>
                    {
                        (CancelLogin, 0)
                    }
                    VK_V if ctrl && self.app.view == catalog::View::Login => (SignIn, 0),
                    VK_V if ctrl => (Paste, 0),
                    VK_RETURN if self.app.searching => {
                        if let Some(i) = self.app.filtered().first() {
                            (Launch(*i), 0)
                        } else {
                            return None;
                        }
                    }
                    _ if self.app.searching => return None,
                    VK_PRIOR | VK_NEXT | VK_HOME | VK_END if self.app.tracks_visible() => {
                        let (_, h, _) = self.dimensions(hwnd);
                        let m = &mut self.app.page;
                        let step = (h - TOP - FOOT - 96).max(56);
                        match wp as u16 {
                            VK_HOME => m.jump(0),
                            VK_END => m.jump(m.max),
                            VK_PRIOR => m.aim(-step),
                            _ => m.aim(step),
                        }
                        self.animate(hwnd);
                        self.repaint(hwnd);
                        return Some(0);
                    }
                    VK_SPACE => (Play, 0),
                    VK_LEFT => (Prev, 0),
                    VK_RIGHT => (Next, 0),
                    VK_UP => (Volume, (self.app.player.display_volume() + 5).min(100)),
                    VK_DOWN => (Volume, self.app.player.display_volume().saturating_sub(5)),
                    _ => return None,
                };
                self.action(hwnd, action, pct);
            }
            #[cfg(target_os = "macos")]
            WM_DPICHANGED => {
                self.scale = wp as f32 / 96.;
                self.repaint(hwnd);
            }
            #[cfg(windows)]
            WM_DPICHANGED => {
                platform::app::set_window_icons(hwnd, (wp & 0xffff) as u32);
                self.scale = (wp & 0xffff) as f32 / 96.;
                let r = &*(lp as *const RECT);
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                self.repaint(hwnd);
            }
            _ => return None,
        }
        Some(0)
    }
}
fn main() {
    platform::app::run();
    platform::update::finish();
}
