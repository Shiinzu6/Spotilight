//! Surfaces logicielles 32 bits, de haut en bas. Même contrat que les appels GDI employés.
#![allow(non_snake_case, clippy::upper_case_acronyms)]
use super::{sys::Foundation::RECT, text::Font};
use std::{
    ffi::c_void,
    ptr::{addr_of_mut, null_mut},
};

pub type HDC = *mut c_void;
pub type HGDIOBJ = *mut c_void;
pub type HBITMAP = *mut c_void;
pub type HBRUSH = *mut c_void;
pub type COLORREF = u32;

pub const DIB_RGB_COLORS: u32 = 0;
pub const DC_BRUSH: i32 = 18;
pub const SRCCOPY: u32 = 0x00cc0020;
pub const AC_SRC_OVER: u32 = 0;
pub const AC_SRC_ALPHA: u32 = 1;
pub const OBJ_BITMAP: i32 = 7;
const CLR_INVALID: COLORREF = u32::MAX;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct BITMAPINFOHEADER {
    pub biSize: u32,
    pub biWidth: i32,
    pub biHeight: i32,
    pub biPlanes: u16,
    pub biBitCount: u16,
    pub biCompression: u32,
    pub biSizeImage: u32,
    pub biXPelsPerMeter: i32,
    pub biYPelsPerMeter: i32,
    pub biClrUsed: u32,
    pub biClrImportant: u32,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct BITMAPINFO {
    pub bmiHeader: BITMAPINFOHEADER,
    pub bmiColors: [u32; 1],
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct BITMAP {
    pub bmWidth: i32,
    pub bmHeight: i32,
    pub bmWidthBytes: i32,
    pub bmBitsPixel: u16,
    pub bmBits: *mut c_void,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct DIBSECTION {
    pub dsBm: BITMAP,
}
impl Default for DIBSECTION {
    fn default() -> Self {
        Self {
            dsBm: BITMAP {
                bmWidth: 0,
                bmHeight: 0,
                bmWidthBytes: 0,
                bmBitsPixel: 0,
                bmBits: null_mut(),
            },
        }
    }
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct BLENDFUNCTION {
    pub BlendOp: u8,
    pub BlendFlags: u8,
    pub SourceConstantAlpha: u8,
    pub AlphaFormat: u8,
}

pub(super) struct Bitmap {
    w: i32,
    h: i32,
    bits: *mut u32,
}
extern "C" {
    fn mmap(
        at: *mut c_void,
        len: usize,
        prot: i32,
        flags: i32,
        fd: i32,
        offset: i64,
    ) -> *mut c_void;
    fn munmap(at: *mut c_void, len: usize) -> i32;
}
/// Au-delà, demander les pages au système : malloc garderait celles d'une
/// surface libérée, comptées dans la mémoire de l'app.
const MAPPED: usize = 1 << 18;
/// Pixels à zéro. `free_pixels` les libère avec le même compte.
unsafe fn alloc_pixels(n: usize) -> *mut u32 {
    if n < MAPPED {
        return Box::into_raw(vec![0u32; n].into_boxed_slice()).cast();
    }
    // Lecture et écriture, privé et anonyme.
    let at = mmap(null_mut(), n * 4, 1 | 2, 0x2 | 0x1000, -1, 0);
    if at as isize == -1 {
        null_mut()
    } else {
        at.cast()
    }
}
unsafe fn free_pixels(at: *mut u32, n: usize) {
    if n < MAPPED {
        drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(at, n)));
    } else {
        munmap(at.cast(), n * 4);
    }
}
impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe { free_pixels(self.bits, self.w as usize * self.h as usize) }
    }
}
pub(super) enum Object {
    Bitmap(Bitmap),
    Font(Font),
}

#[derive(Clone, Copy)]
struct State {
    bitmap: *mut Object,
    font: *mut Object,
    origin: (i32, i32),
    clip: RECT,
    brush: COLORREF,
    text: COLORREF,
}
pub(super) struct Dc {
    now: State,
    saved: Vec<State>,
}

unsafe fn dc<'a>(h: HDC) -> Option<&'a mut Dc> {
    h.cast::<Dc>().as_mut()
}
impl Dc {
    unsafe fn target(&self) -> Option<&Bitmap> {
        match self.now.bitmap.as_ref()? {
            Object::Bitmap(b) => Some(b),
            Object::Font(_) => None,
        }
    }
    fn device(&self, r: RECT) -> RECT {
        let (x, y) = self.now.origin;
        RECT {
            left: r.left + x,
            top: r.top + y,
            right: r.right + x,
            bottom: r.bottom + y,
        }
    }
}
fn intersect(a: RECT, b: RECT) -> RECT {
    RECT {
        left: a.left.max(b.left),
        top: a.top.max(b.top),
        right: a.right.min(b.right),
        bottom: a.bottom.min(b.bottom),
    }
}
fn empty(r: RECT) -> bool {
    r.left >= r.right || r.top >= r.bottom
}
/// Tampon, dimensions, découpe et origine, pour le tracé du texte.
pub(super) unsafe fn text_target(h: HDC) -> Option<(*mut u32, i32, i32, RECT, (i32, i32), u32)> {
    let d = dc(h)?;
    let b = d.target()?;
    Some((b.bits, b.w, b.h, d.now.clip, d.now.origin, d.now.text))
}
pub(super) unsafe fn font<'a>(h: HDC) -> Option<&'a Font> {
    match dc(h)?.now.font.as_ref()? {
        Object::Font(f) => Some(f),
        Object::Bitmap(_) => None,
    }
}
pub(super) fn object(o: Object) -> HGDIOBJ {
    Box::into_raw(Box::new(o)).cast()
}

pub unsafe fn CreateCompatibleDC(_: HDC) -> HDC {
    Box::into_raw(Box::new(Dc {
        now: State {
            bitmap: null_mut(),
            font: null_mut(),
            origin: (0, 0),
            clip: RECT::default(),
            brush: 0xffffff,
            text: 0,
        },
        saved: Vec::new(),
    }))
    .cast()
}
pub unsafe fn DeleteDC(h: HDC) -> i32 {
    if h.is_null() {
        return 0;
    }
    drop(Box::from_raw(h.cast::<Dc>()));
    1
}
pub unsafe fn CreateDIBSection(
    _: HDC,
    info: *const BITMAPINFO,
    _: u32,
    bits: *mut *mut c_void,
    _: *mut c_void,
    _: u32,
) -> HBITMAP {
    let head = &(*info).bmiHeader;
    let (w, h) = (head.biWidth, -head.biHeight);
    if w < 1 || h < 1 || head.biBitCount != 32 {
        return null_mut();
    }
    let start = alloc_pixels(w as usize * h as usize);
    if start.is_null() {
        return null_mut();
    }
    *bits = start.cast();
    object(Object::Bitmap(Bitmap { w, h, bits: start }))
}

// L'ancien objet d'un contexte neuf. Ne jamais le libérer ni le lire.
static mut STOCK: u8 = 0;
fn stock() -> HGDIOBJ {
    addr_of_mut!(STOCK).cast()
}
pub unsafe fn SelectObject(h: HDC, o: HGDIOBJ) -> HGDIOBJ {
    let Some(d) = dc(h) else { return null_mut() };
    if o.is_null() {
        return null_mut();
    }
    let or_stock = |p: *mut Object| if p.is_null() { stock() } else { p.cast() };
    if o == stock() {
        // Rendre au contexte son état initial, quel que soit l'objet remplacé.
        let old = if d.now.font.is_null() {
            std::mem::replace(&mut d.now.bitmap, null_mut())
        } else {
            std::mem::replace(&mut d.now.font, null_mut())
        };
        return or_stock(old);
    }
    let o = o.cast::<Object>();
    match &*o {
        Object::Bitmap(b) => {
            d.now.clip = RECT {
                left: 0,
                top: 0,
                right: b.w,
                bottom: b.h,
            };
            or_stock(std::mem::replace(&mut d.now.bitmap, o))
        }
        Object::Font(_) => or_stock(std::mem::replace(&mut d.now.font, o)),
    }
}
pub unsafe fn DeleteObject(o: HGDIOBJ) -> i32 {
    if o.is_null() || o == stock() {
        return 0;
    }
    drop(Box::from_raw(o.cast::<Object>()));
    1
}
pub unsafe fn GetCurrentObject(h: HDC, kind: u32) -> HGDIOBJ {
    match dc(h) {
        Some(d) if kind == OBJ_BITMAP as u32 => d.now.bitmap.cast(),
        _ => null_mut(),
    }
}
pub unsafe fn GetObjectW(o: HGDIOBJ, size: i32, out: *mut c_void) -> i32 {
    if size != size_of::<DIBSECTION>() as i32 {
        return 0;
    }
    let Some(Object::Bitmap(b)) = o.cast::<Object>().as_ref() else {
        return 0;
    };
    (*out.cast::<DIBSECTION>()).dsBm = BITMAP {
        bmWidth: b.w,
        bmHeight: b.h,
        bmWidthBytes: b.w * 4,
        bmBitsPixel: 32,
        bmBits: b.bits.cast(),
    };
    size
}

pub unsafe fn SaveDC(h: HDC) -> i32 {
    let Some(d) = dc(h) else { return 0 };
    d.saved.push(d.now);
    d.saved.len() as i32
}
pub unsafe fn RestoreDC(h: HDC, id: i32) -> i32 {
    let Some(d) = dc(h) else { return 0 };
    let index = if id < 0 {
        d.saved.len() as i32 + id
    } else {
        id - 1
    };
    if index < 0 || index as usize >= d.saved.len() {
        return 0;
    }
    d.now = d.saved[index as usize];
    d.saved.truncate(index as usize);
    1
}
pub unsafe fn IntersectClipRect(h: HDC, left: i32, top: i32, right: i32, bottom: i32) -> i32 {
    let Some(d) = dc(h) else { return 0 };
    let r = d.device(RECT {
        left,
        top,
        right,
        bottom,
    });
    d.now.clip = intersect(d.now.clip, r);
    1 + i32::from(!empty(d.now.clip))
}
pub unsafe fn SetViewportOrgEx(
    h: HDC,
    x: i32,
    y: i32,
    old: *mut super::sys::Foundation::POINT,
) -> i32 {
    let Some(d) = dc(h) else { return 0 };
    if let Some(old) = old.as_mut() {
        (old.x, old.y) = d.now.origin;
    }
    d.now.origin = (x, y);
    1
}
pub unsafe fn RectVisible(h: HDC, r: *const RECT) -> i32 {
    dc(h).map_or(0, |d| {
        i32::from(!empty(intersect(d.now.clip, d.device(*r))))
    })
}
#[cfg(test)]
pub unsafe fn GetClipBox(h: HDC, out: *mut RECT) -> i32 {
    let Some(d) = dc(h) else { return 0 };
    let (c, (x, y)) = (d.now.clip, d.now.origin);
    *out = RECT {
        left: c.left - x,
        top: c.top - y,
        right: c.right - x,
        bottom: c.bottom - y,
    };
    2
}
#[cfg(test)]
pub unsafe fn GetPixel(h: HDC, x: i32, y: i32) -> COLORREF {
    let Some(d) = dc(h) else { return CLR_INVALID };
    let (x, y) = (x + d.now.origin.0, y + d.now.origin.1);
    let c = d.now.clip;
    match d.target() {
        Some(b) if x >= c.left && x < c.right && y >= c.top && y < c.bottom => {
            let p = *b.bits.add((y * b.w + x) as usize);
            (p & 255) << 16 | p & 0xff00 | (p >> 16) & 255
        }
        _ => CLR_INVALID,
    }
}
pub unsafe fn GdiFlush() -> i32 {
    1
}
pub unsafe fn SetDCBrushColor(h: HDC, color: COLORREF) -> COLORREF {
    dc(h).map_or(CLR_INVALID, |d| std::mem::replace(&mut d.now.brush, color))
}
pub unsafe fn SetTextColor(h: HDC, color: COLORREF) -> COLORREF {
    dc(h).map_or(CLR_INVALID, |d| std::mem::replace(&mut d.now.text, color))
}
pub unsafe fn GetStockObject(_: i32) -> HBRUSH {
    stock()
}

unsafe fn row<'a>(b: &Bitmap, x: i32, y: i32, n: i32) -> &'a mut [u32] {
    std::slice::from_raw_parts_mut(
        b.bits.add(y as usize * b.w as usize + x as usize),
        n as usize,
    )
}
/// Remplit avec la couleur du pinceau. Comme GDI, l'octet alpha reste à zéro.
pub unsafe fn FillRect(h: HDC, r: *const RECT, _: HBRUSH) -> i32 {
    let Some(d) = dc(h) else { return 0 };
    let r = intersect(d.now.clip, d.device(*r));
    let c = d.now.brush;
    let c = (c & 255) << 16 | c & 0xff00 | (c >> 16) & 255;
    let Some(b) = d.target().filter(|_| !empty(r)) else {
        return 0;
    };
    for y in r.top..r.bottom {
        row(b, r.left, y, r.right - r.left).fill(c);
    }
    1
}

#[inline(always)]
fn scaled(p: u32, by: u32) -> u32 {
    let rb = (p & 0xff00ff) * by + 0x800080;
    let ag = ((p >> 8) & 0xff00ff) * by + 0x800080;
    ((rb + ((rb >> 8) & 0xff00ff)) >> 8) & 0xff00ff | (ag + ((ag >> 8) & 0xff00ff)) & 0xff00ff00
}
/// Source prémultipliée sur la destination, sur les quatre canaux.
#[inline(always)]
fn over(d: u32, s: u32) -> u32 {
    s.wrapping_add(scaled(d, 255 - (s >> 24)))
}
fn mix(a: u32, b: u32, t: u32) -> u32 {
    let part = |a: u32, b: u32| ((a * (256 - t) + b * t + 0x800080) >> 8) & 0xff00ff;
    part(a & 0xff00ff, b & 0xff00ff) | part((a >> 8) & 0xff00ff, (b >> 8) & 0xff00ff) << 8
}
// Position source d'un pixel agrandi ou réduit. Une bande d'un seul pixel est répétée.
fn sample(i: i32, n: i32, start: i32, len: i32) -> (usize, usize, u32) {
    if n == len {
        return ((start + i) as usize, (start + i) as usize, 0);
    }
    let pos =
        ((i as i64 * 2 + 1) * len as i64 * 128 / n as i64 - 128).clamp(0, (len as i64 - 1) * 256);
    let a = (pos / 256) as i32;
    (
        (start + a) as usize,
        (start + (a + 1).min(len - 1)) as usize,
        (pos % 256) as u32,
    )
}

#[allow(clippy::too_many_arguments)]
pub unsafe fn AlphaBlend(
    h: HDC,
    x: i32,
    y: i32,
    w: i32,
    height: i32,
    source: HDC,
    sx: i32,
    sy: i32,
    sw: i32,
    sh: i32,
    how: BLENDFUNCTION,
) -> i32 {
    let (Some(d), Some(s)) = (dc(h), dc(source)) else {
        return 0;
    };
    let (Some(to), Some(from)) = (d.target(), s.target()) else {
        return 0;
    };
    let (sx, sy) = (sx + s.now.origin.0, sy + s.now.origin.1);
    if sw < 1 || sh < 1 || sx < 0 || sy < 0 || sx + sw > from.w || sy + sh > from.h {
        return 0;
    }
    let full = d.device(RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + height,
    });
    let r = intersect(d.now.clip, full);
    let opacity = how.SourceConstantAlpha as u32;
    if empty(r) || opacity == 0 {
        return 1;
    }
    let n = r.right - r.left;
    if sw == 1 && sh == 1 {
        let p = scaled(*from.bits.add((sy * from.w + sx) as usize), opacity);
        for yy in r.top..r.bottom {
            let line = row(to, r.left, yy, n);
            if p >> 24 == 255 {
                line.fill(p);
            } else {
                line.iter_mut().for_each(|d| *d = over(*d, p));
            }
        }
        return 1;
    }
    let direct = sw == w && sh == height;
    let columns: Vec<_> = if direct {
        Vec::new()
    } else {
        (r.left - full.left..r.right - full.left)
            .map(|i| sample(i, w, sx, sw))
            .collect()
    };
    for yy in r.top..r.bottom {
        let line = row(to, r.left, yy, n);
        if direct {
            let src = row(from, sx + r.left - full.left, sy + yy - full.top, n);
            if opacity == 255 {
                for (d, &p) in line.iter_mut().zip(src.iter()) {
                    *d = over(*d, p);
                }
            } else {
                for (d, &p) in line.iter_mut().zip(src.iter()) {
                    *d = over(*d, scaled(p, opacity));
                }
            }
            continue;
        }
        let (y0, y1, t) = sample(yy - full.top, height, sy, sh);
        let (a, b) = (
            row(from, 0, y0 as i32, from.w),
            row(from, 0, y1 as i32, from.w),
        );
        for (d, &(x0, x1, u)) in line.iter_mut().zip(&columns) {
            let p = if u == 0 && t == 0 {
                a[x0]
            } else {
                mix(mix(a[x0], a[x1], u), mix(b[x0], b[x1], u), t)
            };
            *d = over(
                *d,
                if opacity == 255 {
                    p
                } else {
                    scaled(p, opacity)
                },
            );
        }
    }
    1
}

#[allow(clippy::too_many_arguments)]
pub unsafe fn BitBlt(
    h: HDC,
    x: i32,
    y: i32,
    w: i32,
    height: i32,
    source: HDC,
    sx: i32,
    sy: i32,
    op: u32,
) -> i32 {
    StretchBlt(h, x, y, w, height, source, sx, sy, w, height, op)
}
/// Copie des 32 bits, alpha compris.
#[allow(clippy::too_many_arguments)]
pub unsafe fn StretchBlt(
    h: HDC,
    x: i32,
    y: i32,
    w: i32,
    height: i32,
    source: HDC,
    sx: i32,
    sy: i32,
    sw: i32,
    sh: i32,
    _: u32,
) -> i32 {
    let (Some(d), Some(s)) = (dc(h), dc(source)) else {
        return 0;
    };
    let (Some(to), Some(from)) = (d.target(), s.target()) else {
        return 0;
    };
    if w < 1 || height < 1 || sw < 1 || sh < 1 {
        return 1;
    }
    let (sx, sy) = (sx + s.now.origin.0, sy + s.now.origin.1);
    let full = d.device(RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + height,
    });
    let r = intersect(d.now.clip, full);
    for yy in r.top..r.bottom {
        let from_y = sy + ((yy - full.top) as i64 * sh as i64 / height as i64) as i32;
        if !(0..from.h).contains(&from_y) {
            continue;
        }
        if sw == w {
            let left = r.left.max(full.left - sx);
            let right = r.right.min(full.left - sx + from.w);
            if left < right {
                std::ptr::copy(
                    from.bits
                        .add(from_y as usize * from.w as usize + (sx + left - full.left) as usize),
                    to.bits.add(yy as usize * to.w as usize + left as usize),
                    (right - left) as usize,
                );
            }
            continue;
        }
        for xx in r.left..r.right {
            let from_x = sx + ((xx - full.left) as i64 * sw as i64 / w as i64) as i32;
            if (0..from.w).contains(&from_x) {
                *to.bits.add(yy as usize * to.w as usize + xx as usize) = *from
                    .bits
                    .add(from_y as usize * from.w as usize + from_x as usize);
            }
        }
    }
    1
}
