//! Polices privées lues par CoreText, sans installation dans le système.
use super::text;
use std::path::PathBuf;

pub struct System {
    pub name: &'static str,
    pub regular: &'static str,
    pub semibold: &'static str,
    pub black: &'static str,
}
pub const SYSTEM: System = System {
    name: "San Francisco",
    regular: "San Francisco",
    semibold: "San Francisco",
    black: "San Francisco",
};

/// Archive de l'interface de Spotify Desktop, lue sans jamais être modifiée.
pub fn archive() -> Option<PathBuf> {
    let app = "Applications/Spotify.app/Contents/Resources/Apps/xpui.spa";
    let user = std::env::home_dir().map(|h| h.join(app));
    [Some(PathBuf::from("/").join(app)), user]
        .into_iter()
        .flatten()
        .find(|p| p.is_file())
}

pub struct Loader;
impl Loader {
    pub fn new() -> Option<Self> {
        Some(Self)
    }
    pub fn register(&self, bytes: &[u8], family: &'static str, weight: i32) -> Option<Font> {
        text::register(bytes, family, weight).then_some(Font(family, weight))
    }
}
pub struct Font(&'static str, i32);
impl Drop for Font {
    fn drop(&mut self) {
        text::unregister(self.0, self.1);
    }
}

#[test]
fn spotify_fonts_are_readable_when_installed() {
    let Some(path) = archive() else { return };
    println!("Archive trouvée : {}", path.display());
    assert_eq!(crate::fonts::label(3), "Spotify Mix");
}
