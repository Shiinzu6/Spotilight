//! Police choisie : celle du système, Arial, Inter et Figtree fournies avec l'app, ou
//! Spotify Mix. Cette dernière n'est jamais fournie ni copiée sur le disque : elle est lue
//! en mémoire dans le Spotify installé sur l'ordinateur, et absente du choix sans lui.
use crate::platform::fonts::{archive, Font, Loader, SYSTEM};
use std::{
    cell::{Cell, RefCell},
    fs::File,
    io::{BufReader, Read},
};
use zip::ZipArchive;

// Valeurs enregistrées dans les réglages : ne pas les renuméroter.
// 1 désignait la police du système dans les premières versions.
const AUTO: u8 = 0;
const ARIAL: u8 = 2;
const SPOTIFY: u8 = 3;
const INTER: u8 = 4;
const FIGTREE: u8 = 5;
/// Ordre des flèches du réglage.
const ORDER: [u8; 5] = [AUTO, SPOTIFY, INTER, FIGTREE, ARIAL];

const MAX_WOFF2: u64 = 512 * 1024;
pub(crate) const MAX_FONT: u64 = 2 * 1024 * 1024;

// Le couple (famille, graisse) est celui que choisit `face` plus bas.
type Variant<T> = (T, &'static str, i32);
const SPOTIFY_FILES: [Variant<&str>; 4] = [
    ("fonts/SpotifyMixUI-Regular.woff2", "Spotify Mix UI", 400),
    ("fonts/SpotifyMixUI-Bold.woff2", "Spotify Mix UI", 700),
    (
        "fonts/SpotifyMixUITitle-Bold.woff2",
        "Spotify Mix UI Title",
        700,
    ),
    (
        "fonts/SpotifyMixUITitle-Extrabold.woff2",
        "Spotify Mix UI Title Extrabold",
        800,
    ),
];
macro_rules! bundled {
    ($file:literal) => {
        include_bytes!(concat!("../assets/fonts/", $file)) as &[u8]
    };
}
const INTER_FILES: [Variant<&[u8]>; 4] = [
    (bundled!("inter/Inter-Regular.woff2"), "Inter", 400),
    (bundled!("inter/Inter-Bold.woff2"), "Inter", 700),
    (
        bundled!("inter/Inter-SemiBold.woff2"),
        "Inter SemiBold",
        600,
    ),
    (bundled!("inter/Inter-Black.woff2"), "Inter Black", 900),
];
const FIGTREE_FILES: [Variant<&[u8]>; 4] = [
    (bundled!("figtree/Figtree-Regular.woff2"), "Figtree", 400),
    (bundled!("figtree/Figtree-Bold.woff2"), "Figtree", 700),
    (
        bundled!("figtree/Figtree-SemiBold.woff2"),
        "Figtree SemiBold",
        600,
    ),
    (
        bundled!("figtree/Figtree-Black.woff2"),
        "Figtree Black",
        900,
    ),
];

fn register(loader: &Loader, bytes: &[u8], family: &'static str, weight: i32) -> Option<Font> {
    // Vérifier la taille annoncée avant de lancer la décompression native.
    if bytes.get(..4)? != b"wOF2"
        || u32::from_be_bytes(bytes.get(16..20)?.try_into().ok()?) as u64 > MAX_FONT
    {
        return None;
    }
    loader.register(bytes, family, weight)
}
fn load_bundled(files: &[Variant<&[u8]>]) -> Option<Vec<Font>> {
    let loader = Loader::new()?;
    files
        .iter()
        .map(|(bytes, family, weight)| register(&loader, bytes, family, *weight))
        .collect()
}
/// En cas d'installation absente ou incomplète, ne garder aucune police.
fn load_spotify() -> Option<Vec<Font>> {
    let file = File::open(archive()?).ok()?;
    let mut archive = ZipArchive::new(BufReader::new(file)).ok()?;
    let loader = Loader::new()?;
    SPOTIFY_FILES
        .iter()
        .map(|(name, family, weight)| {
            let entry = archive.by_name(name).ok()?;
            let size = entry.size();
            if !(48..=MAX_WOFF2).contains(&size) || entry.compressed_size() > MAX_WOFF2 {
                return None;
            }
            let mut bytes = Vec::with_capacity(size as usize);
            entry.take(size + 1).read_to_end(&mut bytes).ok()?;
            if bytes.len() as u64 != size {
                return None;
            }
            register(&loader, &bytes, family, *weight)
        })
        .collect()
}

/// Police privée et résultat de son unique chargement.
type Loaded = (u8, Option<Vec<Font>>);
thread_local! {
    static MODE: Cell<u8> = const { Cell::new(AUTO) };
    static LOADED: RefCell<Vec<Loaded>> = const { RefCell::new(Vec::new()) };
}
/// Vrai si la police est utilisable. Elle n'est chargée qu'au premier choix.
fn ready(mode: u8) -> bool {
    if matches!(mode, AUTO | ARIAL) {
        return true;
    }
    LOADED.with_borrow_mut(|loaded| {
        if let Some((_, fonts)) = loaded.iter().find(|(m, _)| *m == mode) {
            return fonts.is_some();
        }
        let fonts = match mode {
            SPOTIFY => load_spotify(),
            INTER => load_bundled(&INTER_FILES),
            FIGTREE => load_bundled(&FIGTREE_FILES),
            _ => None,
        };
        let found = fonts.is_some();
        loaded.push((mode, fonts));
        found
    })
}

/// Réglage enregistré, ou police du système s'il est inconnu.
pub fn saved(value: Option<u64>) -> u8 {
    ORDER
        .into_iter()
        .find(|&m| Some(m as u64) == value)
        .unwrap_or(AUTO)
}
/// Police suivante ou précédente, sans celles que cet ordinateur n'a pas.
pub fn step(mode: u8, delta: i32) -> u8 {
    let n = ORDER.len() as i32;
    let start = ORDER.iter().position(|&m| m == mode).unwrap_or(0) as i32;
    (1..n)
        .map(|k| ORDER[(start + k * delta.signum()).rem_euclid(n) as usize])
        .find(|&m| ready(m))
        .unwrap_or(AUTO)
}
pub fn set_mode(value: u8) {
    if MODE.replace(value) != value {
        crate::lettering::clear();
    }
}
pub fn label(mode: u8) -> &'static str {
    match mode {
        ARIAL => "Arial",
        SPOTIFY if ready(mode) => "Spotify Mix",
        INTER if ready(mode) => "Inter",
        FIGTREE if ready(mode) => "Figtree",
        _ => SYSTEM.name,
    }
}

fn family(
    [regular, semibold, black]: [&'static str; 3],
    size: i32,
    weight: u32,
) -> (&'static str, i32) {
    match weight {
        800.. => (black, 900),
        550..=649 if size > 16 => (semibold, 600),
        500..=649 => (regular, 400),
        _ => (regular, weight as i32),
    }
}
/// Les polices privées n'ont que les graisses 400 et 700 dans leur famille principale.
fn exact((name, weight): (&'static str, i32)) -> (&'static str, i32) {
    match weight {
        600 | 900 => (name, weight),
        650.. => (name, 700),
        _ => (name, 400),
    }
}
pub fn face(size: i32, weight: u32) -> (&'static str, i32) {
    match MODE.get() {
        ARIAL => ("Arial", if weight >= 700 { 700 } else { 400 }),
        // Le nom GDI de la variante ExtraBold diffère de sa famille CSS.
        SPOTIFY if ready(SPOTIFY) => match weight {
            800.. => ("Spotify Mix UI Title Extrabold", 800),
            700.. if size >= 19 => ("Spotify Mix UI Title", 700),
            700.. => ("Spotify Mix UI", 700),
            _ => ("Spotify Mix UI", 400),
        },
        INTER if ready(INTER) => exact(family(
            ["Inter", "Inter SemiBold", "Inter Black"],
            size,
            weight,
        )),
        FIGTREE if ready(FIGTREE) => exact(family(
            ["Figtree", "Figtree SemiBold", "Figtree Black"],
            size,
            weight,
        )),
        _ => family(
            [SYSTEM.regular, SYSTEM.semibold, SYSTEM.black],
            size,
            weight,
        ),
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

    #[test]
    fn unknown_or_old_settings_use_the_system_font() {
        for old in [None, Some(0), Some(1), Some(6), Some(256 + 3)] {
            assert_eq!(saved(old), AUTO, "{old:?}");
        }
        for mode in ORDER {
            assert_eq!(saved(Some(mode as u64)), mode);
        }
    }

    #[test]
    fn arrows_visit_every_available_font_both_ways() {
        let all: Vec<u8> = ORDER.into_iter().filter(|&m| ready(m)).collect();
        assert!([AUTO, INTER, FIGTREE, ARIAL]
            .iter()
            .all(|m| all.contains(m)));
        for delta in [1, -1] {
            let (mut mode, mut seen) = (AUTO, vec![]);
            for _ in &all {
                seen.push(mode);
                mode = step(mode, delta);
            }
            assert_eq!(mode, AUTO);
            seen.sort();
            let mut all = all.clone();
            all.sort();
            assert_eq!(seen, all);
        }
    }

    /// Chaque graisse demandée par l'interface doit tomber sur une variante chargée, sinon
    /// le système la remplacerait par une autre police sans rien dire.
    #[test]
    fn every_face_of_a_private_font_was_registered() {
        let names = |v: &[Variant<&[u8]>]| v.iter().map(|f| (f.1, f.2)).collect::<Vec<_>>();
        let spotify = SPOTIFY_FILES.iter().map(|f| (f.1, f.2)).collect::<Vec<_>>();
        for (mode, files) in [
            (SPOTIFY, spotify),
            (INTER, names(&INTER_FILES)),
            (FIGTREE, names(&FIGTREE_FILES)),
        ] {
            if !ready(mode) {
                assert_eq!(mode, SPOTIFY);
                continue;
            }
            set_mode(mode);
            for size in [11, 14, 16, 17, 24, 96] {
                for weight in [400, 500, 550, 600, 650, 700, 800, 900] {
                    let got = face(size, weight);
                    assert!(files.contains(&got), "{mode} {size} {weight} : {got:?}");
                }
            }
        }
        set_mode(AUTO);
    }
}
