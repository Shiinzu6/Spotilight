//! Masques alpha de 96 px, un par commande, tirés de jeux d'icônes libres.
//! Sources et licences : assets/glass. Le logo Spotify, à part, sert à créditer son contenu.
#![allow(dead_code)]
pub const HOME: usize = 0;
pub const SEARCH: usize = 1;
pub const LIBRARY: usize = 2;
pub const ADD: usize = 3;
pub const PLUS: usize = 4;
pub const TICK: usize = 5;
pub const HEART: usize = 6;
pub const QUEUE: usize = 7;
pub const PLAY: usize = 8;
pub const PAUSE: usize = 9;
pub const PREV: usize = 10;
pub const NEXT: usize = 11;
pub const REPEAT: usize = 12;
pub const REPEAT_ONE: usize = 13;
pub const SHUFFLE: usize = 14;
pub const MUTED: usize = 15;
pub const LOUD: usize = 16;
pub const MID: usize = 17;
pub const QUIET: usize = 18;
pub const PC: usize = 19;
pub const DEVICES: usize = 20;
pub const CLOCK: usize = 21;
pub const PIN: usize = 22;
pub const PINNED: usize = 23;
pub const LINK: usize = 24;
pub const BACK: usize = 25;
pub const FORWARD: usize = 26;
pub const MORE: usize = 27;
pub const FRIENDS: usize = 28;
pub const PERSON: usize = 29;
pub const OPTIONS: usize = 30;
pub const SPOTIFY: usize = 31;
pub const REFRESH: usize = 32;
pub const CLOSE: usize = 33;
pub const SORT: usize = 34;
pub const FILTER: usize = 35;
pub const LIST: usize = 36;
pub const FULL: usize = 37;
pub const RESTORE: usize = 38;
pub const PANEL: usize = 39;
pub const OPEN: usize = 40;
pub const HISTORY: usize = 41;
pub const SELECT: usize = 42;
pub const PLAYLIST: usize = 43;
pub const BROWSE: usize = 44;
pub const GRID: usize = 45;
pub const DUPE: usize = 46;
pub const LEFT_PANEL: usize = 47;
pub const UP: usize = 48;
pub const DOWN: usize = 49;
pub const ARROW: usize = 50;
pub const DISC: usize = 51;
pub const NOTE: usize = 52;
pub const EXPAND: usize = 53;
pub const NOTIFY: usize = 54;
pub const DOWNLOAD: usize = 55;
pub const VIDEO: usize = 56;
pub const MICROPHONE: usize = 57;
pub const SPEAKER: usize = 58;
pub const COMPACT: usize = 59;
pub const SOUND: usize = 60;
pub const FOLLOW: usize = 61;

const AREA: usize = 96 * 96;
const FREE: &[u8; FOLLOW * AREA] = include_bytes!("../assets/glass/masks.bin");
/// Logo de Spotify, sa marque déposée, aux tailles optiques 16 et 24.
const LOGO: &[u8; 2 * AREA] = include_bytes!("../assets/spotify-logo.bin");

/// Clé de cache et masque à teinter.
pub(crate) fn mask(id: usize, logical: i32) -> Option<(usize, &'static [u8])> {
    if id > FOLLOW {
        return None;
    }
    let (data, index, base): (&[u8], usize, usize) = if id == SPOTIFY {
        (LOGO, usize::from(logical >= 20), FOLLOW)
    } else {
        (FREE, id - usize::from(id > SPOTIFY), 0)
    };
    Some((base + index, &data[index * AREA..(index + 1) * AREA]))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_icon_has_its_own_mask() {
        let mut keys = std::collections::HashSet::new();
        for id in 0..=FOLLOW {
            for size in [16, 24] {
                let (key, pixels) = mask(id, size).unwrap();
                assert!(pixels.iter().any(|&a| a > 200));
                assert_eq!(keys.insert(key), size == 16 || id == SPOTIFY);
            }
        }
        assert!(mask(usize::MAX, 16).is_none());
    }
}
