//! Polices du système. Celles de Spotify ne sont ni fournies ni utilisées.
use crate::platform::fonts::SYSTEM;

/// 2 : Arial. Toute autre valeur : police du système, y compris les anciens réglages.
const ARIAL: u8 = 2;

thread_local! {
    static MODE: std::cell::Cell<u8> = const {std::cell::Cell::new(0)};
}
pub fn set_mode(value: u8) {
    if MODE.replace(value) != value {
        crate::lettering::clear();
    }
}
pub fn label(mode: u8) -> &'static str {
    if mode == ARIAL {
        "Arial"
    } else {
        SYSTEM.name
    }
}

pub fn face(size: i32, weight: u32) -> (&'static str, i32) {
    if MODE.get() == ARIAL {
        return ("Arial", if weight >= 700 { 700 } else { 400 });
    }
    match weight {
        800.. => (SYSTEM.black, 900),
        550..=649 if size > 16 => (SYSTEM.semibold, 600),
        500..=649 => (SYSTEM.regular, 400),
        _ => (SYSTEM.regular, weight as i32),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weights_follow_the_role_of_the_text() {
        assert_eq!(face(16, 600), (SYSTEM.regular, 400));
        assert_eq!(face(24, 600), (SYSTEM.semibold, 600));
        assert_eq!(face(96, 900), (SYSTEM.black, 900));
        set_mode(ARIAL);
        assert_eq!(face(16, 700), ("Arial", 700));
        set_mode(0);
    }
}
