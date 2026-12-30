//! Polices privées de GDI, décompressées par DirectWrite.
use crate::fonts::MAX_FONT;
use std::{
    path::PathBuf,
    ptr::{null, null_mut},
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory5, DWRITE_CONTAINER_TYPE_WOFF2, DWRITE_FACTORY_TYPE_SHARED,
};
use windows_sys::Win32::{
    Foundation::HANDLE,
    Graphics::Gdi::{AddFontMemResourceEx, RemoveFontMemResourceEx},
};

pub struct System {
    pub name: &'static str,
    pub regular: &'static str,
    pub semibold: &'static str,
    pub black: &'static str,
}
pub const SYSTEM: System = System {
    name: "Segoe UI",
    regular: "Segoe UI",
    semibold: "Segoe UI Semibold",
    black: "Segoe UI Black",
};

/// Archive de l'interface de Spotify Desktop.
pub fn archive() -> Option<PathBuf> {
    let root = PathBuf::from(std::env::var_os("APPDATA")?);
    root.is_absolute()
        .then(|| root.join("Spotify/Apps/xpui.spa"))
}

pub struct Loader(IDWriteFactory5);
impl Loader {
    pub fn new() -> Option<Self> {
        unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }
            .ok()
            .map(Self)
    }
    // GDI retrouve la famille et la graisse dans le fichier lui-même.
    pub fn register(&self, bytes: &[u8], _: &'static str, _: i32) -> Option<Font> {
        register(&self.0, bytes)
    }
}

pub struct Font(HANDLE);

impl Drop for Font {
    fn drop(&mut self) {
        unsafe {
            RemoveFontMemResourceEx(self.0);
        }
    }
}

fn register(factory: &IDWriteFactory5, bytes: &[u8]) -> Option<Font> {
    unsafe {
        let stream = factory
            .UnpackFontFile(
                DWRITE_CONTAINER_TYPE_WOFF2,
                bytes.as_ptr().cast(),
                bytes.len() as u32,
            )
            .ok()?;
        let n = stream.GetFileSize().ok()?;
        if !(1..=MAX_FONT).contains(&n) {
            return None;
        }
        let (mut data, mut context) = (null_mut(), null_mut());
        stream
            .ReadFileFragment(&mut data, 0, n, &mut context)
            .ok()?;
        // GDI fait sa propre copie. Libérer ensuite la vue de DirectWrite.
        let mut count = 0u32;
        let handle = AddFontMemResourceEx(data, n as u32, null(), &raw mut count);
        stream.ReleaseFileFragment(context);
        if handle.is_null() {
            return None;
        }
        let font = Font(handle);
        (count == 1).then_some(font)
    }
}

/// GDI remplace en silence une police introuvable : vérifier celle qu'il retient vraiment.
#[test]
fn windows_really_uses_the_chosen_font() {
    use windows_sys::Win32::Graphics::Gdi::*;
    for mode in [3, 4, 5] {
        if crate::fonts::label(mode) == SYSTEM.name {
            assert_eq!(mode, 3, "seule la police de Spotify peut manquer");
            continue;
        }
        crate::fonts::set_mode(mode);
        for (size, weight) in [(14, 400), (14, 700), (24, 600), (24, 700), (96, 900)] {
            let (name, weight) = crate::fonts::face(size, weight);
            let wide = crate::ui::wide(name);
            unsafe {
                let dc = CreateCompatibleDC(null_mut());
                let font = CreateFontW(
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
                    wide.as_ptr(),
                );
                let old = SelectObject(dc, font);
                let mut face = [0u16; 64];
                let n = GetTextFaceW(dc, face.len() as i32, face.as_mut_ptr());
                let mut metrics: TEXTMETRICW = std::mem::zeroed();
                GetTextMetricsW(dc, &mut metrics);
                SelectObject(dc, old);
                DeleteObject(font);
                DeleteDC(dc);
                let face = String::from_utf16_lossy(&face[..n.max(1) as usize - 1]);
                assert_eq!((face.as_str(), metrics.tmWeight), (name, weight));
            }
        }
    }
    crate::fonts::set_mode(0);
}
