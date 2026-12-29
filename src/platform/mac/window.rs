//! Fenêtre AppKit. Les événements deviennent les messages attendus par `Window::handle`.
#![allow(non_snake_case, clippy::upper_case_acronyms)]
use super::{glass::Scene, sys::Foundation::*};
use crate::langue::{tr, trc};
use crate::{
    app::{Action, App},
    pip,
    ui::{H, W},
    Redraw, Window, WINDOW,
};
use input::*;
use messages::*;
use objc2::{
    define_class, msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject, ProtocolObject, Sel},
    sel, AnyThread, MainThreadMarker, MainThreadOnly,
};
use objc2_app_kit::*;
use objc2_foundation::*;
use objc2_quartz_core::{
    kCAGravityTopLeft, CADisplayLink, CAFrameRateRange, CALayer, CATransaction,
};
use std::{
    cell::{Cell, OnceCell, RefCell},
    ptr::null_mut,
    sync::atomic::{AtomicBool, Ordering},
};

#[allow(dead_code)]
pub mod messages {
    use super::*;
    pub const WM_SIZE: u32 = 0x0005;
    pub const WM_KILLFOCUS: u32 = 0x0008;
    pub const WM_PAINT: u32 = 0x000f;
    pub const WM_ERASEBKGND: u32 = 0x0014;
    pub const WM_CANCELMODE: u32 = 0x001f;
    pub const WM_SETCURSOR: u32 = 0x0020;
    pub const WM_GETMINMAXINFO: u32 = 0x0024;
    pub const WM_NCHITTEST: u32 = 0x0084;
    pub const WM_NCLBUTTONDBLCLK: u32 = 0x00a3;
    pub const WM_KEYDOWN: u32 = 0x0100;
    pub const WM_CHAR: u32 = 0x0102;
    pub const WM_SYSCOMMAND: u32 = 0x0112;
    pub const WM_TIMER: u32 = 0x0113;
    pub const WM_MOUSEMOVE: u32 = 0x0200;
    pub const WM_LBUTTONDOWN: u32 = 0x0201;
    pub const WM_LBUTTONUP: u32 = 0x0202;
    pub const WM_RBUTTONUP: u32 = 0x0205;
    pub const WM_MOUSEWHEEL: u32 = 0x020a;
    pub const WM_CAPTURECHANGED: u32 = 0x0215;
    pub const WM_MOUSELEAVE: u32 = 0x02a3;
    pub const WM_DPICHANGED: u32 = 0x02e0;
    pub const SIZE_MINIMIZED: u32 = 1;
    pub const HTCLIENT: u32 = 1;
    pub const HTCAPTION: u32 = 2;
    pub const HTLEFT: u32 = 10;
    pub const HTRIGHT: u32 = 11;
    pub const HTTOP: u32 = 12;
    pub const HTTOPLEFT: u32 = 13;
    pub const HTTOPRIGHT: u32 = 14;
    pub const HTBOTTOM: u32 = 15;
    pub const HTBOTTOMLEFT: u32 = 16;
    pub const HTBOTTOMRIGHT: u32 = 17;
    pub const SC_MINIMIZE: u32 = 0xf020;
    pub const SC_MAXIMIZE: u32 = 0xf030;
    pub const SC_CLOSE: u32 = 0xf060;
    pub const SC_RESTORE: u32 = 0xf120;

    #[derive(Clone, Copy, PartialEq, Eq)]
    pub enum Cursor {
        Arrow,
        Hand,
        Text,
        Sides,
        Move,
    }
    pub const IDC_ARROW: Cursor = Cursor::Arrow;
    pub const IDC_HAND: Cursor = Cursor::Hand;
    pub const IDC_IBEAM: Cursor = Cursor::Text;
    pub const IDC_SIZEWE: Cursor = Cursor::Sides;
    pub const IDC_SIZEALL: Cursor = Cursor::Move;
    pub unsafe fn LoadCursorW(_: HWND, c: Cursor) -> Cursor {
        c
    }
    pub unsafe fn SetCursor(c: Cursor) {
        #[allow(deprecated)]
        let cursor = match c {
            Cursor::Arrow => NSCursor::arrowCursor(),
            Cursor::Hand => NSCursor::pointingHandCursor(),
            Cursor::Text => NSCursor::IBeamCursor(),
            Cursor::Sides => NSCursor::resizeLeftRightCursor(),
            Cursor::Move => NSCursor::closedHandCursor(),
        };
        cursor.set();
    }

    #[repr(C)]
    #[derive(Default)]
    pub struct MINMAXINFO {
        pub ptMinTrackSize: POINT,
    }
    type TimerProc = unsafe extern "C" fn();
    /// Minuteur 1 : 25 fois par seconde. Minuteurs 2 et 3 : à chaque image de l'écran.
    pub unsafe fn SetTimer(_: HWND, id: usize, _: u32, _: Option<TimerProc>) -> usize {
        HOST.with(|h| h.timer(id, true));
        id
    }
    pub unsafe fn KillTimer(_: HWND, id: usize) -> i32 {
        HOST.with(|h| h.timer(id, false));
        1
    }
    pub unsafe fn GetClientRect(_: HWND, r: *mut RECT) -> i32 {
        let (w, h) = HOST.with(Host::pixels);
        *r = RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        };
        1
    }
    pub unsafe fn IsZoomed(_: HWND) -> i32 {
        HOST.with(|h| {
            i32::from(
                h.window
                    .get()
                    .is_some_and(|w| h.full.get() || (!h.mini.get() && w.isZoomed())),
            )
        })
    }
    /// Fenêtre réduite, fermée ou entièrement cachée : rien à dessiner.
    pub unsafe fn IsIconic(_: HWND) -> i32 {
        HOST.with(|h| {
            i32::from(!h.window.get().is_some_and(|w| {
                w.isVisible()
                    && !w.isMiniaturized()
                    && w.occlusionState().contains(NSWindowOcclusionState::Visible)
            }))
        })
    }
    /// Remis à plus tard : `Window` est emprunté pendant l'appel.
    pub unsafe fn PostMessageW(_: HWND, msg: u32, wp: WPARAM, _: LPARAM) -> i32 {
        debug_assert_eq!(msg, WM_SYSCOMMAND);
        HOST.with(|h| {
            if let Some(view) = h.view.get() {
                let command = NSNumber::new_usize(wp);
                let _: () = msg_send![view, performSelector: sel!(sillageCommand:), withObject: &*command, afterDelay: 0f64];
            }
        });
        1
    }
}
#[allow(dead_code)]
pub mod gdi {
    use super::*;
    use crate::platform::mac::gdi::HDC;
    #[derive(Default)]
    pub struct PAINTSTRUCT {
        pub rcPaint: RECT,
    }
    pub unsafe fn InvalidateRect(_: HWND, _: *const RECT, _: i32) -> i32 {
        HOST.with(|h| {
            h.dirty.set(true);
            h.wake();
        });
        1
    }
    pub unsafe fn BeginPaint(hwnd: HWND, ps: *mut PAINTSTRUCT) -> HDC {
        HOST.with(|h| h.dirty.set(false));
        GetClientRect(hwnd, &mut (*ps).rcPaint);
        null_mut()
    }
    pub unsafe fn EndPaint(_: HWND, _: *const PAINTSTRUCT) -> i32 {
        1
    }
    /// Les messages portent déjà des coordonnées de la fenêtre.
    pub unsafe fn ScreenToClient(_: HWND, _: *mut POINT) -> i32 {
        1
    }
}
#[allow(dead_code)]
pub mod input {
    use super::*;
    pub const VK_RETURN: u16 = 0x0d;
    pub const VK_MENU: u16 = 0x12;
    pub const VK_CONTROL: u16 = 0x11;
    pub const VK_ESCAPE: u16 = 0x1b;
    pub const VK_SPACE: u16 = 0x20;
    pub const VK_PRIOR: u16 = 0x21;
    pub const VK_NEXT: u16 = 0x22;
    pub const VK_END: u16 = 0x23;
    pub const VK_HOME: u16 = 0x24;
    pub const VK_LEFT: u16 = 0x25;
    pub const VK_UP: u16 = 0x26;
    pub const VK_RIGHT: u16 = 0x27;
    pub const VK_DOWN: u16 = 0x28;
    pub const VK_DELETE: u16 = 0x2e;
    pub const VK_0: u16 = b'0' as u16;
    pub const VK_A: u16 = b'A' as u16;
    pub const VK_F: u16 = b'F' as u16;
    pub const VK_J: u16 = b'J' as u16;
    pub const VK_L: u16 = b'L' as u16;
    pub const VK_M: u16 = b'M' as u16;
    pub const VK_V: u16 = b'V' as u16;
    pub const VK_ADD: u16 = 0x6b;
    pub const VK_SUBTRACT: u16 = 0x6d;
    pub const VK_OEM_PLUS: u16 = 0xbb;
    pub const VK_OEM_COMMA: u16 = 0xbc;
    pub const VK_OEM_MINUS: u16 = 0xbd;
    pub const TME_LEAVE: u32 = 2;
    #[repr(C)]
    pub struct TRACKMOUSEEVENT {
        pub cbSize: u32,
        pub dwFlags: u32,
        pub hwndTrack: HWND,
        pub dwHoverTime: u32,
    }
    /// Commande joue le rôle de Ctrl. Option sert à composer des caractères.
    pub unsafe fn GetKeyState(key: i32) -> i16 {
        if key == VK_CONTROL as i32 && HOST.with(|h| h.command.get()) {
            i16::MIN
        } else {
            0
        }
    }
    // AppKit suit déjà la souris hors de la fenêtre pendant un glisser.
    pub unsafe fn SetCapture(_: HWND) -> HWND {
        null_mut()
    }
    pub unsafe fn GetCapture() -> HWND {
        null_mut()
    }
    pub unsafe fn ReleaseCapture() -> i32 {
        1
    }
    pub unsafe fn TrackMouseEvent(_: *mut TRACKMOUSEEVENT) -> i32 {
        1
    }
}
#[allow(non_snake_case)]
pub unsafe fn GetDpiForWindow(_: HWND) -> u32 {
    (HOST.with(Host::backing) * 96.).round() as u32
}

/// État de la fenêtre côté AppKit, hors de `Window` pour rester accessible pendant un message.
#[derive(Default)]
struct Host {
    window: OnceCell<Retained<NSWindow>>,
    view: OnceCell<Retained<View>>,
    link: OnceCell<Retained<CADisplayLink>>,
    delegate: OnceCell<Retained<Delegate>>,
    activity: OnceCell<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
    timers: Cell<[bool; 4]>,
    dirty: Cell<bool>,
    command: Cell<bool>,
    pressed: Cell<bool>,
    context: Cell<bool>,
    mini: Cell<bool>,
    full: Cell<bool>,
    mini_later: Cell<bool>,
    translucent: Cell<bool>,
    // Défilement en cours : précision du trackpad et reste en pixels.
    precise: Cell<bool>,
    rest: Cell<f64>,
    notch: Cell<i32>,
    header: Cell<f64>,
    marked: RefCell<String>,
    /// Verrou d'instance, gardé jusqu'à la fermeture.
    lock: Cell<Option<std::fs::File>>,
}
thread_local! { static HOST: Host = Host::default(); }
static QUIT: AtomicBool = AtomicBool::new(false);

impl Host {
    fn hwnd(&self) -> HWND {
        self.view
            .get()
            .map_or(null_mut(), |v| Retained::as_ptr(v).cast_mut().cast())
    }
    fn backing(&self) -> f64 {
        self.window.get().map_or(2., |w| w.backingScaleFactor())
    }
    fn pixels(&self) -> (i32, i32) {
        self.view.get().map_or((0, 0), |v| {
            let (s, k) = (v.bounds().size, self.backing());
            ((s.width * k).round() as i32, (s.height * k).round() as i32)
        })
    }
    fn timer(&self, id: usize, on: bool) {
        let mut timers = self.timers.get();
        timers[id & 3] = on;
        self.timers.set(timers);
        if on {
            self.wake();
        }
    }
    fn wake(&self) {
        if let Some(link) = self.link.get() {
            link.setPaused(false);
        }
    }
}

pub unsafe fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let result = WINDOW.with(|w| w.try_borrow_mut().ok()?.as_mut()?.handle(hwnd, msg, wp, lp));
    result.unwrap_or_else(|| {
        if msg == WM_SYSCOMMAND {
            command(wp as u32);
        }
        0
    })
}
fn send(msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { proc(HOST.with(Host::hwnd), msg, wp, lp) }
}
fn command(which: u32) {
    let Some(window) = HOST.with(|h| h.window.get().cloned()) else {
        return;
    };
    match which & 0xfff0 {
        SC_MINIMIZE => window.miniaturize(None),
        SC_MAXIMIZE | SC_RESTORE => window.zoom(None),
        // Mise à jour prête : quitter vraiment, au lieu de masquer la fenêtre.
        SC_CLOSE if super::update::ready() => {
            NSApplication::sharedApplication(window.mtm()).terminate(None)
        }
        SC_CLOSE => window.performClose(None),
        _ => {}
    }
}

// Services utilisés par le code partagé.
pub unsafe fn copy_text(_: HWND, value: &str) -> bool {
    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    board.setString_forType(&NSString::from_str(value), NSPasteboardTypeString)
}
pub unsafe fn clipboard(_: HWND) -> Option<String> {
    let text = NSPasteboard::generalPasteboard()
        .stringForType(NSPasteboardTypeString)?
        .to_string();
    // Même limite que sous Windows, sans couper un caractère.
    let mut units = 0;
    let end = text
        .char_indices()
        .find(|(_, c)| {
            units += c.len_utf16();
            units > 4095
        })
        .map_or(text.len(), |(i, _)| i);
    Some(text[..end].to_owned())
}
pub unsafe fn open_url(_: HWND, url: &str) -> bool {
    super::jam::open(url)
}
/// L'image passe toujours par CoreAnimation : rien à remplacer.
pub unsafe fn fallback(_: HWND) {}
/// Le geste vient d'un trackpad, qui a déjà sa propre inertie.
pub fn precise_wheel() -> bool {
    HOST.with(|h| h.precise.get())
}
pub(super) fn wheel_delta(e: &NSEvent) -> i16 {
    let precise = e.hasPreciseScrollingDeltas();
    // 100 % correspond à un point par pixel logique.
    let unit = if precise {
        HOST.with(Host::backing) / scale().unwrap_or(2.) as f64
    } else {
        48.
    };
    HOST.with(|h| {
        h.precise.set(precise);
        if e.phase() == NSEventPhase::Began {
            h.rest.set(0.);
            h.notch.set(0);
        }
        let sum = h.rest.get() + e.scrollingDeltaY() * unit;
        h.rest.set(sum.fract());
        sum.trunc().clamp(-16000., 16000.) as i16
    })
}
/// Un geste dans le panneau du volume.
pub(super) fn popup_event(event: super::popup::Event, y: i32) {
    let hwnd = HOST.with(Host::hwnd);
    WINDOW.with(|w| {
        if let Ok(mut w) = w.try_borrow_mut() {
            if let Some(w) = w.as_mut() {
                unsafe { w.volume_event(hwnd, event, y) };
            }
        }
    });
}
/// Un cadre en pixels d'écran, en points, avec l'échelle.
pub(super) fn screen_rect(r: RECT) -> (NSRect, f64) {
    let k = HOST.with(Host::backing);
    (to_points(r, k), k)
}
/// Regroupe les petits mouvements du trackpad pour avancer d'une ligne à la fois.
pub fn wheel_step(dy: i32) -> bool {
    HOST.with(|h| {
        if !h.precise.get() {
            return true;
        }
        let sum = if h.notch.get().signum() == -dy.signum() {
            dy
        } else {
            h.notch.get() + dy
        };
        let step = sum.abs() >= 36;
        h.notch.set(if step { 0 } else { sum });
        step
    })
}
pub(super) fn set_translucent(on: bool) {
    HOST.with(|h| {
        if let Some(w) = h.window.get() {
            if h.translucent.replace(on) != on {
                w.setOpaque(!on);
                let back = if on {
                    NSColor::clearColor()
                } else {
                    NSColor::blackColor()
                };
                w.setBackgroundColor(Some(&back));
                w.invalidateShadow();
            }
        }
    });
}

/// Cadre enregistré avant le mini-lecteur.
#[derive(Clone, Copy)]
pub struct Placement(NSRect);
fn primary_height() -> f64 {
    MainThreadMarker::new()
        .and_then(|m| NSScreen::screens(m).firstObject())
        .map_or(0., |s| s.frame().size.height)
}
// Repère de Windows : origine en haut à gauche de l'écran principal, pixels physiques.
fn to_pixels(r: NSRect, k: f64) -> RECT {
    let top = primary_height() - r.origin.y - r.size.height;
    RECT {
        left: (r.origin.x * k).round() as i32,
        top: (top * k).round() as i32,
        right: ((r.origin.x + r.size.width) * k).round() as i32,
        bottom: ((top + r.size.height) * k).round() as i32,
    }
}
fn to_points(r: RECT, k: f64) -> NSRect {
    let (w, h) = ((r.right - r.left) as f64 / k, (r.bottom - r.top) as f64 / k);
    NSRect::new(
        NSPoint::new(r.left as f64 / k, primary_height() - r.top as f64 / k - h),
        NSSize::new(w, h),
    )
}
pub unsafe fn frame(_: HWND) -> RECT {
    HOST.with(|h| {
        h.window
            .get()
            .map_or_else(RECT::default, |w| to_pixels(w.frame(), h.backing()))
    })
}
pub unsafe fn placement(_: HWND) -> Placement {
    HOST.with(|h| Placement(h.window.get().map_or(NSRect::ZERO, |w| w.frame())))
}
/// Zone libre de l'écran. En plein écran, la fenêtre en sort d'abord.
pub unsafe fn work_area(_: HWND) -> Option<RECT> {
    HOST.with(|h| {
        let w = h.window.get()?;
        if h.full.get() {
            h.mini_later.set(true);
            w.toggleFullScreen(None);
            return None;
        }
        Some(to_pixels(w.screen()?.visibleFrame(), h.backing()))
    })
}
pub fn leaving_full_screen() -> bool {
    HOST.with(|h| h.mini_later.get())
}
fn normal_minimum() -> NSSize {
    NSSize::new(790., 555.)
}
pub unsafe fn float(_: HWND, r: RECT, min: POINT) {
    HOST.with(|h| {
        let Some(w) = h.window.get() else { return };
        h.mini.set(true);
        let k = h.backing();
        w.setContentMinSize(NSSize::new(min.x as f64 / k, min.y as f64 / k));
        w.setLevel(NSFloatingWindowLevel);
        w.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        show_lights(w, false);
        w.setFrame_display(to_points(r, k), true);
    });
}
pub unsafe fn restore(_: HWND, saved: &Placement) {
    HOST.with(|h| {
        let Some(w) = h.window.get() else { return };
        h.mini.set(false);
        w.setLevel(NSNormalWindowLevel);
        w.setCollectionBehavior(NSWindowCollectionBehavior::FullScreenPrimary);
        w.setFrame_display(saved.0, true);
        w.setContentMinSize(normal_minimum());
        show_lights(w, true);
        h.header.set(0.);
    });
}
const LIGHTS: [NSWindowButton; 3] = [
    NSWindowButton::CloseButton,
    NSWindowButton::MiniaturizeButton,
    NSWindowButton::ZoomButton,
];
fn show_lights(w: &NSWindow, on: bool) {
    for kind in LIGHTS {
        if let Some(b) = w.standardWindowButton(kind) {
            b.setHidden(!on);
        }
    }
}
/// Centre les boutons du système dans l'en-tête de Sillage, qui suit le zoom.
fn place_lights() {
    HOST.with(|h| {
        let (Some(w), Some(scale)) = (h.window.get(), scale()) else {
            return;
        };
        let k = scale as f64 / h.backing();
        let height = 62. * k;
        if h.full.get() || h.mini.get() {
            return;
        }
        let Some(first) = w.standardWindowButton(LIGHTS[0]) else {
            return;
        };
        let Some(area) = (unsafe { first.superview().and_then(|v| v.superview()) }) else {
            return;
        };
        let wanted = NSRect::new(
            NSPoint::new(0., w.frame().size.height - height),
            NSSize::new(w.frame().size.width, height),
        );
        if area.frame() != wanted {
            area.setFrame(wanted);
        }
        for (i, kind) in LIGHTS.into_iter().enumerate() {
            if let Some(b) = w.standardWindowButton(kind) {
                let size = b.frame().size;
                let at = NSPoint::new(
                    (17. * k).max(12.) + i as f64 * 22.,
                    ((height - size.height) / 2.).round(),
                );
                if b.frame().origin != at {
                    b.setFrameOrigin(at);
                }
            }
        }
    });
}
fn scale() -> Option<f32> {
    WINDOW.with(|w| {
        let w = w.try_borrow().ok()?;
        Some(unsafe { w.as_ref()?.dimensions(null_mut()) }.2)
    })
}

/// Une image de l'écran. Même enchaînement que la boucle Windows cadencée par DXGI.
fn tick() {
    let hwnd = HOST.with(Host::hwnd);
    unsafe {
        let paced = WINDOW.with(|w| {
            let mut w = w.try_borrow_mut().ok()?;
            let w = w.as_mut()?;
            let live = w.live_glass() && IsIconic(hwnd) == 0;
            if !live && (w.animation.is_none() || w.frame_signal().is_none()) {
                return Some(false);
            }
            if w.animation.is_some() {
                w.animation_frame(hwnd);
            }
            if live && w.pending.is_none() {
                w.request_region(hwnd, Redraw::Wave);
            }
            Some(true)
        });
        if paced == Some(false) {
            for id in [2, 3] {
                if HOST.with(|h| h.timers.get()[id]) {
                    send(WM_TIMER, id, 0);
                }
            }
        }
        paint();
    }
    HOST.with(|h| {
        let timers = h.timers.get();
        if !(h.dirty.get() || timers[2] || timers[3]) {
            if let Some(link) = h.link.get() {
                link.setPaused(true);
            }
        }
    });
}
fn paint() {
    if !HOST.with(|h| h.dirty.get()) || unsafe { IsIconic(null_mut()) } != 0 {
        return;
    }
    #[cfg(feature = "mesures")]
    let start = std::time::Instant::now();
    send(WM_PAINT, 0, 0);
    #[cfg(feature = "mesures")]
    measure(start.elapsed());
    // Le zoom change la hauteur de l'en-tête.
    if let Some(s) = scale() {
        if HOST.with(|h| h.header.replace(s as f64)) != s as f64 {
            place_lights();
        }
    }
}
#[cfg(feature = "mesures")]
fn measure(d: std::time::Duration) {
    thread_local! { static TIMES: RefCell<Vec<u128>> = const { RefCell::new(Vec::new()) }; }
    TIMES.with_borrow_mut(|t| {
        t.push(d.as_micros());
        if t.len() == 120 {
            t.sort_unstable();
            eprintln!(
                "dessin µs : médiane {} p95 {} max {}",
                t[60], t[114], t[119]
            );
            t.clear();
        }
    });
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "SillageView"]
    struct View;

    unsafe impl NSObjectProtocol for View {}
    impl View {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool {
            true
        }
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts(&self) -> bool {
            true
        }
        #[unsafe(method(acceptsFirstMouse:))]
        fn first_mouse(&self, _: Option<&NSEvent>) -> bool {
            true
        }
        #[unsafe(method(mouseDownCanMoveWindow))]
        fn can_move(&self) -> bool {
            false
        }
        #[unsafe(method(sillageCommand:))]
        fn posted(&self, which: &NSNumber) {
            send(WM_SYSCOMMAND, which.as_usize(), 0);
        }
        #[unsafe(method(sillageFrame:))]
        fn frame_due(&self, _: &CADisplayLink) {
            tick();
        }
        #[unsafe(method(sillageTimer:))]
        fn timer(&self, _: &NSTimer) {
            if QUIT.load(Ordering::Relaxed) {
                NSApplication::sharedApplication(self.mtm()).terminate(None);
                return;
            }
            #[cfg(feature = "mesures")]
            wander();
            send(WM_TIMER, 1, 0);
        }
        #[unsafe(method(setFrameSize:))]
        fn resized(&self, size: NSSize) {
            let _: () = unsafe { msg_send![super(self), setFrameSize: size] };
            send(WM_SIZE, 0, 0);
            // Dans la même transaction que le cadre : pas d'image étirée.
            paint();
        }
        #[unsafe(method(viewDidChangeBackingProperties))]
        fn backing(&self) {
            let k = HOST.with(Host::backing);
            if let Some(layer) = self.layer() {
                layer.setContentsScale(k);
            }
            send(WM_DPICHANGED, (k * 96.).round() as usize, 0);
        }
        #[unsafe(method(updateTrackingAreas))]
        fn track(&self) {
            let _: () = unsafe { msg_send![super(self), updateTrackingAreas] };
            for old in self.trackingAreas() {
                self.removeTrackingArea(&old);
            }
            let area = unsafe {
                NSTrackingArea::initWithRect_options_owner_userInfo(
                    NSTrackingArea::alloc(),
                    self.bounds(),
                    NSTrackingAreaOptions::MouseMoved
                        | NSTrackingAreaOptions::MouseEnteredAndExited
                        | NSTrackingAreaOptions::ActiveAlways
                        | NSTrackingAreaOptions::InVisibleRect,
                    Some(self),
                    None,
                )
            };
            self.addTrackingArea(&area);
        }
        #[unsafe(method(mouseMoved:))]
        fn moved(&self, e: &NSEvent) {
            self.mouse(WM_MOUSEMOVE, e);
        }
        #[unsafe(method(mouseExited:))]
        fn exited(&self, _: &NSEvent) {
            if !HOST.with(|h| h.pressed.get()) {
                send(WM_MOUSELEAVE, 0, 0);
            }
        }
        #[unsafe(method(mouseDown:))]
        fn down(&self, e: &NSEvent) {
            if e.modifierFlags().contains(NSEventModifierFlags::Control) {
                HOST.with(|h| h.context.set(true));
                return;
            }
            let at = self.point(e);
            if send(WM_NCHITTEST, 0, at) == HTCAPTION as isize {
                self.title_bar(e);
                return;
            }
            HOST.with(|h| h.pressed.set(true));
            send(WM_LBUTTONDOWN, 1, at);
        }
        #[unsafe(method(mouseDragged:))]
        fn dragged(&self, e: &NSEvent) {
            if HOST.with(|h| h.pressed.get()) {
                self.mouse(WM_MOUSEMOVE, e);
            }
        }
        #[unsafe(method(mouseUp:))]
        fn up(&self, e: &NSEvent) {
            if HOST.with(|h| h.context.replace(false)) {
                self.mouse(WM_RBUTTONUP, e);
            } else if HOST.with(|h| h.pressed.replace(false)) {
                self.mouse(WM_LBUTTONUP, e);
            }
        }
        #[unsafe(method(rightMouseDown:))]
        fn right_down(&self, _: &NSEvent) {}
        #[unsafe(method(rightMouseUp:))]
        fn right_up(&self, e: &NSEvent) {
            self.mouse(WM_RBUTTONUP, e);
        }
        #[unsafe(method(scrollWheel:))]
        fn wheel(&self, e: &NSEvent) {
            let dy = wheel_delta(e);
            if dy != 0 {
                send(WM_MOUSEWHEEL, (dy as u16 as usize) << 16, self.point(e));
            }
        }
        #[unsafe(method(keyDown:))]
        fn key(&self, e: &NSEvent) {
            let composing = !HOST.with(|h| h.marked.borrow().is_empty());
            let flags = e.modifierFlags();
            let command = flags.contains(NSEventModifierFlags::Command);
            HOST.with(|h| h.command.set(command));
            let key = if composing { None } else { virtual_key(e) };
            if let Some(key) = key {
                send(WM_KEYDOWN, key as usize, isize::from(e.isARepeat()) << 30);
            }
            HOST.with(|h| h.command.set(false));
            if !command {
                self.interpretKeyEvents(&NSArray::from_slice(&[e]));
            }
        }
        /// Variantes de clavier que les raccourcis du menu ne reconnaissent pas.
        #[unsafe(method(performKeyEquivalent:))]
        fn equivalent(&self, e: &NSEvent) -> bool {
            let command = e.modifierFlags().contains(NSEventModifierFlags::Command);
            let key = match (command, e.keyCode()) {
                (true, 29 | 82) => VK_0,
                (true, 69) => VK_OEM_PLUS,
                (true, 78) => VK_OEM_MINUS,
                (true, _) if typed(e) == "=" => VK_OEM_PLUS,
                _ => return unsafe { msg_send![super(self), performKeyEquivalent: e] },
            };
            shortcut(key);
            true
        }
    }
    unsafe impl NSTextInputClient for View {
        #[unsafe(method(insertText:replacementRange:))]
        fn insert(&self, text: &AnyObject, _: NSRange) {
            HOST.with(|h| h.marked.borrow_mut().clear());
            for unit in plain(text).encode_utf16() {
                send(WM_CHAR, unit as usize, 0);
            }
        }
        #[unsafe(method(doCommandBySelector:))]
        fn perform(&self, which: Sel) {
            if which == sel!(deleteBackward:) {
                send(WM_CHAR, 8, 0);
            }
        }
        #[unsafe(method(setMarkedText:selectedRange:replacementRange:))]
        fn mark(&self, text: &AnyObject, _: NSRange, _: NSRange) {
            HOST.with(|h| *h.marked.borrow_mut() = plain(text));
        }
        #[unsafe(method(unmarkText))]
        fn unmark(&self) {
            HOST.with(|h| h.marked.borrow_mut().clear());
        }
        #[unsafe(method(selectedRange))]
        fn selected(&self) -> NSRange {
            NSRange::new(0, 0)
        }
        #[unsafe(method(markedRange))]
        fn marked(&self) -> NSRange {
            match HOST.with(|h| h.marked.borrow().encode_utf16().count()) {
                0 => NSRange::new(NSNotFound as usize, 0),
                n => NSRange::new(0, n),
            }
        }
        #[unsafe(method(hasMarkedText))]
        fn has_marked(&self) -> bool {
            HOST.with(|h| !h.marked.borrow().is_empty())
        }
        #[unsafe(method_id(attributedSubstringForProposedRange:actualRange:))]
        fn substring(&self, _: NSRange, _: *mut NSRange) -> Option<Retained<NSAttributedString>> {
            None
        }
        #[unsafe(method_id(validAttributesForMarkedText))]
        fn attributes(&self) -> Retained<NSArray<NSString>> {
            NSArray::new()
        }
        #[unsafe(method(firstRectForCharacterRange:actualRange:))]
        fn first_rect(&self, _: NSRange, _: *mut NSRange) -> NSRect {
            // Fenêtre de composition sous le champ de recherche.
            let b = self.bounds();
            let r = NSRect::new(NSPoint::new(b.size.width / 2., 62.), NSSize::new(1., 1.));
            let r = self.convertRect_toView(r, None);
            self.window().map_or(r, |w| w.convertRectToScreen(r))
        }
        #[unsafe(method(characterIndexForPoint:))]
        fn index(&self, _: NSPoint) -> usize {
            0
        }
    }
);
impl View {
    fn new(m: MainThreadMarker) -> Retained<Self> {
        unsafe { msg_send![super(Self::alloc(m).set_ivars(())), init] }
    }
    fn point(&self, e: &NSEvent) -> LPARAM {
        let p = self.convertPoint_fromView(e.locationInWindow(), None);
        let k = HOST.with(Host::backing);
        let c = |v: f64| (v * k).floor().clamp(-32000., 32000.) as i16 as u16 as isize;
        c(p.y) << 16 | c(p.x)
    }
    fn mouse(&self, msg: u32, e: &NSEvent) {
        send(msg, 0, self.point(e));
    }
    fn title_bar(&self, e: &NSEvent) {
        let Some(window) = self.window() else { return };
        if e.clickCount() != 2 {
            window.performWindowDragWithEvent(e);
        } else if HOST.with(|h| h.mini.get()) {
            send(WM_NCLBUTTONDBLCLK, HTCAPTION as usize, 0);
        } else {
            // Réglage « Double-clic sur la barre de titre » du système.
            let choice = NSUserDefaults::standardUserDefaults()
                .stringForKey(ns_string!("AppleActionOnDoubleClick"));
            match choice.map(|s| s.to_string()).as_deref() {
                Some("Minimize") => window.miniaturize(None),
                Some("None") => {}
                _ => window.zoom(None),
            }
        }
    }
}
fn plain(text: &AnyObject) -> String {
    if let Some(s) = text.downcast_ref::<NSAttributedString>() {
        s.string().to_string()
    } else {
        text.downcast_ref::<NSString>()
            .map_or_else(String::new, |s| s.to_string())
    }
}
fn typed(e: &NSEvent) -> String {
    e.charactersIgnoringModifiers()
        .map_or_else(String::new, |s| s.to_string())
}
fn virtual_key(e: &NSEvent) -> Option<u16> {
    Some(match e.keyCode() {
        36 | 76 => VK_RETURN,
        53 => VK_ESCAPE,
        49 => VK_SPACE,
        117 => VK_DELETE,
        123 => VK_LEFT,
        124 => VK_RIGHT,
        125 => VK_DOWN,
        126 => VK_UP,
        115 => VK_HOME,
        119 => VK_END,
        116 => VK_PRIOR,
        121 => VK_NEXT,
        _ => return None,
    })
}
/// Raccourci avec Commande, depuis le menu ou le clavier.
fn shortcut(key: u16) {
    HOST.with(|h| h.command.set(true));
    send(WM_KEYDOWN, key as usize, 0);
    HOST.with(|h| h.command.set(false));
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SillageDelegate"]
    #[ivars = bool]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}
    impl Delegate {
        #[unsafe(method(sillageShortcut:))]
        fn menu(&self, item: &NSMenuItem) {
            shortcut(item.tag() as u16);
        }
        #[unsafe(method(sillagePlain:))]
        fn plain_key(&self, item: &NSMenuItem) {
            send(WM_KEYDOWN, item.tag() as usize, 0);
        }
    }
    unsafe impl NSApplicationDelegate for Delegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn launched(&self, _: &NSNotification) {
            unsafe { open_window(self.mtm(), *objc2::DefinedClass::ivars(self)) };
        }
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn reopen(&self, _: &NSApplication, visible: bool) -> bool {
            if !visible {
                HOST.with(|h| {
                    if let Some(w) = h.window.get() {
                        w.deminiaturize(None);
                        w.makeKeyAndOrderFront(None);
                    }
                });
            }
            true
        }
        #[unsafe(method(applicationWillTerminate:))]
        fn terminating(&self, _: &NSNotification) {
            let update = super::update::ready();
            if update {
                // Le remplacement dure quelques secondes : ne rien laisser à l'écran.
                let app = NSApplication::sharedApplication(self.mtm());
                for w in app.windows() {
                    w.orderOut(None);
                }
                app.setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
                CATransaction::flush();
            }
            // Libère le moteur : Soloist s'arrête avec Sillage.
            let stopped = WINDOW.with(|w| w.try_borrow_mut().map(|mut w| *w = None).is_ok());
            if !stopped {
                // Fenêtre occupée : Soloist resterait ouvert et bloquerait le lancement suivant.
                crate::engine::clear_leftover();
            }
            // `terminate:` finit par `exit` : `run()` ne revient pas jusqu'à `main`.
            if update && stopped {
                HOST.with(|h| h.lock.take());
                super::update::finish();
            }
        }
        #[unsafe(method(applicationSupportsSecureRestorableState:))]
        fn secure(&self, _: &NSApplication) -> bool {
            true
        }
    }
    unsafe impl NSWindowDelegate for Delegate {
        /// La musique continue fenêtre fermée. Le Dock la rouvre, Cmd+Q quitte.
        #[unsafe(method(windowShouldClose:))]
        fn close(&self, w: &NSWindow) -> bool {
            w.orderOut(None);
            false
        }
        #[unsafe(method(windowDidResignKey:))]
        fn blurred(&self, _: &NSNotification) {
            send(WM_KILLFOCUS, 0, 0);
        }
        #[unsafe(method(windowDidMiniaturize:))]
        fn reduced(&self, _: &NSNotification) {
            send(WM_SIZE, SIZE_MINIMIZED as usize, 0);
        }
        #[unsafe(method(windowDidChangeOcclusionState:))]
        fn shown(&self, _: &NSNotification) {
            send(WM_SIZE, 0, 0);
        }
        #[unsafe(method(windowDidResize:))]
        fn resized(&self, _: &NSNotification) {
            place_lights();
        }
        #[unsafe(method(windowWillEnterFullScreen:))]
        fn entering(&self, _: &NSNotification) {
            HOST.with(|h| h.full.set(true));
        }
        #[unsafe(method(windowDidExitFullScreen:))]
        fn exited(&self, _: &NSNotification) {
            HOST.with(|h| h.full.set(false));
            place_lights();
            if HOST.with(|h| h.mini_later.replace(false)) {
                shortcut(VK_M);
            }
        }
    }
);

/// Valeur `--nom=` donnée au lancement, pour les essais de rendu.
#[cfg(feature = "mesures")]
pub(crate) fn trial(name: &str) -> Option<String> {
    std::env::args().find_map(|a| Some(a.strip_prefix(name)?.strip_prefix('=')?.to_owned()))
}
/// Survole tour à tour les points `--survol=x:y,x:y`, une seconde chacun.
#[cfg(feature = "mesures")]
fn wander() {
    thread_local! { static STEP: Cell<usize> = const { Cell::new(0) }; }
    let step = STEP.replace(STEP.get() + 1);
    let Some(list) = trial("--survol") else {
        return;
    };
    let point = list.split(',').nth(step / 25).and_then(|p| {
        let (x, y) = p.split_once(':')?;
        Some((x.parse::<isize>().ok()?, y.parse::<isize>().ok()?))
    });
    if let Some((x, y)) = point.filter(|_| step.is_multiple_of(25)) {
        send(WM_MOUSEMOVE, 0, y << 16 | x);
    }
}
/// Le système sait dessiner Liquid Glass.
pub(crate) fn liquid() -> bool {
    AnyClass::get(c"NSGlassEffectView").is_some()
}
/// Fond de la fenêtre : 0 diffus, 1 Liquid Glass, 2 Liquid Glass transparent.
/// Par défaut, le flou natif des panneaux flottants. Son rayon large efface les formes derrière
/// la fenêtre, là où Liquid Glass laisse deviner icônes et textes.
pub(super) fn backdrop(m: MainThreadMarker, bounds: NSRect, blur: u8) -> Retained<NSView> {
    let view = material(m, bounds, blur);
    view.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    view
}
fn material(m: MainThreadMarker, bounds: NSRect, blur: u8) -> Retained<NSView> {
    if blur > 0 && liquid() {
        let glass = NSGlassEffectView::initWithFrame(NSGlassEffectView::alloc(m), bounds);
        glass.setStyle(if blur == 1 {
            NSGlassEffectViewStyle::Regular
        } else {
            NSGlassEffectViewStyle::Clear
        });
        glass.setCornerRadius(0.);
        return Retained::into_super(glass);
    }
    let effect = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(m), bounds);
    effect.setMaterial(NSVisualEffectMaterial::HUDWindow);
    effect.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
    effect.setState(NSVisualEffectState::Active);
    Retained::into_super(effect)
}

unsafe fn open_window(m: MainThreadMarker, preview: bool) {
    let screen = NSScreen::mainScreen(m)
        .map_or(NSRect::new(NSPoint::ZERO, NSSize::new(1440., 900.)), |s| {
            s.visibleFrame()
        });
    let size = NSSize::new(
        (W as f64).min((screen.size.width - 40.).max(790.)),
        (H as f64).min((screen.size.height - 40.).max(555.)),
    );
    let rect = NSRect::new(
        NSPoint::new(
            screen.origin.x + ((screen.size.width - size.width) / 2.).floor(),
            screen.origin.y + ((screen.size.height - size.height) / 2.).floor(),
        ),
        size,
    );
    let window = NSWindow::initWithContentRect_styleMask_backing_defer(
        NSWindow::alloc(m),
        rect,
        NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Miniaturizable
            | NSWindowStyleMask::Resizable
            | NSWindowStyleMask::FullSizeContentView,
        NSBackingStoreType::Buffered,
        false,
    );
    window.setReleasedWhenClosed(false);
    window.setTitle(ns_string!("Spotilight"));
    window.setTitlebarAppearsTransparent(true);
    window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
    window.setTitlebarSeparatorStyle(NSTitlebarSeparatorStyle::None);
    window.setMovable(false);
    window.setTabbingMode(NSWindowTabbingMode::Disallowed);
    window.setAppearance(NSAppearance::appearanceNamed(NSAppearanceNameDarkAqua).as_deref());
    window.setContentMinSize(normal_minimum());
    window.setCollectionBehavior(NSWindowCollectionBehavior::FullScreenPrimary);
    window.setBackgroundColor(Some(&NSColor::blackColor()));

    // De l'arrière vers l'avant : flou du système, puis voile et image dans une couche.
    let bounds = NSRect::new(NSPoint::ZERO, size);
    let fills =
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable;
    let root = NSView::initWithFrame(NSView::alloc(m), bounds);
    root.setWantsLayer(true);
    let effect = backdrop(m, bounds, 0);
    effect.setHidden(true);
    let view = View::new(m);
    let layer = CALayer::new();
    layer.setContentsGravity(kCAGravityTopLeft);
    layer.setContentsScale(window.backingScaleFactor());
    layer.setOpaque(true);
    view.setLayer(Some(&layer));
    view.setWantsLayer(true);
    view.setAutoresizingMask(fills);
    root.addSubview(&effect);
    root.addSubview(&view);
    window.setContentView(Some(&root));
    HOST.with(|h| {
        let _ = h.window.set(window.clone());
        let _ = h.view.set(view.clone());
    });
    view.setFrame(root.bounds());
    window.makeFirstResponder(Some(&view));

    let mut app = App::new(!preview);
    app.options.glass_unavailable = false;
    if preview {
        app.act(Action::Demo, 0, None);
        #[cfg(feature = "mesures")]
        if let Some(n) = trial("--opacite").and_then(|n| n.parse::<u64>().ok()) {
            app.options.restore(&serde_json::json!({
                "glass": true, "opacity": n, "pastel": 15707093, "pastel_color": 15707093,
                "pastel_intensity": 80, "waves": 7, "zoom": 100,
                "blur": trial("--flou").and_then(|n| n.parse::<u64>().ok()),
                "tint": trial("--teinte").and_then(|n| n.parse::<u64>().ok())
            }));
            crate::glass::enable(true);
            if trial("--pastel").as_deref() == Some("non") {
                app.options.pastel = None;
            }
            if let Some(text) = trial("--cherche") {
                app.act(Action::Global, 0, None);
                app.edit(&text);
                app.submit();
            }
            if trial("--page").is_some() {
                app.act(Action::Preferences, 0, None);
            }
        }
        #[cfg(feature = "mesures")]
        if let Some(color) = trial("--fond") {
            let plain = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(m),
                screen,
                NSWindowStyleMask::Borderless,
                NSBackingStoreType::Buffered,
                false,
            );
            plain.setReleasedWhenClosed(false);
            let color = if color == "blanc" {
                NSColor::whiteColor()
            } else {
                NSColor::blackColor()
            };
            plain.setBackgroundColor(Some(&color));
            plain.orderFront(None);
            std::mem::forget(plain);
        }
    }
    WINDOW.with(|w| {
        *w.borrow_mut() = Some(Window {
            pip: pip::Mini::default(),
            pending: None,
            animation: None,
            scene: Some(Scene::new(layer, effect)),
            frame: None,
            slider: None,
            queue_drag: None,
            app,
            hits: vec![],
            hover: None,
            scale: window.backingScaleFactor() as f32,
        })
    });
    HOST.with(|h| {
        if let Some(d) = h.delegate.get() {
            window.setDelegate(Some(ProtocolObject::from_ref(&**d)));
        }
    });
    let common = NSRunLoopCommonModes;
    let link = view.displayLinkWithTarget_selector(&view, sel!(sillageFrame:));
    link.setPreferredFrameRateRange(CAFrameRateRange::new(60., 120., 120.));
    link.addToRunLoop_forMode(&NSRunLoop::mainRunLoop(), common);
    HOST.with(|h| {
        let _ = h.link.set(link);
        h.dirty.set(true);
    });
    let timer = NSTimer::timerWithTimeInterval_target_selector_userInfo_repeats(
        0.04,
        &view,
        sel!(sillageTimer:),
        None,
        true,
    );
    timer.setTolerance(0.008);
    NSRunLoop::mainRunLoop().addTimer_forMode(&timer, common);
    window.makeKeyAndOrderFront(None);
    place_lights();
    #[allow(deprecated)]
    NSApplication::sharedApplication(m).activateIgnoringOtherApps(true);
}

/// Recrée la barre des menus dans la langue actuelle.
pub fn relire_menus() {
    let Some(m) = MainThreadMarker::new() else {
        return;
    };
    if let Some(delegate) = HOST.with(|h| h.delegate.get().cloned()) {
        unsafe { menus(m, &delegate) };
    }
}
unsafe fn menus(m: MainThreadMarker, target: &Delegate) {
    const NONE: NSEventModifierFlags = NSEventModifierFlags::empty();
    let command = NSEventModifierFlags::Command;
    let shift = command | NSEventModifierFlags::Shift;
    let item = |menu: &NSMenu, title: &str, key: &str, flags, action: Sel, tag: Option<u16>| {
        let item = menu.addItemWithTitle_action_keyEquivalent(
            &NSString::from_str(title),
            Some(action),
            &NSString::from_str(key),
        );
        item.setKeyEquivalentModifierMask(flags);
        if let Some(tag) = tag {
            item.setTag(tag as isize);
            item.setTarget(Some(target));
        }
    };
    let own = sel!(sillageShortcut:);
    let plain = sel!(sillagePlain:);
    let bar = NSMenu::new(m);
    let menu = |title: &str| {
        let title = NSString::from_str(title);
        let menu = NSMenu::initWithTitle(NSMenu::alloc(m), &title);
        let holder = NSMenuItem::new(m);
        holder.setSubmenu(Some(&menu));
        bar.addItem(&holder);
        menu
    };
    let line = |menu: &NSMenu| menu.addItem(&NSMenuItem::separatorItem(m));

    let app = menu("Spotilight");
    item(
        &app,
        tr("À propos de Spotilight"),
        "",
        NONE,
        sel!(orderFrontStandardAboutPanel:),
        None,
    );
    line(&app);
    item(
        &app,
        tr("Préférences…"),
        ",",
        command,
        own,
        Some(VK_OEM_COMMA),
    );
    line(&app);
    item(
        &app,
        tr("Masquer Spotilight"),
        "h",
        command,
        sel!(hide:),
        None,
    );
    let others = command | NSEventModifierFlags::Option;
    item(
        &app,
        tr("Masquer les autres"),
        "h",
        others,
        sel!(hideOtherApplications:),
        None,
    );
    item(
        &app,
        trc("menu|Tout afficher"),
        "",
        NONE,
        sel!(unhideAllApplications:),
        None,
    );
    line(&app);
    item(
        &app,
        tr("Quitter Spotilight"),
        "q",
        command,
        sel!(terminate:),
        None,
    );

    let edit = menu(tr("Édition"));
    item(&edit, tr("Coller"), "v", command, own, Some(VK_V));
    item(
        &edit,
        tr("Tout sélectionner"),
        "a",
        command,
        own,
        Some(VK_A),
    );
    line(&edit);
    item(
        &edit,
        tr("Rechercher sur Spotify"),
        "l",
        command,
        own,
        Some(VK_L),
    );
    item(&edit, tr("Filtrer la liste"), "f", command, own, Some(VK_F));

    let play = menu(trc("menu|Lecture"));
    item(
        &play,
        tr("Lecture ou pause"),
        "",
        NONE,
        plain,
        Some(VK_SPACE),
    );
    item(&play, tr("Titre suivant"), "", NONE, plain, Some(VK_RIGHT));
    item(&play, tr("Titre précédent"), "", NONE, plain, Some(VK_LEFT));
    line(&play);
    item(&play, tr("Spotify Jam"), "j", command, own, Some(VK_J));

    let view = menu(tr("Présentation"));
    item(&view, tr("Mini-lecteur"), "m", shift, own, Some(VK_M));
    line(&view);
    item(
        &view,
        trc("zoom|Agrandir"),
        "+",
        command,
        own,
        Some(VK_OEM_PLUS),
    );
    item(
        &view,
        trc("zoom|Réduire"),
        "-",
        command,
        own,
        Some(VK_OEM_MINUS),
    );
    item(&view, tr("Taille réelle"), "0", command, own, Some(VK_0));

    line(&view);
    let control = command | NSEventModifierFlags::Control;
    item(
        &view,
        tr("Plein écran"),
        "f",
        control,
        sel!(toggleFullScreen:),
        None,
    );

    let window = menu(tr("Fenêtre"));
    item(
        &window,
        tr("Placer dans le Dock"),
        "m",
        command,
        sel!(performMiniaturize:),
        None,
    );
    item(
        &window,
        tr("Réduire/agrandir"),
        "",
        NONE,
        sel!(performZoom:),
        None,
    );
    item(
        &window,
        tr("Fermer"),
        "w",
        command,
        sel!(performClose:),
        None,
    );
    let ns = NSApplication::sharedApplication(m);
    ns.setMainMenu(Some(&bar));
    ns.setWindowsMenu(Some(&window));
}

extern "C" {
    fn signal(n: i32, f: extern "C" fn(i32)) -> usize;
    fn flock(fd: i32, how: i32) -> i32;
}
#[cfg(feature = "mesures")]
pub static DEAF: AtomicBool = AtomicBool::new(false);
extern "C" fn stopped(_: i32) {
    QUIT.store(true, Ordering::Relaxed);
}
/// Un seul Sillage pilote le moteur et ses fichiers.
fn single() -> Option<std::fs::File> {
    use std::os::fd::AsRawFd;
    let dir = crate::engine::home();
    std::fs::create_dir_all(&dir).ok()?;
    let file = std::fs::File::create(dir.join("instance.verrou")).ok()?;
    // LOCK_EX | LOCK_NB, rendu par le système même après un plantage.
    (unsafe { flock(file.as_raw_fd(), 2 | 4) } == 0).then_some(file)
}
pub fn run() {
    let m = MainThreadMarker::new().expect("thread principal");
    let name = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_stem().map(|n| n.to_string_lossy().to_lowercase()))
        .unwrap_or_default();
    let preview =
        name.starts_with("sillage-apercu") || std::env::args_os().any(|a| a == "--apercu");
    #[cfg(feature = "mesures")]
    DEAF.store(
        std::env::args_os().any(|a| a == "--sourd"),
        Ordering::Relaxed,
    );
    let lock = if preview { None } else { single() };
    if !preview && lock.is_none() {
        // Ramener la fenêtre déjà ouverte.
        let id = ns_string!("local.sillage.mac");
        for app in NSRunningApplication::runningApplicationsWithBundleIdentifier(id) {
            #[allow(deprecated)]
            app.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows);
        }
        return;
    }
    unsafe {
        for n in [1, 2, 15] {
            signal(n, stopped);
        }
        if !preview {
            super::update::cleanup();
            super::secret::adopt();
        }
        let app = NSApplication::sharedApplication(m);
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
        let delegate = Delegate::alloc(m).set_ivars(preview);
        let delegate: Retained<Delegate> = msg_send![super(delegate), init];
        app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        menus(m, &delegate);
        // La lecture et la file doivent avancer fenêtre cachée.
        let activity = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
            NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
            &NSString::from_str(tr("Lecture de musique")),
        );
        HOST.with(|h| {
            let _ = h.delegate.set(delegate);
            let _ = h.activity.set(activity);
            h.lock.set(lock);
        });
        app.run();
    }
}
