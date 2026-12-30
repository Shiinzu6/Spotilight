//! Mesure et tracé d'une ligne avec CoreText, sur les surfaces de `gdi`.
#![allow(non_snake_case, clippy::upper_case_acronyms)]
use super::{
    cf::{Cf, Ref},
    gdi::{self, Object, HDC, HGDIOBJ},
    sys::Foundation::{RECT, SIZE},
};
use std::{
    cell::RefCell,
    ffi::c_void,
    ptr::{null, null_mut},
};

pub const DT_LEFT: u32 = 0;
pub const DT_CENTER: u32 = 1;
pub const DT_RIGHT: u32 = 2;
pub const DT_VCENTER: u32 = 4;
pub const DT_SINGLELINE: u32 = 0x20;
pub const DT_NOCLIP: u32 = 0x100;
pub const DT_NOPREFIX: u32 = 0x800;
pub const DT_EDITCONTROL: u32 = 0x2000;
pub const DT_END_ELLIPSIS: u32 = 0x8000;
pub const DEFAULT_CHARSET: u8 = 1;
pub const ANTIALIASED_QUALITY: u8 = 4;
pub const TRANSPARENT: u32 = 1;

#[repr(C)]
#[derive(Clone, Copy)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}
#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGColorSpaceCreateDeviceRGB() -> Ref;
    fn CGBitmapContextCreate(
        data: *mut c_void,
        w: usize,
        h: usize,
        bits: usize,
        stride: usize,
        space: Ref,
        info: u32,
    ) -> Ref;
    fn CGContextSetRGBFillColor(c: Ref, r: f64, g: f64, b: f64, a: f64);
    fn CGContextSetTextPosition(c: Ref, x: f64, y: f64);
    fn CGContextClipToRect(c: Ref, r: Rect);
    fn CGContextTranslateCTM(c: Ref, x: f64, y: f64);
    fn CGContextScaleCTM(c: Ref, x: f64, y: f64);
    fn CGContextSetShouldSmoothFonts(c: Ref, on: bool);
    fn CGContextSetShouldAntialias(c: Ref, on: bool);
}
#[link(name = "CoreText", kind = "framework")]
extern "C" {
    static kCTFontAttributeName: Ref;
    static kCTForegroundColorFromContextAttributeName: Ref;
    fn CTFontCreateWithName(name: Ref, size: f64, matrix: *const c_void) -> Ref;
    fn CTFontCreateWithFontDescriptor(d: Ref, size: f64, matrix: *const c_void) -> Ref;
    fn CTFontGetAscent(f: Ref) -> f64;
    fn CTFontGetDescent(f: Ref) -> f64;
    fn CTLineCreateWithAttributedString(s: Ref) -> Ref;
    fn CTLineCreateTruncatedLine(line: Ref, w: f64, kind: u32, token: Ref) -> Ref;
    fn CTLineGetTypographicBounds(l: Ref, a: *mut f64, d: *mut f64, lead: *mut f64) -> f64;
    fn CTLineDraw(l: Ref, c: Ref);
    fn CTTypesetterCreateWithAttributedString(s: Ref) -> Ref;
    fn CTTypesetterSuggestClusterBreak(t: Ref, start: isize, w: f64) -> isize;
    fn CTFontManagerCreateFontDescriptorsFromData(data: Ref) -> Ref;
}
#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFAttributedStringCreate(alloc: Ref, s: Ref, attributes: Ref) -> Ref;
    fn CFArrayGetCount(a: Ref) -> isize;
    fn CFArrayGetValueAtIndex(a: Ref, i: isize) -> Ref;
    static kCFBooleanTrue: Ref;
}

pub(super) struct Font {
    ct: Cf,
    // Le dessin des caractères système dépend du corps. Les composer à leur taille
    // visible, puis agrandir le masque.
    zoom: f64,
}

type Registered = (&'static str, i32, Cf);
thread_local! {
    static PRIVATE: RefCell<Vec<Registered>> = const { RefCell::new(Vec::new()) };
}
/// Police privée d'une seule variante, lisible sur ce thread uniquement.
pub(super) fn register(bytes: &[u8], family: &'static str, weight: i32) -> bool {
    let found = (|| unsafe {
        let list = Cf::own(CTFontManagerCreateFontDescriptorsFromData(
            Cf::data(bytes)?.get(),
        ))?;
        if CFArrayGetCount(list.get()) != 1 {
            return None;
        }
        Cf::retain(CFArrayGetValueAtIndex(list.get(), 0))
    })();
    let Some(descriptor) = found else {
        return false;
    };
    PRIVATE.with_borrow_mut(|l| l.push((family, weight, descriptor)));
    true
}
pub(super) fn unregister(family: &'static str, weight: i32) {
    let _ = PRIVATE.try_with(|l| {
        l.borrow_mut()
            .retain(|(f, w, _)| *f != family || *w != weight)
    });
}

fn system(size: f64, weight: i32) -> Option<Cf> {
    use objc2_app_kit::{
        NSFont, NSFontWeightBlack, NSFontWeightBold, NSFontWeightMedium, NSFontWeightRegular,
        NSFontWeightSemibold,
    };
    unsafe {
        let trait_ = match weight {
            800.. => NSFontWeightBlack,
            700.. => NSFontWeightBold,
            600.. => NSFontWeightSemibold,
            500.. => NSFontWeightMedium,
            _ => NSFontWeightRegular,
        };
        let font = NSFont::systemFontOfSize_weight(size, trait_);
        Cf::retain(objc2::rc::Retained::as_ptr(&font).cast())
    }
}

#[allow(clippy::too_many_arguments)]
pub unsafe fn CreateFontW(
    height: i32,
    _: i32,
    _: i32,
    _: i32,
    weight: i32,
    _: u32,
    _: u32,
    _: u32,
    _: u32,
    _: u32,
    _: u32,
    _: u32,
    _: u32,
    name: *const u16,
) -> HGDIOBJ {
    let name = String::from_utf16_lossy(units(name, -1));
    let size = height.unsigned_abs().max(1) as f64;
    let private = PRIVATE.with_borrow(|l| {
        l.iter()
            .find(|(f, w, _)| *f == name && *w == weight)
            .map(|(_, _, d)| d.clone())
    });
    let mut zoom = 1.;
    let font = if let Some(d) = private {
        Cf::own(CTFontCreateWithFontDescriptor(d.get(), size, null()))
    } else if name == "Arial" {
        let exact = if weight >= 700 {
            "Arial-BoldMT"
        } else {
            "ArialMT"
        };
        Cf::string(exact).and_then(|n| Cf::own(CTFontCreateWithName(n.get(), size, null())))
    } else {
        zoom = if size < 28. * 3. { 6. } else { 4. };
        system(size / zoom, weight)
    };
    font.map_or(null_mut(), |ct| {
        gdi::object(Object::Font(Font { ct, zoom }))
    })
}

unsafe fn units<'a>(s: *const u16, n: i32) -> &'a [u16] {
    let n = if n < 0 {
        (0..).take_while(|&i| *s.add(i) != 0).count()
    } else {
        n as usize
    };
    std::slice::from_raw_parts(s, n)
}
impl Font {
    unsafe fn attributed(&self, s: &[u16]) -> Option<Cf> {
        let attributes = Cf::dictionary(&[
            (kCTFontAttributeName, self.ct.get()),
            (kCTForegroundColorFromContextAttributeName, kCFBooleanTrue),
        ])?;
        Cf::own(CFAttributedStringCreate(
            null(),
            Cf::utf16(s)?.get(),
            attributes.get(),
        ))
    }
    unsafe fn line(&self, s: &[u16]) -> Option<Cf> {
        Cf::own(CTLineCreateWithAttributedString(self.attributed(s)?.get()))
    }
    unsafe fn width(&self, line: &Cf) -> f64 {
        CTLineGetTypographicBounds(line.get(), null_mut(), null_mut(), null_mut()) * self.zoom
    }
    unsafe fn vertical(&self) -> (f64, f64) {
        (
            CTFontGetAscent(self.ct.get()) * self.zoom,
            CTFontGetDescent(self.ct.get()) * self.zoom,
        )
    }
}

pub unsafe fn SetBkMode(_: HDC, _: i32) -> i32 {
    TRANSPARENT as i32
}
pub unsafe fn GetTextExtentPoint32W(h: HDC, s: *const u16, n: i32, out: *mut SIZE) -> i32 {
    let Some(font) = gdi::font(h) else { return 0 };
    let Some(line) = font.line(units(s, n)) else {
        return 0;
    };
    let (up, down) = font.vertical();
    *out = SIZE {
        cx: font.width(&line).ceil() as i32,
        cy: (up + down).ceil() as i32,
    };
    1
}
/// Nombre d'unités UTF-16 qui tiennent dans `max` pixels, sans couper un caractère.
pub unsafe fn GetTextExtentExPointW(
    h: HDC,
    s: *const u16,
    n: i32,
    max: i32,
    fit: *mut i32,
    _: *mut i32,
    out: *mut SIZE,
) -> i32 {
    if GetTextExtentPoint32W(h, s, n, out) == 0 {
        return 0;
    }
    *fit = n;
    if (*out).cx > max {
        let set = gdi::font(h)
            .and_then(|f| Some((f.attributed(units(s, n))?, f.zoom)))
            .and_then(|(a, zoom)| {
                Some((
                    Cf::own(CTTypesetterCreateWithAttributedString(a.get()))?,
                    zoom,
                ))
            });
        let Some((set, zoom)) = set else { return 0 };
        *fit = CTTypesetterSuggestClusterBreak(set.get(), 0, max as f64 / zoom) as i32;
    }
    1
}
/// Une seule ligne, centrée en hauteur, abrégée par des points de suspension si demandé.
pub unsafe fn DrawTextW(h: HDC, s: *const u16, n: i32, r: *mut RECT, how: u32) -> i32 {
    let (Some(font), Some((bits, w, height, clip, origin, color))) =
        (gdi::font(h), gdi::text_target(h))
    else {
        return 0;
    };
    let r = &*r;
    let Some(mut line) = font.line(units(s, n)) else {
        return 0;
    };
    let room = (r.right - r.left) as f64;
    let mut width = font.width(&line);
    if how & DT_END_ELLIPSIS != 0 && width > room {
        let short = font.line(&[0x2026]).and_then(|dots| {
            Cf::own(CTLineCreateTruncatedLine(
                line.get(),
                room / font.zoom,
                1,
                dots.get(),
            ))
        });
        let Some(short) = short else { return 0 };
        line = short;
        width = font.width(&line);
    }
    let x = match how & 3 {
        DT_CENTER => r.left as f64 + ((room - width) / 2.).floor(),
        DT_RIGHT => r.right as f64 - width,
        _ => r.left as f64,
    } + origin.0 as f64;
    let (up, down) = font.vertical();
    let top = (r.top + origin.1) as f64 + (((r.bottom - r.top) as f64 - (up + down)) / 2.).round();
    let baseline = height as f64 - (top + up).round();
    let Some(space) = Cf::own(CGColorSpaceCreateDeviceRGB()) else {
        return 0;
    };
    // 32 bits petit-boutistes, alpha prémultiplié en tête : BGRA en mémoire.
    let Some(c) = Cf::own(CGBitmapContextCreate(
        bits.cast(),
        w as usize,
        height as usize,
        8,
        w as usize * 4,
        space.get(),
        2 | 2 << 12,
    )) else {
        return 0;
    };
    let c = c.get();
    let mut area = clip;
    if how & DT_NOCLIP == 0 {
        area.left = area.left.max(r.left + origin.0);
        area.top = area.top.max(r.top + origin.1);
        area.right = area.right.min(r.right + origin.0);
        area.bottom = area.bottom.min(r.bottom + origin.1);
    }
    if area.left >= area.right || area.top >= area.bottom {
        return 0;
    }
    CGContextClipToRect(
        c,
        Rect {
            x: area.left as f64,
            y: (height - area.bottom) as f64,
            w: (area.right - area.left) as f64,
            h: (area.bottom - area.top) as f64,
        },
    );
    CGContextSetShouldAntialias(c, true);
    CGContextSetShouldSmoothFonts(c, false);
    let channel = |shift: u32| ((color >> shift) & 255) as f64 / 255.;
    CGContextSetRGBFillColor(c, channel(0), channel(8), channel(16), 1.);
    CGContextTranslateCTM(c, x, baseline);
    CGContextScaleCTM(c, font.zoom, font.zoom);
    CGContextSetTextPosition(c, 0., 0.);
    CTLineDraw(line.get(), c);
    (up + down) as i32
}
