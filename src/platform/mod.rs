//! Tout ce qui dépend du système. Le reste du code ne connaît que ce module.
//!
//! `platform::sys` a la forme de `windows_sys::Win32`. Sous Windows c'est cette
//! API. Sous macOS, `mac/` en fournit le sous-ensemble utilisé par Sillage, sur
//! une surface logicielle et une fenêtre AppKit.
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::*;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub use self::mac::*;
