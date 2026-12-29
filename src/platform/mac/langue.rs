use objc2_foundation::NSLocale;

/// Première langue de l'utilisateur pour cette app, par exemple « fr-FR ».
pub fn systeme() -> Option<String> {
    Some(NSLocale::preferredLanguages().firstObject()?.to_string())
}
pub use super::window::relire_menus;
