use windows_sys::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};

/// Première langue d'affichage de l'utilisateur, par exemple « fr-FR ».
pub fn systeme() -> Option<String> {
    let (mut count, mut size) = (0, 0);
    // Liste de noms séparés par des zéros. Un premier appel donne sa taille.
    unsafe {
        if GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            std::ptr::null_mut(),
            &mut size,
        ) == 0
        {
            return None;
        }
        let mut names = vec![0u16; size as usize];
        if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, names.as_mut_ptr(), &mut size)
            == 0
        {
            return None;
        }
        let first = names.split(|c| *c == 0).next()?;
        (!first.is_empty()).then(|| String::from_utf16_lossy(first))
    }
}
/// Pas de menus natifs sous Windows.
pub fn relire_menus() {}
