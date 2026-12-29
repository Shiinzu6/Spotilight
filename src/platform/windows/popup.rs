//! Petite fenêtre flottante, à côté du mini-lecteur : le curseur de volume.
use crate::{render::Surface, ui::wide};
use std::{
    cell::RefCell,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Move,
    Down,
    Up,
    Leave,
    Wheel,
}
struct Panel {
    hwnd: HWND,
    owner: HWND,
    pixels: Vec<u32>,
    size: (i32, i32),
}
thread_local! { static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) }; }

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let tell = |event: Event, y: i32| {
        // La fenêtre principale redessine ce panneau : rien ne doit rester emprunté ici.
        let owner = PANEL.with_borrow(|p| p.as_ref().map(|p| p.owner));
        if let Some(owner) = owner {
            super::app::popup_event(owner, event, y);
        }
    };
    let y = (lp >> 16) as i16 as i32;
    match msg {
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            PANEL.with_borrow(|p| {
                let Some(p) = p else { return };
                let (w, h) = p.size;
                let mut info = BITMAPINFO::default();
                info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
                info.bmiHeader.biWidth = w;
                info.bmiHeader.biHeight = -h;
                info.bmiHeader.biPlanes = 1;
                info.bmiHeader.biBitCount = 32;
                SetDIBitsToDevice(
                    dc,
                    0,
                    0,
                    w as u32,
                    h as u32,
                    0,
                    0,
                    0,
                    h as u32,
                    p.pixels.as_ptr().cast(),
                    &info,
                    DIB_RGB_COLORS,
                );
            });
            EndPaint(hwnd, &ps);
            return 0;
        }
        WM_MOUSEMOVE => {
            TrackMouseEvent(&mut TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            });
            tell(Event::Move, y);
            return 0;
        }
        WM_LBUTTONDOWN => {
            SetCapture(hwnd);
            tell(Event::Down, y);
            return 0;
        }
        WM_LBUTTONUP => {
            tell(Event::Up, y);
            ReleaseCapture();
            return 0;
        }
        WM_MOUSELEAVE => {
            tell(Event::Leave, 0);
            return 0;
        }
        WM_MOUSEWHEEL => {
            tell(Event::Wheel, (wp >> 16) as i16 as i32);
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}
pub unsafe fn show(owner: HWND, r: RECT, image: &Surface) {
    let class = wide("SpotilightVolume");
    let (w, h) = (image.w, image.h);
    let old = PANEL.with_borrow(|p| p.as_ref().map(|p| (p.hwnd, p.size)));
    let hwnd = match old {
        Some((hwnd, _)) => hwnd,
        None => {
            let instance = GetModuleHandleW(null());
            // Déjà enregistrée dès la deuxième ouverture : l'échec est sans effet.
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: instance,
                lpszClassName: class.as_ptr(),
                hCursor: LoadCursorW(null_mut(), IDC_HAND),
                ..Default::default()
            });
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                null(),
                WS_POPUP,
                r.left,
                r.top,
                w,
                h,
                owner,
                null_mut(),
                instance,
                null(),
            )
        }
    };
    if hwnd.is_null() {
        return;
    }
    let pixels = std::slice::from_raw_parts(image.bits, (w * h) as usize).to_vec();
    PANEL.set(Some(Panel {
        hwnd,
        owner,
        pixels,
        size: (w, h),
    }));
    if old.is_none_or(|(_, size)| size != (w, h)) {
        // Même arrondi que le dessin. La région appartient ensuite à la fenêtre.
        let round = w / 2;
        SetWindowRgn(
            hwnd,
            CreateRoundRectRgn(0, 0, w + 1, h + 1, round, round),
            0,
        );
    }
    SetWindowPos(
        hwnd,
        HWND_TOPMOST,
        r.left,
        r.top,
        w,
        h,
        SWP_NOACTIVATE | SWP_SHOWWINDOW,
    );
    InvalidateRect(hwnd, null(), 0);
}
pub fn hide() {
    if let Some(panel) = PANEL.take() {
        unsafe {
            DestroyWindow(panel.hwnd);
        }
    }
}
