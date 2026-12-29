//! Présentation dans un CALayer : flou du système, voile, puis image de Sillage.
use super::cf::{Cf, Ref};
use super::sys::Foundation::{HANDLE, RECT};
use crate::render::Surface;
use objc2::{rc::Retained, runtime::AnyObject, MainThreadMarker};
use objc2_app_kit::{NSView, NSWindowOrderingMode};
use objc2_foundation::{ns_string, NSDictionary, NSNumber, NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::{kCAGravityTopLeft, CALayer, CATransaction};
use std::{
    cell::Cell,
    ffi::c_void,
    time::{Duration, Instant},
};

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
    static BAND: Cell<(i32, i32)> = const { Cell::new((0, 0)) };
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

/// Bande des ondes, en pixels de l'image : elle change à chaque image de l'écran.
/// Une bande vide affiche tout dans la couche principale.
pub fn set_band(top: i32, bottom: i32) {
    BAND.set((top, bottom));
}

// Une image affichée, une en attente d'affichage, une à dessiner.
const FRAMES: usize = 3;
/// La bande change à chaque image et ne pèse presque rien : une réserve de plus.
const BAND_FRAMES: usize = 4;
/// Sans nouveau dessin pendant ce délai, une seule image suffit.
const REST: Duration = Duration::from_millis(800);
struct Frame {
    surface: Cf,
    // Zones changées depuis la dernière copie dans cette image.
    stale: Vec<RECT>,
}
/// Images d'une couche. Elles couvrent `size` pixels à partir de la ligne `top`.
#[derive(Default)]
struct Stack {
    frames: Vec<Frame>,
    size: (i32, i32),
    top: i32,
    front: usize,
    last: Option<Instant>,
}
pub struct Scene {
    layer: Retained<CALayer>,
    /// Bande des ondes, au-dessus de la couche principale, transparente à cet endroit.
    strip: Retained<CALayer>,
    effect: Retained<NSView>,
    main: Stack,
    waves: Stack,
    blur: u8,
    look: Option<(bool, u64, u8, u32)>,
}

impl Stack {
    /// Repart de zéro si la place change. Vrai dans ce cas.
    fn fit(&mut self, size: (i32, i32), top: i32) -> bool {
        let moved = (self.size, self.top) != (size, top);
        if moved {
            *self = Self {
                size,
                top,
                front: usize::MAX,
                ..Self::default()
            };
        }
        moved
    }
    /// Copie les zones changées, sauf les lignes de `hole`. Rend l'image à afficher,
    /// ou rien quand cette couche ne change pas.
    unsafe fn draw(
        &mut self,
        image: &Surface,
        zones: &[RECT],
        hole: (i32, i32),
        glass: bool,
    ) -> Result<Option<Ref>, ()> {
        let (w, h) = self.size;
        if w < 1 || h < 1 {
            return Ok(None);
        }
        // Seule la bande commence plus bas que l'image.
        let limit = if self.top > 0 { BAND_FRAMES } else { FRAMES };
        let mut changed = self.frames.is_empty();
        for r in zones {
            if r.top >= hole.0 && r.bottom <= hole.1 {
                continue;
            }
            let r = RECT {
                left: r.left.max(0),
                top: (r.top - self.top).max(0),
                right: r.right.min(w),
                bottom: (r.bottom - self.top).min(h),
            };
            if r.left >= r.right || r.top >= r.bottom {
                continue;
            }
            changed = true;
            for f in &mut self.frames {
                f.mark(r, self.size);
            }
        }
        if !changed {
            return Ok(None);
        }
        let free = (1..=self.frames.len())
            .map(|i| self.front.wrapping_add(i) % self.frames.len())
            .find(|&i| i != self.front && IOSurfaceIsInUse(self.frames[i].surface.get()) == 0);
        let index = match free {
            Some(i) => i,
            None if self.frames.len() < limit => {
                self.frames.push(Frame::new(self.size).ok_or(())?);
                self.frames.len() - 1
            }
            None => self.front.wrapping_add(1) % self.frames.len(),
        };
        let frame = &mut self.frames[index];
        let s = frame.surface.get();
        if IOSurfaceLock(s, 0, std::ptr::null_mut()) != 0 {
            return Err(());
        }
        let stride = IOSurfaceGetBytesPerRow(s);
        let base = IOSurfaceGetBaseAddress(s).cast::<u8>();
        for r in frame.stale.drain(..) {
            let n = (r.right - r.left) as usize;
            for y in r.top..r.bottom {
                let line = y + self.top;
                if line >= hole.0 && line < hole.1 {
                    continue;
                }
                let from = std::slice::from_raw_parts(
                    image.bits.add((line * image.w + r.left) as usize),
                    n,
                );
                let to = std::slice::from_raw_parts_mut(
                    base.add(y as usize * stride)
                        .cast::<u32>()
                        .add(r.left as usize),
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
        self.last = Some(Instant::now());
        Ok(Some(s))
    }
    /// Ne garde que l'image affichée. Vrai quand cette couche est au repos.
    fn rest(&mut self) -> bool {
        if self.last.is_some_and(|t| t.elapsed() < REST) {
            return false;
        }
        if self.frames.len() > 1 && self.front < self.frames.len() {
            self.frames.swap(0, self.front);
            self.frames.truncate(1);
            self.front = 0;
        }
        true
    }
    /// Recopie l'image affichée dans `pixels`, sauf les lignes de `hole`.
    unsafe fn read(&self, pixels: &mut [u32], hole: (i32, i32)) -> Option<()> {
        let (w, h) = self.size;
        if w < 1 || h < 1 {
            return Some(());
        }
        let s = self.frames.get(self.front)?.surface.get();
        // 1 : lecture seule.
        if IOSurfaceLock(s, 1, std::ptr::null_mut()) != 0 {
            return None;
        }
        let stride = IOSurfaceGetBytesPerRow(s);
        let base = IOSurfaceGetBaseAddress(s).cast::<u8>();
        for y in (0..h).filter(|y| !(hole.0..hole.1).contains(&(y + self.top))) {
            let from =
                std::slice::from_raw_parts(base.add(y as usize * stride).cast::<u32>(), w as usize);
            pixels[((y + self.top) * w) as usize..][..w as usize].copy_from_slice(from);
        }
        IOSurfaceUnlock(s, 1, std::ptr::null_mut());
        Some(())
    }
}

impl Scene {
    pub fn new(layer: Retained<CALayer>, effect: Retained<NSView>) -> Self {
        let strip = CALayer::new();
        strip.setContentsGravity(unsafe { kCAGravityTopLeft });
        layer.addSublayer(&strip);
        Self {
            layer,
            strip,
            effect,
            main: Stack::default(),
            waves: Stack::default(),
            blur: 0,
            look: None,
        }
    }
    /// L'écran cadence toujours les images. La valeur n'est jamais lue.
    pub fn frame_signal(&self) -> Option<HANDLE> {
        Some(std::ptr::NonNull::dangling().as_ptr())
    }
    /// Libère les images inutiles. Vrai quand plus rien ne bouge : le tampon de
    /// dessin peut être libéré aussi, `restore` le reconstruira.
    pub fn rest(&mut self) -> bool {
        self.main.rest() & self.waves.rest()
    }
    fn hole(&self) -> (i32, i32) {
        (self.waves.top, self.waves.top + self.waves.size.1)
    }
    /// Le tampon de dessin, relu depuis l'image affichée.
    pub fn restore(&self, w: i32, h: i32) -> Option<Surface> {
        if self.main.size != (w, h) || self.main.frames.is_empty() {
            return None;
        }
        let mut done = None;
        let image = Surface::new(w, h, |pixels| unsafe {
            done = self
                .main
                .read(pixels, self.hole())
                .and_then(|_| self.waves.read(pixels, (0, 0)));
        })?;
        done.map(|_| image)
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
        #[cfg(feature = "mesures")]
        trace(image, amount);
        let glass = crate::glass::enabled();
        let (top, bottom) = BAND.get();
        let (top, bottom) = (top.clamp(0, image.h), bottom.clamp(0, image.h));
        if self.waves.fit((image.w, (bottom - top).max(0)), top) {
            // Le trou a bougé (zoom, mini-lecteur) : la grande image a de vieux pixels.
            self.main = Stack::default();
        }
        self.main.fit((image.w, image.h), 0);
        let hole = self.hole();
        let zones = [Some(dirty), extra];
        let zones: Vec<RECT> = zones.into_iter().flatten().collect();
        let main = self.main.draw(image, &zones, hole, glass)?;
        let waves = self.waves.draw(image, &zones, (0, 0), glass)?;
        // Les deux couches changent dans la même transaction : aucun décalage visible.
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        self.restyle(amount);
        if let Some(s) = main {
            self.layer.setContents(Some(&*s.cast::<AnyObject>()));
        }
        if let Some(s) = waves {
            self.strip.setContents(Some(&*s.cast::<AnyObject>()));
        }
        self.place();
        CATransaction::commit();
        Ok(())
    }
    /// Pose la bande au pixel près, sur le trou de la couche principale.
    fn place(&self) {
        let (w, h) = self.waves.size;
        self.strip.setHidden(h < 1);
        if h < 1 {
            return;
        }
        let k = self.layer.contentsScale();
        let bounds = self.layer.bounds();
        let y = if self.layer.contentsAreFlipped() {
            self.waves.top as f64 / k
        } else {
            bounds.size.height - (self.waves.top + h) as f64 / k
        };
        let frame = NSRect::new(NSPoint::new(0., y), NSSize::new(w as f64 / k, h as f64 / k));
        if self.strip.contentsScale() != k {
            self.strip.setContentsScale(k);
        }
        if self.strip.frame() != frame {
            self.strip.setFrame(frame);
        }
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
    fn new((w, h): (i32, i32)) -> Option<Self> {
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
            Some(Self {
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

#[cfg(test)]
mod tests {
    use super::*;
    const W: i32 = 64;
    const H: i32 = 48;
    const HOLE: (i32, i32) = (30, 42);

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }
    fn read(main: &Stack, waves: &Stack) -> Vec<u32> {
        let mut out = vec![0; (W * H) as usize];
        unsafe {
            main.read(&mut out, HOLE).unwrap();
            waves.read(&mut out, (0, 0)).unwrap();
        }
        out
    }

    #[test]
    fn two_layers_always_rebuild_the_exact_image() {
        let image = Surface::new(W, H, |p| p.fill(0x80402010)).unwrap();
        let pixels = unsafe { std::slice::from_raw_parts_mut(image.bits, (W * H) as usize) };
        let (mut main, mut waves) = (Stack::default(), Stack::default());
        main.fit((W, H), 0);
        waves.fit((W, HOLE.1 - HOLE.0), HOLE.0);
        let mut seed = 7u32;
        let mut random = |n: i32| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as i32 % n
        };
        for step in 0..400 {
            let zone = match step % 3 {
                _ if step == 0 => rect(0, 0, W, H),
                0 => rect(0, HOLE.0, W, HOLE.1),
                _ => {
                    let (x, y) = (random(W), random(H));
                    rect(x, y, x + 1 + random(W - x), y + 1 + random(H - y))
                }
            };
            for y in zone.top..zone.bottom {
                for x in zone.left..zone.right {
                    pixels[(y * W + x) as usize] = random(i32::MAX) as u32;
                }
            }
            let shown = unsafe {
                waves.draw(&image, &[zone], (0, 0), true).unwrap();
                main.draw(&image, &[zone], HOLE, true).unwrap()
            };
            // Les ondes seules ne touchent jamais la grande image.
            if step > 0 && step % 3 == 0 {
                assert!(shown.is_none());
            }
            if step % 50 == 49 {
                main.last = None;
                waves.last = None;
                assert!(main.rest() && waves.rest());
                assert_eq!((main.frames.len(), waves.frames.len()), (1, 1));
            }
            assert!(main.frames.len() <= FRAMES && waves.frames.len() <= BAND_FRAMES);
            assert!(read(&main, &waves) == pixels, "étape {step}");
        }
    }

    #[test]
    fn recent_images_are_kept() {
        let image = Surface::new(W, H, |p| p.fill(1)).unwrap();
        let mut main = Stack::default();
        main.fit((W, H), 0);
        for _ in 0..2 {
            unsafe { main.draw(&image, &[rect(0, 0, W, H)], (0, 0), true) }.unwrap();
        }
        assert!(!main.rest());
        assert_eq!(main.frames.len(), 2);
        // Une autre taille repart de zéro.
        assert!(main.fit((W, H - 1), 0) && main.frames.is_empty());
        assert!(!main.fit((W, H - 1), 0));
    }
}
