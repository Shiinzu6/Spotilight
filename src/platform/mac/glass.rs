//! Présentation dans un CALayer : flou du système, voile, puis image de Sillage.
use super::cf::{Cf, Ref};
use super::sys::Foundation::{HANDLE, RECT};
use crate::render::Surface;
use objc2::{rc::Retained, runtime::AnyObject, MainThreadMarker};
use objc2_app_kit::{NSView, NSWindowOrderingMode};
use objc2_foundation::{ns_string, NSDictionary, NSNumber, NSString};
use objc2_quartz_core::{CALayer, CATransaction};
use std::{cell::Cell, ffi::c_void};

#[link(name = "IOSurface", kind = "framework")]
extern "C" {
    fn IOSurfaceCreate(properties: Ref) -> Ref;
    fn IOSurfaceLock(s: Ref, options: u32, seed: *mut u32) -> i32;
    fn IOSurfaceUnlock(s: Ref, options: u32, seed: *mut u32) -> i32;
    fn IOSurfaceGetBaseAddress(s: Ref) -> *mut c_void;
    fn IOSurfaceGetBytesPerRow(s: Ref) -> usize;
    fn IOSurfaceIsInUse(s: Ref) -> u8;
    fn IOSurfaceSetValue(s: Ref, key: Ref, value: Ref);
}
#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    static kCGColorSpaceSRGB: Ref;
    fn CGColorSpaceCreateWithName(name: Ref) -> Ref;
    fn CGColorSpaceCopyPropertyList(space: Ref) -> Ref;
    fn CGColorCreateSRGB(r: f64, g: f64, b: f64, a: f64) -> Ref;
}

thread_local! {
    static LOOK: Cell<(u8, u8)> = const { Cell::new((0, 0)) };
}
/// Style du verre et part de pastel dans le voile, choisis dans les préférences.
pub fn set_look(blur: u8, tint: u8) {
    LOOK.set((blur, tint));
}
/// Chaque matériau laisse passer plus ou moins de lumière : le bas du réglage
/// garde assez de voile pour rester lisible devant une fenêtre blanche.
fn veil(percent: u64, blur: u8) -> f64 {
    let base = match blur {
        1 => 0.,
        2 => 0.45,
        _ => 0.25,
    };
    base + 0.7 * crate::glass::veil_alpha(percent) as f64 / 255.
}
/// Couleur du voile, toujours sombre.
fn shade(tint: u8) -> u32 {
    let part = [0., 0.1, 0.2][tint.min(2) as usize];
    crate::glass::pastel().map_or(0x0e0e0e, |rgb| crate::art::mix(0x0e0e0e, rgb, part))
}

const FRAMES: usize = 4;
struct Frame {
    surface: Cf,
    // Zones changées depuis la dernière copie dans cette image.
    stale: Vec<RECT>,
}
pub struct Scene {
    layer: Retained<CALayer>,
    effect: Retained<NSView>,
    frames: Vec<Frame>,
    size: (i32, i32),
    front: usize,
    blur: u8,
    look: Option<(bool, u64, u8, u32)>,
}

impl Scene {
    pub fn new(layer: Retained<CALayer>, effect: Retained<NSView>) -> Self {
        Self {
            layer,
            effect,
            frames: Vec::new(),
            size: (0, 0),
            front: 0,
            blur: 0,
            look: None,
        }
    }
    /// L'écran cadence toujours les images. La valeur n'est jamais lue.
    pub fn frame_signal(&self) -> Option<HANDLE> {
        Some(std::ptr::NonNull::dangling().as_ptr())
    }

    fn create(&self) -> Option<Frame> {
        let (w, h) = self.size;
        let keys = [
            ns_string!("IOSurfaceWidth"),
            ns_string!("IOSurfaceHeight"),
            ns_string!("IOSurfaceBytesPerElement"),
            ns_string!("IOSurfacePixelFormat"),
        ];
        let values = [w, h, 4, i32::from_be_bytes(*b"BGRA")].map(NSNumber::new_i32);
        let info = NSDictionary::<NSString, NSNumber>::from_retained_objects(&keys, &values);
        unsafe {
            let surface = Cf::own(IOSurfaceCreate(Retained::as_ptr(&info).cast()))?;
            // Sans profil, un écran P3 saturerait les couleurs.
            if let Some(list) = Cf::own(CGColorSpaceCreateWithName(kCGColorSpaceSRGB))
                .and_then(|space| Cf::own(CGColorSpaceCopyPropertyList(space.get())))
            {
                let key: *const NSString = ns_string!("IOSurfaceColorSpace");
                IOSurfaceSetValue(surface.get(), key.cast(), list.get());
            }
            Some(Frame {
                surface,
                stale: vec![RECT {
                    left: 0,
                    top: 0,
                    right: w,
                    bottom: h,
                }],
            })
        }
    }

    /// Remplace le fond natif, toujours placé sous l'image de Sillage.
    fn swap(&mut self, blur: u8) {
        let (Some(m), Some(root)) = (MainThreadMarker::new(), unsafe { self.effect.superview() })
        else {
            return;
        };
        let next = super::window::backdrop(m, root.bounds(), blur);
        root.addSubview_positioned_relativeTo(
            &next,
            NSWindowOrderingMode::Below,
            Some(&self.effect),
        );
        self.effect.removeFromSuperview();
        self.effect = next;
        self.blur = blur;
    }

    unsafe fn restyle(&mut self, amount: u64) {
        let (blur, tint) = LOOK.get();
        let look = (crate::glass::enabled(), amount, blur, shade(tint));
        if self.look == Some(look) {
            return;
        }
        self.look = Some(look);
        let (glass, amount, blur, shade) = look;
        super::window::set_translucent(glass);
        if self.blur != blur {
            self.swap(blur);
        }
        self.effect.setHidden(!glass);
        self.layer.setOpaque(!glass);
        let alpha = if glass { veil(amount, blur) } else { 1. };
        let [_, r, g, b] = if glass { shade } else { 0 }
            .to_be_bytes()
            .map(|v| v as f64 / 255.);
        if let Some(color) = Cf::own(CGColorCreateSRGB(r, g, b, alpha)) {
            let _: () =
                objc2::msg_send![&*self.layer, setBackgroundColor: color.get().cast::<ColorRef>()];
        }
    }

    pub unsafe fn present(
        &mut self,
        image: &Surface,
        dirty: RECT,
        extra: Option<RECT>,
        amount: u64,
    ) -> Result<(), ()> {
        if self.size != (image.w, image.h) {
            self.size = (image.w, image.h);
            self.frames.clear();
            self.front = usize::MAX;
        }
        for r in [Some(dirty), extra].into_iter().flatten() {
            for f in &mut self.frames {
                f.mark(r, self.size);
            }
        }
        let free = (1..=self.frames.len())
            .map(|i| self.front.wrapping_add(i) % self.frames.len())
            .find(|&i| i != self.front && IOSurfaceIsInUse(self.frames[i].surface.get()) == 0);
        let index = match free {
            Some(i) => i,
            None if self.frames.len() < FRAMES => {
                let frame = self.create().ok_or(())?;
                self.frames.push(frame);
                self.frames.len() - 1
            }
            None => self.front.wrapping_add(1) % self.frames.len(),
        };
        #[cfg(feature = "mesures")]
        trace(image, amount);
        let glass = crate::glass::enabled();
        let frame = &mut self.frames[index];
        let s = frame.surface.get();
        if IOSurfaceLock(s, 0, std::ptr::null_mut()) != 0 {
            return Err(());
        }
        let stride = IOSurfaceGetBytesPerRow(s);
        let base = IOSurfaceGetBaseAddress(s).cast::<u8>();
        for r in frame.stale.drain(..) {
            let n = (r.right - r.left) as usize;
            for y in r.top as usize..r.bottom as usize {
                let from = std::slice::from_raw_parts(
                    image.bits.add(y * image.w as usize + r.left as usize),
                    n,
                );
                let to = std::slice::from_raw_parts_mut(
                    base.add(y * stride).cast::<u32>().add(r.left as usize),
                    n,
                );
                if glass {
                    to.copy_from_slice(from);
                } else {
                    // Le mode classique laisse souvent l'alpha à zéro sur un pixel opaque.
                    for (to, from) in to.iter_mut().zip(from) {
                        *to = from | 0xff000000;
                    }
                }
            }
        }
        IOSurfaceUnlock(s, 0, std::ptr::null_mut());
        self.front = index;
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        self.restyle(amount);
        self.layer.setContents(Some(&*s.cast::<AnyObject>()));
        CATransaction::commit();
        Ok(())
    }
}
/// Une ligne par image pendant l'essai `--trace=fichier` : voile, pixels changés
/// hors de l'infobulle, puis opacité moyenne dans sa zone.
#[cfg(feature = "mesures")]
fn trace(image: &Surface, amount: u64) {
    use std::io::Write;
    thread_local! { static LAST: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) }; }
    let Some(path) = super::window::trial("--trace") else {
        return;
    };
    let pixels = unsafe { std::slice::from_raw_parts(image.bits, (image.w * image.h) as usize) };
    let tip = crate::tips::region();
    let (mut out, mut sum, mut n) = (0, 0u64, 0u64);
    LAST.with_borrow_mut(|last| {
        last.resize(pixels.len(), 0);
        for (i, (&p, &old)) in pixels.iter().zip(last.iter()).enumerate() {
            let (x, y) = (i as i32 % image.w, i as i32 / image.w);
            if tip.is_some_and(|r| x >= r.left && x < r.right && y >= r.top && y < r.bottom) {
                sum += (p >> 24) as u64;
                n += 1;
            } else if p != old && y < image.h - 216 {
                // Les ondes du lecteur bougent sans arrêt en bas.
                out += 1;
            }
        }
        last.copy_from_slice(pixels);
    });
    let (blur, tint) = LOOK.get();
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(
            f,
            "voile {:06x} {:.3} | hors {out} | infobulle {}",
            shade(tint),
            veil(amount, blur),
            sum.checked_div(n).map_or(-1, |v| v as i64)
        );
    }
}
impl Frame {
    fn mark(&mut self, r: RECT, (w, h): (i32, i32)) {
        let r = RECT {
            left: r.left.max(0),
            top: r.top.max(0),
            right: r.right.min(w),
            bottom: r.bottom.min(h),
        };
        let inside = |a: RECT, b: RECT| {
            a.left >= b.left && a.top >= b.top && a.right <= b.right && a.bottom <= b.bottom
        };
        if r.left >= r.right || r.top >= r.bottom || self.stale.iter().any(|s| inside(r, *s)) {
            return;
        }
        self.stale.retain(|s| !inside(*s, r));
        self.stale.push(r);
        if self.stale.len() > 6 {
            self.stale = vec![RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            }];
        }
    }
}

#[repr(C)]
struct ColorRef {
    _private: [u8; 0],
}
unsafe impl objc2::encode::RefEncode for ColorRef {
    const ENCODING_REF: objc2::encode::Encoding =
        objc2::encode::Encoding::Pointer(&objc2::encode::Encoding::Struct("CGColor", &[]));
}
