//! Icône de l'application, lue dans les ressources de l'exécutable.
use windows_sys::Win32::{
    Graphics::Gdi::HDC,
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::{DrawIconEx, LoadIconW, DI_NORMAL},
};

pub fn draw(dc: HDC, x: i32, y: i32, size: i32) {
    unsafe {
        let icon = LoadIconW(GetModuleHandleW(std::ptr::null()), 101 as *const u16);
        if !icon.is_null() {
            DrawIconEx(
                dc,
                x,
                y,
                icon,
                size,
                size,
                0,
                std::ptr::null_mut(),
                DI_NORMAL,
            );
        }
    }
}
