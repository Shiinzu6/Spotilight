//! Texte lissé en niveaux de gris, sans dépendre de l'ordre des sous-pixels du moniteur.
use crate::platform::sys::{Foundation::RECT, Graphics::Gdi::*};
use crate::{render::Surface, ui::wide};
use std::{cell::RefCell, collections::VecDeque};

#[derive(PartialEq, Eq, Clone, Copy)]
struct Key {
    w: i32,
    h: i32,
    size: i32,
    weight: (i32, u32),
    align: u32,
    color: u32,
}
struct Line {
    key: Key,
    value: String,
    bitmap: Surface,
    natural: Option<i32>,
}
/// Texte demandé, réglages, puis texte abrégé et sa largeur.
type Fitted = (String, (i32, i32, (i32, u32)), String, i32);
thread_local! {static LINES:RefCell<VecDeque<Line>>=const{RefCell::new(VecDeque::new())};}
thread_local! {static FITTED:RefCell<Option<Fitted>>=const{RefCell::new(None)};}
const PIXELS: i32 = 1024 * 1024;
pub fn clear() {
    LINES.with(|c| c.borrow_mut().clear());
    FITTED.take();
}
fn oversampling(size: i32) -> i32 {
    if size < 28 {
        3
    } else {
        2
    }
}
impl Key {
    fn rasterize(&self, value: &str) -> Option<(Surface, Option<i32>)> {
        let Self {
            w,
            h,
            size,
            weight,
            align,
            color,
        } = *self;
        let scale = oversampling(size);
        let sw = w * scale;
        let sh = h * scale;
        let mut bits = std::ptr::null();
        let mask = Surface::new(sw, sh, |data| {
            data.fill(0);
            bits = data.as_ptr();
        })?;
        let (name, weight) = crate::fonts::face(weight.0, weight.1);
        let face = wide(name);
        let text = wide(value);
        let mut natural = None;
        let mut bounds = RECT {
            left: 0,
            top: 0,
            right: sw,
            bottom: sh,
        };
        unsafe {
            let f = CreateFontW(
                -size * scale,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                ANTIALIASED_QUALITY as u32,
                0,
                face.as_ptr(),
            );
            if f.is_null() {
                return None;
            }
            let old = SelectObject(mask.dc, f);
            let editing = align == DT_EDITCONTROL;
            if align == DT_LEFT || editing {
                let mut extent = crate::platform::sys::Foundation::SIZE::default();
                if GetTextExtentPoint32W(mask.dc, text.as_ptr(), text.len() as i32 - 1, &mut extent)
                    != 0
                {
                    if extent.cx + 2 * scale <= sw {
                        natural = Some((extent.cx + scale - 1) / scale + 2);
                    } else if editing {
                        // Le masque coupe le début de la ligne, sans tronquer une paire UTF-16.
                        bounds.left = sw - extent.cx - 2 * scale;
                    }
                }
            }
            SetBkMode(mask.dc, TRANSPARENT as i32);
            SetTextColor(mask.dc, 0xffffff);
            DrawTextW(
                mask.dc,
                text.as_ptr(),
                -1,
                &mut bounds,
                DT_SINGLELINE
                    | DT_VCENTER
                    | DT_NOPREFIX
                    | if editing {
                        DT_NOCLIP
                    } else {
                        DT_END_ELLIPSIS | align
                    },
            );
            SelectObject(mask.dc, old);
            DeleteObject(f);
            GdiFlush();
        }
        // Le DIB reste détenu par mask jusqu'à la fin du rééchantillonnage.
        let src = unsafe { std::slice::from_raw_parts(bits, (sw * sh) as usize) };
        let w = natural.unwrap_or(w);
        let result = Surface::new(w, h, |pixels| {
            let denom = (scale * scale) as u32;
            for (y, row) in pixels.chunks_exact_mut(w as usize).enumerate() {
                for (x, pixel) in row.iter_mut().enumerate() {
                    let mut sum = 0;
                    for dy in 0..scale as usize {
                        let start = (y * scale as usize + dy) * sw as usize + x * scale as usize;
                        for b in &src[start..start + scale as usize] {
                            sum += b & 255;
                        }
                    }
                    let a = (sum + denom / 2) / denom;
                    let a = if size < 21 && weight <= 600 {
                        a
                    } else {
                        a + (a * (255 - a) + 512) / 1024
                    };
                    let channel = |shift: u32| (((color >> shift) & 255) * a + 127) / 255;
                    *pixel = (a << 24) | (channel(16) << 16) | (channel(8) << 8) | channel(0);
                }
            }
        })?;
        Some((result, natural))
    }
}
/// Largeur d'une ligne entière, en pixels de `dc`.
pub fn measure(dc: HDC, value: &str, size: i32, weight: (i32, u32)) -> i32 {
    let (name, weight) = crate::fonts::face(weight.0, weight.1);
    let (face, text) = (wide(name), wide(value));
    let mut extent = crate::platform::sys::Foundation::SIZE::default();
    unsafe {
        let f = CreateFontW(
            -size,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            ANTIALIASED_QUALITY as u32,
            0,
            face.as_ptr(),
        );
        if f.is_null() {
            return 0;
        }
        let old = SelectObject(dc, f);
        GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32 - 1, &mut extent);
        SelectObject(dc, old);
        DeleteObject(f);
    }
    extent.cx
}
/// Abrège `value` à `max` pixels et donne sa largeur réelle. Le dernier résultat est gardé :
/// le pied de page est redessiné à chaque image de l'onde. La mesure se fait à la taille du
/// tracé suréchantillonné, car la police du système change d'espacement avec la taille.
pub fn fit(dc: HDC, value: &str, max: i32, size: i32, weight: (i32, u32)) -> (String, i32) {
    let key = (max, size, weight);
    let scale = oversampling(size);
    let real = |text: &str| (measure(dc, text, size * scale, weight) + scale - 1) / scale;
    FITTED.with_borrow_mut(|last| {
        if let Some((v, k, text, width)) = last {
            if v == value && *k == key {
                return (text.clone(), *width);
            }
        }
        let mut text = value.to_owned();
        let mut width = real(&text);
        let mut kept: Vec<char> = value.chars().take(max.max(0) as usize).collect();
        while width > max && !kept.is_empty() {
            kept.pop();
            text = kept.iter().collect::<String>().trim_end().to_owned();
            text.push('…');
            width = real(&text);
        }
        *last = Some((value.to_owned(), key, text.clone(), width));
        (text, width)
    })
}
/// Renvoie la largeur peinte en pixels physiques, pour placer le curseur de saisie.
pub fn paint(
    dc: HDC,
    r: RECT,
    value: &str,
    size: i32,
    weight: (i32, u32),
    color: u32,
    align: u32,
) -> i32 {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let w = if align == DT_LEFT && w >= 120 && crate::render::RESIZING.get() {
        w / 16 * 16
    } else {
        w
    };
    let key = Key {
        w,
        h,
        size,
        weight,
        color,
        align,
    };
    paint_line(dc, r, value, key, false, 255)
}

// Keep the fade out of the cache key. A scrolling line needs the same glyph
// bitmap at every position, even as its opacity changes at the viewport edge.
pub fn paint_faded(
    dc: HDC,
    r: RECT,
    value: &str,
    size: i32,
    weight: (i32, u32),
    color: u32,
    opacity: u8,
) {
    let key = Key {
        w: r.right - r.left,
        h: r.bottom - r.top,
        size,
        weight,
        color,
        align: DT_LEFT,
    };
    paint_line(dc, r, value, key, false, opacity);
}

pub fn edit_text(
    dc: HDC,
    r: RECT,
    value: &str,
    size: i32,
    font: (i32, u32),
    selected: bool,
) -> i32 {
    let key = Key {
        w: r.right - r.left,
        h: r.bottom - r.top,
        size,
        weight: font,
        color: 0xffffff,
        align: DT_EDITCONTROL,
    };
    paint_line(dc, r, value, key, selected, 255)
}

fn paint_line(dc: HDC, r: RECT, value: &str, mut key: Key, selected: bool, opacity: u8) -> i32 {
    let (w, h) = (key.w, key.h);
    if value.is_empty() || w <= 0 || h <= 0 || unsafe { RectVisible(dc, &r) } == 0 {
        return 0;
    }
    let size = key.size;
    let place = |bitmap: &Surface, width| {
        let dst = RECT {
            right: r.left + width,
            ..r
        };
        if selected {
            // Le fond suit la largeur mesurée du texte, y compris si son début est masqué.
            let pad = (h - size * 3 / 2).max(0) / 2;
            crate::render::fill(
                dc,
                RECT {
                    top: r.top + pad,
                    bottom: r.bottom - pad,
                    ..dst
                },
                0,
                0x1961b9,
            );
        }
        bitmap.place_faded(dc, dst, opacity);
    };
    LINES.with(|cache| {
        let mut lines = cache.borrow_mut();
        if let Some(i) = lines.iter().position(|v| {
            (v.key.w == w || v.natural.is_some_and(|n| n <= w))
                && v.key == Key { w: v.key.w, ..key }
                && v.value == value
        }) {
            let hit = lines.remove(i).unwrap();
            let width = hit.key.w;
            place(&hit.bitmap, width);
            lines.push_front(hit);
            return width;
        }
        if let Some((bitmap, natural)) = key.rasterize(value) {
            let w = natural.unwrap_or(w);
            key.w = w;
            place(&bitmap, w);
            if w * h > PIXELS / 2 {
                return w;
            }
            let mut used = lines.iter().map(|l| l.key.w * l.key.h).sum::<i32>();
            while used + w * h > PIXELS || lines.len() >= 256 {
                let Some(line) = lines.pop_back() else { break };
                used -= line.key.w * line.key.h;
            }
            lines.push_front(Line {
                key,
                value: value.into(),
                bitmap,
                natural,
            });
            return w;
        }
        0
    })
}

#[test]
fn fading_lines_reuse_one_bitmap() {
    clear();
    let frame = Surface::new(240, 56, |p| p.fill(0)).unwrap();
    for (top, opacity) in [(0, 142), (28, 255)] {
        let r = RECT {
            left: 0,
            top,
            right: 240,
            bottom: top + 28,
        };
        paint_faded(frame.dc, r, "Exemple", 20, (20, 700), 0xb4b4b4, opacity);
    }
    LINES.with(|cache| assert_eq!(cache.borrow().len(), 1));
    let pixels = unsafe {
        GdiFlush();
        std::slice::from_raw_parts(frame.bits, (frame.w * frame.h) as usize)
    };
    let (a, b) = pixels.split_at(240 * 28);
    let peak = |p: &[u32]| p.iter().map(|n| n & 255).max().unwrap();
    assert!(peak(a) > 0 && peak(a) < peak(b));
    clear();
}
