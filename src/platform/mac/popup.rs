//! Petit panneau flottant, à côté de la fenêtre : le curseur de volume.
use super::{sys::Foundation::*, window};
use crate::render::Surface;
use objc2::{define_class, msg_send, rc::Retained, AnyThread, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::*;
use objc2_foundation::*;
use std::cell::RefCell;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Move,
    Down,
    Up,
    Leave,
    Wheel,
}
thread_local! {
    static PANEL: RefCell<Option<(Retained<NSPanel>, Retained<Slider>)>> = const { RefCell::new(None) };
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "SillagePopup"]
    struct Slider;

    unsafe impl NSObjectProtocol for Slider {}
    impl Slider {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool {
            true
        }
        #[unsafe(method(acceptsFirstMouse:))]
        fn first_mouse(&self, _: Option<&NSEvent>) -> bool {
            true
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
        #[unsafe(method(mouseEntered:))]
        fn entered(&self, e: &NSEvent) {
            self.tell(Event::Move, e);
        }
        #[unsafe(method(mouseMoved:))]
        fn moved(&self, e: &NSEvent) {
            NSCursor::pointingHandCursor().set();
            self.tell(Event::Move, e);
        }
        #[unsafe(method(mouseExited:))]
        fn exited(&self, e: &NSEvent) {
            self.tell(Event::Leave, e);
        }
        #[unsafe(method(mouseDown:))]
        fn down(&self, e: &NSEvent) {
            self.tell(Event::Down, e);
        }
        #[unsafe(method(mouseDragged:))]
        fn dragged(&self, e: &NSEvent) {
            self.tell(Event::Move, e);
        }
        #[unsafe(method(mouseUp:))]
        fn up(&self, e: &NSEvent) {
            self.tell(Event::Up, e);
            let p = self.convertPoint_fromView(e.locationInWindow(), None);
            let b = self.bounds().size;
            if !(0. ..b.width).contains(&p.x) || !(0. ..b.height).contains(&p.y) {
                self.tell(Event::Leave, e);
            }
        }
        #[unsafe(method(scrollWheel:))]
        fn wheel(&self, e: &NSEvent) {
            window::popup_event(Event::Wheel, window::wheel_delta(e) as i32);
        }
    }
);
impl Slider {
    fn tell(&self, event: Event, e: &NSEvent) {
        let p = self.convertPoint_fromView(e.locationInWindow(), None);
        let k = self.window().map_or(2., |w| w.backingScaleFactor());
        window::popup_event(event, (p.y * k).floor() as i32);
    }
}
/// Copie du dessin : la couche garde sa propre image.
fn picture(image: &Surface, k: f64) -> Option<Retained<NSImage>> {
    let (w, h) = (image.w as usize, image.h as usize);
    let rep = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            w as isize,
            h as isize,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            (w * 4) as isize,
            32,
        )
    }?;
    let (from, to) = unsafe {
        (
            std::slice::from_raw_parts(image.bits, w * h),
            std::slice::from_raw_parts_mut(rep.bitmapData().cast::<[u8; 4]>(), w * h),
        )
    };
    for (to, from) in to.iter_mut().zip(from) {
        let [b, g, r, a] = from.to_le_bytes();
        *to = [r, g, b, a];
    }
    let size = NSSize::new(w as f64 / k, h as f64 / k);
    let picture = NSImage::initWithSize(NSImage::alloc(), size);
    picture.addRepresentation(&rep);
    Some(picture)
}
pub unsafe fn show(_: HWND, r: RECT, image: &Surface) {
    let Some(m) = MainThreadMarker::new() else {
        return;
    };
    let (frame, k) = window::screen_rect(r);
    PANEL.with_borrow_mut(|slot| {
        let fresh = slot.is_none();
        let (panel, view) = slot.get_or_insert_with(|| {
            let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
                NSPanel::alloc(m),
                frame,
                NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
                NSBackingStoreType::Buffered,
                false,
            );
            panel.setReleasedWhenClosed(false);
            panel.setOpaque(false);
            panel.setBackgroundColor(Some(&NSColor::clearColor()));
            panel.setHasShadow(true);
            panel.setHidesOnDeactivate(false);
            panel.setLevel(NSFloatingWindowLevel + 1);
            panel.setCollectionBehavior(
                NSWindowCollectionBehavior::CanJoinAllSpaces
                    | NSWindowCollectionBehavior::FullScreenAuxiliary,
            );
            let view: Retained<Slider> = msg_send![super(Slider::alloc(m).set_ivars(())), init];
            view.setWantsLayer(true);
            panel.setContentView(Some(&view));
            (panel, view)
        });
        if panel.frame() != frame {
            panel.setFrame_display(frame, false);
        }
        if let (Some(layer), Some(picture)) = (view.layer(), picture(image, k)) {
            layer.setContentsScale(k);
            layer.setContents(Some(&picture));
        }
        if fresh {
            panel.orderFrontRegardless();
        }
    });
}
pub fn hide() {
    if let Some((panel, view)) = PANEL.take() {
        panel.orderOut(None);
        // Le panneau peut se fermer pendant son propre clic : le garder jusqu'à la fin du geste.
        let _ = Retained::autorelease_ptr(panel);
        let _ = Retained::autorelease_ptr(view);
    }
}
