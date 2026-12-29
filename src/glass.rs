//! Palette et état du verre. Le compositeur vit dans platform::glass.
pub use crate::platform::glass::Scene;
use std::cell::Cell;
thread_local! {static ACTIVE:Cell<bool>=const{Cell::new(false)};}
// Résoudre la palette une seule fois par changement de couleur, hors du rendu
// des lignes. Les couvertures et les échantillons gardent leurs propres pixels.
#[derive(Clone, Copy)]
struct Pastel {
    accent: u32,
    bright: u32,
    background: u32,
    panel: u32,
    raised: u32,
    hover: u32,
    pressed: u32,
    rule: u32,
    muted: u32,
    hero: u32,
    bridge: u32,
}
impl Pastel {
    fn new(accent: u32) -> Self {
        let wash = |t| crate::art::mix(0x0d0e13, accent, t);
        Self {
            accent,
            bright: crate::art::mix(accent, 0xffffff, 0.32),
            background: wash(0.035),
            panel: wash(0.083),
            raised: wash(0.155),
            hover: wash(0.215),
            pressed: wash(0.285),
            rule: wash(0.355),
            muted: crate::art::mix(0xbabac2, accent, 0.26),
            hero: wash(0.335),
            bridge: wash(0.175),
        }
    }
    fn ink(self, rgb: u32) -> u32 {
        match rgb {
            0x1ed760 | 0x1db954 => self.accent,
            0x3be477 => self.bright,
            0x000000 | 0x080808 => self.background,
            0x121212 => self.panel,
            0x1b1b1b | 0x1f1f1f | 0x202020 | 0x222222 | 0x242424 | 0x262626 => self.raised,
            0x282828 | 0x292929 | 0x2a2a2a | 0x303030 | 0x313131 | 0x333139 => self.hover,
            0x353535 | 0x363636 | 0x383838 | 0x393939 | 0x404040 | 0x424242 | 0x444444
            | 0x49474f | 0x494949 => self.pressed,
            0x373737 | 0x454545 | 0x535353 | 0x555555 => self.rule,
            0xb3b3b3 => self.muted,
            _ => rgb,
        }
    }
}
thread_local! {static PASTEL:Cell<Option<Pastel>>=const{Cell::new(None)};}
thread_local! {static STRENGTH:Cell<u32>=const{Cell::new(60)};}
pub fn strength() -> u32 {
    STRENGTH.get()
}
pub fn set_pastel(accent: Option<u32>, intensity: u64) {
    let level = if enabled() {
        intensity.min(100)
    } else {
        crate::preferences::INITIAL_INTENSITY
    };
    STRENGTH.set(level as u32);
    let accent = accent.filter(|_| level > 0).map(|rgb| {
        if level <= 60 {
            crate::art::mix(0xffffff, rgb, level as f32 / 60.)
        } else {
            // Increase chroma without darkening the brightest channel.
            let [_, r, g, b] = rgb.to_be_bytes();
            let peak = r.max(g).max(b);
            let channel = |v: u8| v.saturating_sub(((peak - v) as u64 * (level - 60) / 80) as u8);
            u32::from_be_bytes([0, channel(r), channel(g), channel(b)])
        }
    });
    if PASTEL.get().map(|palette| palette.accent) != accent {
        PASTEL.set(accent.map(Pastel::new));
    }
}
pub fn glass_pastel() -> bool {
    enabled() && pastel().is_some()
}
pub fn pastel() -> Option<u32> {
    PASTEL.get().map(|palette| palette.accent)
}
pub fn banner_colors(top: u32, bottom: u32) -> (u32, u32) {
    match PASTEL.get() {
        None => (top, bottom),
        Some(p) if top == bottom => (p.bridge, p.bridge),
        Some(p) if bottom == crate::ui::CARD => (p.bridge, p.panel),
        Some(p) => (p.hero, p.bridge),
    }
}
pub fn enabled() -> bool {
    ACTIVE.get()
}
pub fn enable(value: bool) {
    if value {
        PASTEL.set(None);
    }
    ACTIVE.set(value)
}
pub fn ink(rgb: u32) -> u32 {
    if enabled() {
        match rgb {
            0x3be477 => PASTEL.get().map_or(0xffffff, |p| p.bright),
            0x1ed760 | 0x1db954 => pastel().unwrap_or(0xffffff),
            0x333139 => 0x282828,
            0x49474f => 0x414141,
            0xb3b3b3 => crate::os!(0xd6d6d6, 0xe8e8e8),
            _ => rgb,
        }
    } else {
        PASTEL.get().map_or(rgb, |palette| palette.ink(rgb))
    }
}
/// Fond des popups sur le verre du Mac, plus dense que les panneaux.
#[cfg(target_os = "macos")]
pub fn popup() -> u32 {
    0xb8000000 | pastel().map_or(0x17171a, |rgb| crate::art::mix(0x17171a, rgb, 0.05))
}
/// Opacité du voile (14, 14, 14), réglée de 20 à 90 % dans les préférences.
pub fn veil_alpha(percent: u64) -> u8 {
    ((percent.min(100) * 255 + 50) / 100) as u8
}

#[cfg(test)]
mod tests {
    #[test]
    fn pastel_palette_keeps_continuous_panels_and_restores_the_original_inks() {
        use super::{banner_colors, enable, ink, set_pastel};
        use crate::ui::{ACCENT, BG, CARD, HOVER, TEXT};
        enable(false);
        for accent in [0xb9a7ef, 0xfabbdc, 0xa6e4cc] {
            set_pastel(Some(accent), 60);
            assert_eq!(ink(ACCENT), accent);
            assert_eq!(ink(TEXT), TEXT);
            assert_ne!(ink(BG), ink(CARD));
            assert_ne!(ink(CARD), ink(HOVER));
            let (_, seam) = banner_colors(0x503b9b, 0x211944);
            assert_eq!(banner_colors(0x241d42, CARD), (seam, ink(CARD)));
            assert_eq!(banner_colors(0x242424, 0x242424), (seam, seam));
        }
        enable(true);
        assert_eq!(ink(ACCENT), TEXT);
        set_pastel(Some(0xb9a7ef), 0);
        assert_eq!(ink(ACCENT), TEXT);
        set_pastel(Some(0xb9a7ef), 30);
        assert_eq!(ink(ACCENT), crate::art::mix(TEXT, 0xb9a7ef, 0.5));
        set_pastel(Some(0xb9a7ef), 100);
        assert_ne!(ink(ACCENT), 0xb9a7ef);
        set_pastel(Some(0xb9a7ef), 60);
        assert_eq!(ink(ACCENT), 0xb9a7ef);
        assert_eq!(ink(CARD), CARD);
        assert_eq!(ink(0x010101), 0x010101);
        set_pastel(None, 60);
        enable(false);
        assert_eq!(ink(ACCENT), ACCENT);
        assert_eq!(ink(CARD), CARD);
    }
    #[test]
    fn alpha_and_photos() {
        super::enable(true);
        assert_eq!(super::veil_alpha(48), 122);
        let frame = crate::render::Surface::new(100, 50, |p| p.fill(0)).unwrap();
        let r = crate::platform::sys::Foundation::RECT {
            left: 0,
            top: 0,
            right: 100,
            bottom: 50,
        };
        crate::render::fill(frame.dc, r, 20, 0x292929);
        unsafe {
            crate::platform::sys::Graphics::Gdi::GdiFlush();
            assert_eq!(*frame.bits, 0);
            assert_eq!(*frame.bits.add(2505), *frame.bits.add(2550));
            assert_eq!(*frame.bits.add(2550), 0x21212121);
        }
        super::enable(false);
    }
}
