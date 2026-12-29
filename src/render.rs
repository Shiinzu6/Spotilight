//! Compositing prémultiplié en pixels physiques. Le clip appartient à l'appelant.
use crate::art::Art;
use crate::platform::sys::{Foundation::RECT, Graphics::Gdi::*};
use std::{cell::RefCell, collections::VecDeque, ptr::null_mut};
thread_local! {
    pub static RESIZING:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
}

// Un écran 6K dépasse la limite prévue pour les écrans Windows.
const MAX_PIXELS: i64 = if cfg!(target_os = "macos") {
    33_554_432
} else {
    16_777_216
};
pub(crate) struct Surface {
    pub(crate) bits: *mut u32,
    pub(crate) dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    pub(crate) w: i32,
    pub(crate) h: i32,
}

impl Surface {
    pub(crate) fn new(w: i32, h: i32, paint: impl FnOnce(&mut [u32])) -> Option<Self> {
        if w < 1 || h < 1 || w as i64 * h as i64 > MAX_PIXELS {
            return None;
        }
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = w;
        info.bmiHeader.biHeight = -h;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return None;
            }
            let mut data = null_mut();
            let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut data, null_mut(), 0);
            if bmp.is_null() || data.is_null() {
                if !bmp.is_null() {
                    DeleteObject(bmp);
                }
                DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, bmp);
            let image = Self {
                dc,
                bmp,
                old,
                w,
                h,
                bits: data.cast(),
            };
            paint(std::slice::from_raw_parts_mut(
                data.cast::<u32>(),
                (w * h) as usize,
            ));
            Some(image)
        }
    }

    fn draw(&self, dc: HDC, dst: RECT, src: RECT) {
        self.blend(dc, dst, src, 255);
    }

    fn blend(&self, dc: HDC, dst: RECT, src: RECT, opacity: u8) {
        if dst.right <= dst.left || dst.bottom <= dst.top {
            return;
        }
        unsafe {
            AlphaBlend(
                dc,
                dst.left,
                dst.top,
                dst.right - dst.left,
                dst.bottom - dst.top,
                self.dc,
                src.left,
                src.top,
                src.right - src.left,
                src.bottom - src.top,
                BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: opacity,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                },
            );
        }
    }

    pub(crate) fn place(&self, dc: HDC, dst: RECT) {
        self.draw(dc, dst, rect(0, 0, self.w, self.h))
    }

    pub(crate) fn place_faded(&self, dc: HDC, dst: RECT, opacity: u8) {
        self.blend(dc, dst, rect(0, 0, self.w, self.h), opacity);
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}

/// Fondu entre ce qui est déjà dessiné dans `b` et ce que `paint` y ajoute.
pub(crate) fn faded(dc: HDC, b: RECT, opacity: u32, paint: impl FnOnce()) {
    let (w, h) = (b.right - b.left, b.bottom - b.top);
    let copy = || {
        Surface::new(w, h, |p| p.fill(0)).filter(|s| unsafe {
            BitBlt(s.dc, 0, 0, w, h, dc, b.left, b.top, SRCCOPY) != 0 && GdiFlush() != 0
        })
    };
    let before = copy();
    paint();
    let (Some(before), Some(after)) = (before, copy()) else {
        return;
    };
    unsafe {
        let n = (w * h) as usize;
        let old = std::slice::from_raw_parts(before.bits, n);
        for (new, &old) in std::slice::from_raw_parts_mut(after.bits, n)
            .iter_mut()
            .zip(old)
        {
            if *new != old {
                let channel = |shift: u32| {
                    let (a, b) = ((old >> shift) & 255, (*new >> shift) & 255);
                    ((a * (255 - opacity) + b * opacity + 127) / 255) << shift
                };
                *new = channel(24) | channel(16) | channel(8) | channel(0);
            }
        }
        BitBlt(dc, b.left, b.top, w, h, after.dc, 0, 0, SRCCOPY);
    }
}

fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

pub(crate) fn rgba(rgb: u32, alpha: u32) -> u32 {
    let c = |shift: u32| (((rgb >> shift) & 255) * alpha + 127) / 255;
    alpha << 24 | c(16) << 16 | c(8) << 8 | c(0)
}

// Limites communes aux formes, vignettes et icônes du thread de la fenêtre.
// 4 Mio de pixels, et 128 objets au maximum même pour les petites icônes.
const CACHE_PIXELS: i32 = 1024 * 1024;
const CACHE_ENTRIES: usize = 128;
#[derive(Clone, Copy, PartialEq, Eq)]
enum Key {
    Flat(u32),
    Rim(i32),
    Glyph(usize, i32, u32),
    Circle(i32, u32),
    Picture(u64, i32),
}
thread_local! {
    static CACHE:RefCell<VecDeque<(Key,Surface)>> = const { RefCell::new(VecDeque::new()) };
}
fn cached(key: Key, w: i32, h: i32, paint: impl FnOnce(&mut [u32]), draw: impl FnOnce(&Surface)) {
    CACHE.with(|store| {
        let mut cache = store.borrow_mut();
        if let Some(i) = cache
            .iter()
            .position(|(id, s)| id == &key && s.w == w && s.h == h)
        {
            if let Some(pair) = cache.remove(i) {
                cache.push_front(pair);
            }
        } else if let Some(image) = Surface::new(w, h, paint) {
            if w * h > CACHE_PIXELS / 4 {
                draw(&image);
                return;
            }
            let mut used = cache.iter().map(|(_, s)| s.w * s.h).sum::<i32>();
            while used + w * h > CACHE_PIXELS || cache.len() >= CACHE_ENTRIES {
                if let Some((_, s)) = cache.pop_back() {
                    used -= s.w * s.h;
                } else {
                    break;
                }
            }
            cache.push_front((key, image));
        } else {
            return;
        }
        draw(&cache[0].1);
    });
}

// x et y partent du coin extérieur. Seuls les pixels traversés par le contour
// nécessitent un calcul de couverture sur 64 sous-pixels.
pub(crate) fn coverage(x: i32, y: i32, r: i32) -> u32 {
    if r <= 0 || x >= r || y >= r {
        return 255;
    }
    let (a, b) = (r - x, r - y);
    if a * a + b * b <= r * r {
        return 255;
    }
    if (a - 1) * (a - 1) + (b - 1) * (b - 1) >= r * r {
        return 0;
    }
    let mut count = 0;
    for j in 0..8 {
        let dy = b * 16 - 1 - j * 2;
        for i in 0..8 {
            let dx = a * 16 - 1 - i * 2;
            count += u32::from(dx * dx + dy * dy <= 256 * r * r);
        }
    }
    (count * 255 + 32) / 64
}

fn solid(dc: HDC, r: RECT, c: u32) {
    if r.left >= r.right || r.top >= r.bottom {
        return;
    }
    if c >> 24 != 0 {
        cached(
            Key::Flat(c),
            1,
            1,
            |p| p[0] = rgba(c, c >> 24),
            |s| s.place(dc, r),
        );
        return;
    }
    unsafe {
        let color = (c & 255) << 16 | c & 0xff00 | (c >> 16) & 255;
        SetDCBrushColor(dc, color);
        FillRect(dc, &r, GetStockObject(DC_BRUSH));
    }
}

pub fn fill(dc: HDC, b: RECT, radius: i32, color: u32) {
    let (w, h) = (b.right - b.left, b.bottom - b.top);
    if w < 1 || h < 1 {
        return;
    }
    let color = if crate::glass::enabled() {
        // Keep the panel and native veil neutral. Tint controls more than large surfaces.
        let sheen = |alpha: u32, accent_alpha: u32| match crate::glass::pastel() {
            None => (alpha << 24) | 0xffffff,
            Some(rgb) => {
                let capsule = radius > 0 && radius * 2 >= h - 2 && h > 8;
                let boost = if capsule { accent_alpha - alpha } else { 8 };
                let opacity = alpha + (boost * crate::glass::strength() + 30) / 60;
                (opacity << 24) | rgb
            }
        };
        match color {
            0x010101 => {
                solid(dc, b, 0);
                return;
            }
            // Mac : la même teinte pour tous les panneaux.
            0x121212 if cfg!(target_os = "macos") => 0x38000000,
            // Les grands blocs restent neutres, le Pastel colore les commandes.
            0x202020 | 0x1f1f1f | 0x242424
                if cfg!(target_os = "macos") && radius * 2 < h - 2 && w.min(h) > 80 =>
            {
                0x16ffffff
            }
            0x121212 if b.left <= 32 && w > 48 => 0x34000000,
            0x121212 => 0x17161616,
            0x202020 | 0x1f1f1f | 0x242424 => sheen(24, 62),
            0x282828 | 0x292929 | 0x2a2a2a => sheen(33, 82),
            0x303030 | 0x353535 | 0x363636 | 0x373737 => sheen(43, 96),
            0x383838 | 0x393939 | 0x404040 | 0x414141 | 0x424242 | 0x444444 | 0x494949 => {
                sheen(54, 110)
            }
            0x080808 => 0x14000000,
            0x090909 => 0x0a000000,
            _ => color | 0xff000000,
        }
    } else {
        color
    };
    shape(dc, b, radius, color);
}

/// Rectangle arrondi d'une couleur ARGB exacte, sans passer par la palette du verre.
pub fn shape(dc: HDC, b: RECT, radius: i32, color: u32) {
    let (w, h) = (b.right - b.left, b.bottom - b.top);
    if w < 1 || h < 1 {
        return;
    }
    let r = radius.min(w / 2).min(h / 2).min(1024);
    if r < 1 {
        solid(dc, b, color);
        return;
    }
    let n = 2 * r;
    let (x, y) = (b.left, b.top);
    solid(dc, rect(x + r, y, w - n, h), color);
    solid(dc, rect(x, y + r, r, h - n), color);
    solid(dc, rect(b.right - r, y + r, r, h - n), color);
    cached(
        Key::Circle(r, color),
        n,
        n,
        |px| {
            for yy in 0..n {
                for xx in 0..n {
                    px[(yy * n + xx) as usize] = rgba(
                        color,
                        coverage(xx.min(n - 1 - xx), yy.min(n - 1 - yy), r)
                            * if color >> 24 == 0 { 255 } else { color >> 24 }
                            / 255,
                    );
                }
            }
        },
        |circle| {
            if n == w && n == h {
                circle.place(dc, b);
                return;
            }
            for (dy, sy) in [(y, 0), (b.bottom - r, r)] {
                for (dx, sx) in [(x, 0), (b.right - r, r)] {
                    circle.draw(dc, rect(dx, dy, r, r), rect(sx, sy, r, r));
                }
            }
        },
    );
}

/// Fond d'une popup sur le verre du Mac : le contenu couvert est remplacé par un
/// voile translucide, donc seul le flou natif de la fenêtre se voit au travers.
/// Une ombre douce et un liseré détachent la popup du contenu.
#[cfg(target_os = "macos")]
pub fn popup(dc: HDC, b: RECT, radius: i32, spread: i32, color: u32) {
    let (w, h) = (b.right - b.left + 2 * spread, b.bottom - b.top + 2 * spread);
    if w <= 2 * spread || h <= 2 * spread {
        return;
    }
    let area = rect(b.left - spread, b.top - spread, w, h);
    let Some(copy) = Surface::new(w, h, |p| p.fill(0)) else {
        return;
    };
    unsafe {
        BitBlt(copy.dc, 0, 0, w, h, dc, area.left, area.top, SRCCOPY);
        GdiFlush();
        let pixels = std::slice::from_raw_parts_mut(copy.bits, (w * h) as usize);
        let body = rgba(color, color >> 24);
        let scale = |p: u32, a: u32| {
            u32::from_ne_bytes(p.to_ne_bytes().map(|v| ((v as u32 * a + 127) / 255) as u8))
        };
        let (r, s) = (radius as f32, spread as f32);
        for (i, pixel) in pixels.iter_mut().enumerate() {
            let (x, y) = (i as i32 % w, i as i32 / w);
            let edge = (x - spread)
                .min(w - 1 - spread - x)
                .min(y - spread)
                .min(h - 1 - spread - y);
            if edge > radius {
                *pixel = body;
                continue;
            }
            // Distance signée au bord arrondi, négative à l'intérieur.
            let (px, py) = (x as f32 + 0.5 - s, y as f32 + 0.5 - s);
            let (pw, ph) = (w as f32 - 2. * s, h as f32 - 2. * s);
            let (dx, dy) = (r - px.min(pw - px), r - py.min(ph - py));
            let d = dx.max(0.).hypot(dy.max(0.)) + dx.max(dy).min(0.) - r;
            let cover = ((0.5 - d).clamp(0., 1.) * 255.).round() as u32;
            let shade = (72. * (1. - d.max(0.) / s).clamp(0., 1.).powi(2)).round() as u32;
            let rim = (30. * (1. - (d + 1.).abs()).clamp(0., 1.)).round() as u32;
            let under = scale(*pixel, 255 - shade) + (shade << 24);
            let lit = scale(body, 255 - rim) + rgba(0xffffff, rim);
            *pixel = scale(under, 255 - cover) + scale(lit, cover);
        }
        BitBlt(dc, area.left, area.top, w, h, copy.dc, 0, 0, SRCCOPY);
    }
}

// The glass framebuffer is a top-down BGRA DIB. Clip all four premultiplied
// channels together so the window backdrop remains visible outside the arc.
pub fn glass_corners(dc: HDC, b: RECT, r: i32) {
    if r < 1 || b.left < 0 || b.top < 0 || b.right - b.left < 2 * r || b.bottom - b.top < 2 * r {
        return;
    }
    unsafe {
        let mut dib = DIBSECTION::default();
        let len = size_of::<DIBSECTION>() as i32;
        if GetObjectW(
            GetCurrentObject(dc, OBJ_BITMAP as u32),
            len,
            (&mut dib as *mut DIBSECTION).cast(),
        ) != len
        {
            return;
        }
        let bm = dib.dsBm;
        if bm.bmBits.is_null()
            || bm.bmBitsPixel != 32
            || bm.bmWidth < b.right
            || bm.bmHeight < b.bottom
            || bm.bmWidthBytes < 4 * b.right
        {
            return;
        }
        GdiFlush();
        for dy in 0..r {
            for dx in 0..r {
                let a = coverage(dx, dy, r);
                if a == 255 {
                    continue;
                }
                for y in [b.top + dy, b.bottom - 1 - dy] {
                    for x in [b.left + dx, b.right - 1 - dx] {
                        let offset = y as usize * bm.bmWidthBytes as usize + x as usize * 4;
                        let px = bm.bmBits.cast::<[u8; 4]>().byte_add(offset);
                        *px = (*px).map(|v| ((v as u32 * a + 127) / 255) as u8);
                    }
                }
            }
        }
    }
}
pub fn rim(dc: HDC, b: RECT, r: i32) {
    let w = b.right - b.left;
    let h = b.bottom - b.top;
    if r < 1 || w < 2 * r || h < 2 * r {
        return;
    }
    for y in [b.top, b.bottom - 1] {
        solid(dc, rect(b.left + r, y, w - 2 * r, 1), 0x20ffffff);
    }
    for x in [b.left, b.right - 1] {
        solid(dc, rect(x, b.top + r, 1, h - 2 * r), 0x20ffffff);
    }
    let n = 2 * r;
    cached(
        Key::Rim(r),
        n,
        n,
        |px| {
            for y in 0..n {
                for x in 0..n {
                    let (dx, dy) = (x.min(n - 1 - x), y.min(n - 1 - y));
                    let inside = if dx == 0 || dy == 0 {
                        0
                    } else {
                        coverage(dx - 1, dy - 1, r - 1)
                    };
                    px[(y * n + x) as usize] = rgba(
                        0xffffff,
                        coverage(dx, dy, r).saturating_sub(inside) * 32 / 255,
                    );
                }
            }
        },
        |s| {
            for (dy, sy) in [(b.top, 0), (b.bottom - r, r)] {
                for (dx, sx) in [(b.left, 0), (b.right - r, r)] {
                    s.draw(dc, rect(dx, dy, r, r), rect(sx, sy, r, r));
                }
            }
        },
    );
}
const MASK: usize = 96;

// Intégration exacte de la surface couverte par le pixel de destination.
// Les poids restent entiers, même à 125 % et à 150 %.
pub(crate) fn area<const C: usize>(
    src: usize,
    w: usize,
    h: usize,
    read: impl Fn(usize) -> [u32; C],
    mut write: impl FnMut(usize, usize, [u32; C]),
) {
    let den = (src * src) as u32;
    for y in 0..h {
        let (y0, y1) = (y * src, (y + 1) * src);
        for x in 0..w {
            let (x0, x1) = (x * src, (x + 1) * src);
            let mut sums = [0u32; C];
            for j in y0 / h..y1.div_ceil(h) {
                let dy = y1.min((j + 1) * h) - y0.max(j * h);
                for i in x0 / w..x1.div_ceil(w) {
                    let dx = x1.min((i + 1) * w) - x0.max(i * w);
                    let color = read(j * src + i);
                    for k in 0..C {
                        sums[k] += color[k] * (dx * dy) as u32;
                    }
                }
            }
            write(x, y, sums.map(|sum| (sum + den / 2) / den));
        }
    }
}

fn resize_mask(mask: &[u8], n: usize, c: u32, pixels: &mut [u32]) {
    area(
        MASK,
        n,
        n,
        |i| [mask[i] as u32],
        |x, y, [a]| pixels[y * n + x] = rgba(c, a),
    );
}

pub fn glyph(dc: HDC, x: i32, y: i32, id: usize, n: i32, logical: i32, color: u32) {
    if !(1..=1024).contains(&n) {
        return;
    }
    let Some((index, source)) = crate::icons::mask(id, logical) else {
        return;
    };
    cached(
        Key::Glyph(index, n, color),
        n,
        n,
        |pixels| resize_mask(source, n as usize, color, pixels),
        |g| g.place(dc, rect(x - n / 2, y - n / 2, n, n)),
    );
}

pub fn scrollbar(dc: HDC, b: RECT, alpha: u32) {
    let (w, h) = (b.right - b.left, b.bottom - b.top);
    if w < 1 || h < 1 {
        return;
    }
    let thumb = crate::glass::pastel().unwrap_or(0xffffff);
    if let Some(strip) = Surface::new(w, h, |pixels| {
        for (i, p) in pixels.iter_mut().enumerate() {
            let x = i as i32 % w;
            let y = i as i32 / w;
            let a = coverage(x.min(w - x - 1), y.min(h - y - 1), w / 2) * alpha / 255;
            *p = rgba(thumb, a);
        }
    }) {
        strip.place(dc, b);
    }
}

fn ramp(a: u32, b: u32, y: i32, h: i32) -> u32 {
    let den = (h - 1).max(1) as u32;
    let t = y as u32;
    let ch =
        |shift: u32| (((a >> shift) & 255) * (den - t) + ((b >> shift) & 255) * t + den / 2) / den;
    ch(24) << 24 | ch(16) << 16 | ch(8) << 8 | ch(0)
}

pub fn overlay(dc: HDC, b: RECT, top_argb: u32, bottom_argb: u32) {
    let h = b.bottom - b.top;
    if let Some(strip) = Surface::new(1, h, |px| {
        for (i, p) in px.iter_mut().enumerate() {
            let color = ramp(top_argb, bottom_argb, i as i32, h);
            *p = rgba(color, color >> 24);
        }
    }) {
        strip.place(dc, b);
    }
}

pub fn gradient(dc: HDC, b: RECT, radius: i32, top: u32, bottom: u32) {
    let (h, w) = (b.bottom - b.top, b.right - b.left);
    if h < 1 || w < 1 {
        return;
    }
    let r = radius.clamp(0, 1024).min(h).min(w / 2);
    if r == 0 {
        overlay(dc, b, 0xff000000 | top, 0xff000000 | bottom);
        return;
    }
    if let Some(strip) = Surface::new(r * 2 + 1, h, |px| {
        for y in 0..h {
            let color = ramp(top, bottom, y, h);
            for x in 0..=2 * r {
                px[(y * (r * 2 + 1) + x) as usize] = rgba(color, coverage(x.min(r * 2 - x), y, r));
            }
        }
    }) {
        strip.draw(dc, rect(b.left, b.top, r, h), rect(0, 0, r, h));
        strip.draw(dc, rect(b.left + r, b.top, w - r * 2, h), rect(r, 0, 1, h));
        strip.draw(dc, rect(b.right - r, b.top, r, h), rect(r + 1, 0, r, h));
    }
}

// Interpolation bilinéaire centrée sur le pixel lors d'un agrandissement.
fn axis(i: i32, n: i32, src: i32) -> (usize, usize, u32) {
    let pos =
        (((i as i64 * 2 + 1) * src as i64 * 128 / n as i64) - 128).clamp(0, (src as i64 - 1) * 256);
    let a = (pos / 256) as usize;
    (a, (a + 1).min(src as usize - 1), (pos % 256) as u32)
}
fn mix(a: u32, b: u32, t: u32) -> u32 {
    let c = |mask: u32, round: u32| (((a & mask) * (256 - t) + (b & mask) * t + round) >> 8) & mask;
    c(0xff00ff, 0x800080) | c(0xff00, 0x8000)
}

// Une seule découpe centrée, sans reconstruire les côtés hors champ.
pub fn portrait(dc: HDC, dst: RECT, art: &Art) {
    thread_local! {static LAST:std::cell::RefCell<Option<(u64,Surface)>>=const{std::cell::RefCell::new(None)};}
    let (dw, dh) = (dst.right - dst.left, dst.bottom - dst.top);
    if dw < 1
        || dh < 1
        || !(1..=4096).contains(&art.size)
        || art.pixels.len() < (art.size * art.size) as usize
    {
        return;
    }
    let divisor = dw.max(dh).max(1440);
    let (w, h) = ((dw * 1440 / divisor).max(1), (dh * 1440 / divisor).max(1));
    LAST.with_borrow_mut(|cache| {
        if cache.as_ref().is_none_or(|(id, img)| {
            *id != art.generation || ((img.w, img.h) != (w, h) && !RESIZING.get())
        }) {
            let side = w.max(h);
            let image = Surface::new(w, h, |pixels| {
                let xs: Vec<_> = (0..w)
                    .map(|x| axis(x + (side - w) / 2, side, art.size))
                    .collect();
                for y in 0..h {
                    let (y0, y1, t) = axis(y + (side - h) / 2, side, art.size);
                    let shade = (0.72 * (1. - y as f32 / (h as f32 * 0.21)).max(0.)
                        + 0.94 * (1. - (h - 1 - y) as f32 / (h as f32 * 0.33)).max(0.))
                        * 256.;
                    for (x, &(x0, x1, u)) in xs.iter().enumerate() {
                        let row = |i: usize| {
                            mix(
                                art.pixels[i * art.size as usize + x0],
                                art.pixels[i * art.size as usize + x1],
                                u,
                            )
                        };
                        pixels[y as usize * w as usize + x] =
                            0xff000000 | mix(mix(row(y0), row(y1), t), 0, shade.min(256.) as u32);
                    }
                }
            });
            *cache = image.map(|img| (art.generation, img));
        }
        if let Some((_, img)) = cache {
            img.place(dc, dst);
        }
    });
}
#[test]
fn portrait_centres_cover_and_shades_edges() {
    let frame = Surface::new(300, 600, |p| p.fill(0)).unwrap();
    let art = Art::new(
        100,
        (0..10000)
            .map(|i| {
                if (25..75).contains(&(i % 100)) {
                    0xffffff
                } else {
                    0
                }
            })
            .collect(),
    );
    portrait(
        frame.dc,
        RECT {
            left: 0,
            top: 0,
            right: 300,
            bottom: 600,
        },
        &art,
    );
    unsafe {
        GdiFlush();
        assert_eq!(*frame.bits.add(300 * 300 + 12), 0xffffffff);
        assert!(*frame.bits.add(150) & 255 < 95);
        assert!(*frame.bits.add(599 * 300 + 150) & 255 < 35);
    }
}
pub fn picture(dc: HDC, b: RECT, radius: i32, art: &Art) {
    let (w, h) = (b.right - b.left, b.bottom - b.top);
    if w < 1
        || h < 1
        || !(1..=4096).contains(&art.size)
        || art.pixels.len() < (art.size * art.size) as usize
    {
        return;
    }
    // Garder les mêmes vignettes en mémoire pendant le glissement.
    // Le relâchement redessine directement à la résolution finale.
    let (w, h) = if RESIZING.get() && radius > 0 && w > 70 {
        let n = if w < 192 {
            144
        } else if w < 300 {
            240
        } else {
            360
        };
        (n, n)
    } else {
        (w, h)
    };
    let r = radius.clamp(0, 1024).min(w / 2).min(h / 2);
    let src = art.size as usize;
    if unsafe { RectVisible(dc, &b) } == 0 {
        return;
    }
    cached(
        Key::Picture(art.generation, r),
        w,
        h,
        |px| {
            let mut write = |x: usize, y: usize, rgb: u32| {
                let (xx, yy) = (x as i32, y as i32);
                let alpha = coverage(xx.min(w - 1 - xx), yy.min(h - 1 - yy), r);
                px[y * w as usize + x] = rgba(rgb, alpha);
            };
            if w < art.size && h < art.size {
                area(
                    src,
                    w as usize,
                    h as usize,
                    |i| {
                        let p = art.pixels[i];
                        [(p >> 16) & 255, (p >> 8) & 255, p & 255]
                    },
                    |x, y, [r, g, b]| write(x, y, r << 16 | g << 8 | b),
                );
                return;
            }
            let xs: Vec<_> = (0..w).map(|x| axis(x, w, art.size)).collect();
            for y in 0..h {
                let (y0, y1, t) = axis(y, h, art.size);
                for (x, &(x0, x1, s)) in xs.iter().enumerate() {
                    let row = |i: usize| mix(art.pixels[i * src + x0], art.pixels[i * src + x1], s);
                    let rgb = mix(row(y0), row(y1), t);
                    write(x, y as usize, rgb);
                }
            }
        },
        |image| image.place(dc, b),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_keep_density_at_fractional_scales() {
        let mask = [187; MASK * MASK];
        for n in [12, 16, 20, 24, 28, 32, 55, 72, 100, 144] {
            let mut px = vec![0; n * n];
            resize_mask(&mask, n, 0xffffff, &mut px);
            assert!(px.iter().all(|&p| p == 0xbbbb_bbbb));
        }
    }

    #[test]
    fn no_stray_pixels_around_the_close_icon() {
        let (_, mask) = crate::icons::mask(crate::icons::CLOSE, 16).unwrap();
        assert!(mask[..MASK * 6].iter().all(|&a| a == 0));
        assert!(mask[(MASK - 6) * MASK..].iter().all(|&a| a == 0));
        assert_eq!(mask[(MASK / 2) * (MASK + 1)], 255);
    }

    #[test]
    fn resize_and_replace_covers_with_bounded_cache() {
        let target = Surface::new(220, 220, |p| p.fill(0)).unwrap();
        let red = Art::new(8, vec![0xff0000; 64]);
        let blue = Art::new(8, vec![0x0000ff; 64]);
        let pixel = |x, y| unsafe { GetPixel(target.dc, x, y) };
        for n in 64..=220 {
            picture(target.dc, rect(0, 0, n, n), 4, &red);
            assert_eq!(pixel(n - 1, n / 2), 0x0000ff);
        }
        picture(target.dc, rect(0, 0, 220, 220), 4, &blue);
        assert_eq!(pixel(110, 110), 0xff0000);
        assert_eq!(pixel(0, 0), 0);
        picture(target.dc, rect(0, 0, 220, 220), 0, &blue);
        assert_eq!(pixel(0, 0), 0xff0000);
        CACHE.with(|store| {
            let cache = store.borrow();
            assert!(cache.len() <= CACHE_ENTRIES);
            assert!(
                cache
                    .iter()
                    .map(|(_, image)| image.w * image.h)
                    .sum::<i32>()
                    <= CACHE_PIXELS
            );
        });
    }

    #[test]
    fn glass_panel_keeps_the_backdrop_at_all_four_corners() {
        for radius in [8, 10, 12, 16] {
            let frame = Surface::new(72, 64, |p| p.fill(0xffffffff)).unwrap();
            glass_corners(frame.dc, rect(5, 3, 60, 48), radius);
            let at = |x: usize, y: usize| unsafe { *frame.bits.add(y * 72 + x) };
            for x in [5, 64] {
                for y in [3, 50] {
                    assert_eq!(at(x, y), 0);
                }
            }
            assert_eq!(at(4, 3), 0xffffffff);
            assert_eq!(at(35, 3), 0xffffffff);
            for y in 0..radius as usize {
                for x in 0..radius as usize {
                    assert_eq!(
                        at(5 + x, 3 + y),
                        coverage(x as i32, y as i32, radius) * 0x01010101
                    );
                }
            }
        }
    }
    #[test]
    fn rounded_edges_blend_symmetrically() {
        let target = Surface::new(32, 32, |p| p.fill(0)).unwrap();
        let pixel = |x, y| unsafe { GetPixel(target.dc, x, y) };
        fill(target.dc, rect(0, 0, 32, 32), 16, 0xffffff);
        assert_eq!(pixel(0, 0), 0);
        assert_eq!(pixel(15, 15), 0xffffff);
        assert!((1..0xffffff).contains(&pixel(11, 0)));
        for i in 0..16 {
            assert_eq!(pixel(i, 0), pixel(31 - i, 31));
        }
    }

    #[test]
    fn downsample_and_paint_inside_the_parent_clip() {
        let target = Surface::new(24, 24, |p| p.fill(0)).unwrap();
        let dc = target.dc;
        let b = rect(0, 0, 24, 24);
        let checker = Art::new(
            96,
            (0..96 * 96)
                .map(|i| if (i + i / 96) % 2 == 0 { 0xffffff } else { 0 })
                .collect(),
        );
        let saved = unsafe { SaveDC(dc) };
        unsafe {
            IntersectClipRect(dc, 0, 0, 12, 24);
        }
        fill(dc, b, 6, 0xff0000);
        gradient(dc, b, 5, 0xff0000, 0x00ff00);
        overlay(dc, b, 0x80000000, 0x80ffffff);
        glyph(dc, 12, 12, 0, 20, 16, 0xffffff);
        picture(dc, b, 4, &checker);
        assert_eq!(unsafe { GetPixel(dc, 8, 12) }, 0x808080);
        let mut clip = RECT::default();
        unsafe {
            GetClipBox(dc, &mut clip);
        }
        assert_eq!(clip.right, 12);
        unsafe {
            RestoreDC(dc, saved);
        }
        assert_eq!(unsafe { GetPixel(dc, 18, 12) }, 0);
    }
}
