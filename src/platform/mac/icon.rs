//! Icône de l'application, dessinée depuis l'image du paquet.
use super::sys::{Foundation::RECT, Graphics::Gdi::HDC};
use crate::art::Art;

pub fn draw(dc: HDC, x: i32, y: i32, size: i32) {
    thread_local! { static ICON: Option<Art> = load(); }
    ICON.with(|icon| {
        if let Some(icon) = icon {
            let r = RECT {
                left: x,
                top: y,
                right: x + size,
                bottom: y + size,
            };
            crate::render::picture(dc, r, size * 25 / 96, icon);
        }
    });
}
/// Dessin de mac/icones, sans les coins : l'arrondi vient du masque de `picture`.
fn load() -> Option<Art> {
    use objc2::{rc::Retained, AllocAnyThread};
    use objc2_app_kit::NSBitmapImageRep;
    use objc2_foundation::NSData;
    let data = NSData::with_bytes(include_bytes!("../../../Logo.png"));
    let image: Retained<NSBitmapImageRep> =
        NSBitmapImageRep::initWithData(NSBitmapImageRep::alloc(), &data)?;
    let (w, h) = (image.pixelsWide(), image.pixelsHigh());
    // La marge transparente du logo occupe deux pour cent de chaque côté.
    let edge = w * 2 / 100 + 1;
    let n = w - 2 * edge;
    if w != h || !(32..=1024).contains(&n) {
        return None;
    }
    let (stride, step) = (image.bytesPerRow(), image.bitsPerPixel() / 8);
    let base = image.bitmapData();
    if base.is_null() || step < 3 || image.bitsPerSample() != 8 {
        return None;
    }
    let pixels = (0..n * n)
        .map(|i| unsafe {
            let p = base.offset((i / n + edge) * stride + (i % n + edge) * step);
            (*p as u32) << 16 | (*p.add(1) as u32) << 8 | *p.add(2) as u32
        })
        .collect();
    Some(Art::new(n as i32, pixels))
}
