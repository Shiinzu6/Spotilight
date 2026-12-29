//! Fenêtre Win32, presse-papiers et boucle de messages.
use crate::langue::tr;
use crate::{
    app::{Action, App},
    glass,
    ui::{wide, H, W},
    Redraw, Window, WINDOW,
};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{
        Dwm::{
            DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
            DWMWCP_ROUND,
        },
        Gdi::*,
    },
    System::{DataExchange::*, LibraryLoader::GetModuleHandleW, Memory::*},
    UI::{HiDpi::*, Shell::ShellExecuteW, WindowsAndMessaging::*},
};

pub unsafe fn copy_text(hwnd: HWND, value: &str) -> bool {
    let data = wide(value);
    if OpenClipboard(hwnd) == 0 {
        return false;
    }
    let h = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2);
    let mut ok = false;
    if !h.is_null() {
        let p = GlobalLock(h);
        if !p.is_null() {
            std::ptr::copy_nonoverlapping(data.as_ptr(), p.cast(), data.len());
            GlobalUnlock(h);
            ok = EmptyClipboard() != 0 && !SetClipboardData(13, h).is_null();
        }
        if !ok {
            GlobalFree(h);
        }
    }
    CloseClipboard();
    ok
}

pub unsafe fn clipboard(hwnd: HWND) -> Option<String> {
    if OpenClipboard(hwnd) == 0 {
        return None;
    }
    let mut result = None;
    let h = GetClipboardData(13); // CF_UNICODETEXT
    if !h.is_null() {
        let len = (GlobalSize(h) / 2).min(4096);
        if (1..=4096).contains(&len) {
            let p = GlobalLock(h) as *const u16;
            if !p.is_null() {
                let chars = std::slice::from_raw_parts(p, len);
                let end = chars.iter().position(|v| *v == 0).unwrap_or(len);
                result = String::from_utf16(&chars[..end]).ok();
                GlobalUnlock(h);
            }
        }
    }
    CloseClipboard();
    result
}

/// Windows transmet des crans de molette, toujours lissés.
pub fn precise_wheel() -> bool {
    false
}
pub fn wheel_step(_: i32) -> bool {
    true
}
pub unsafe fn open_url(hwnd: HWND, url: &str) -> bool {
    ShellExecuteW(
        hwnd,
        wide("open").as_ptr(),
        wide(url).as_ptr(),
        null(),
        null(),
        SW_SHOWNORMAL,
    ) as usize
        > 32
}
pub unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCCALCSIZE {
        if wp != 0 && IsZoomed(hwnd) != 0 {
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi) != 0 {
                (*(lp as *mut NCCALCSIZE_PARAMS)).rgrc[0] = mi.rcWork;
            }
        }
        return 0;
    }
    if msg == WM_DESTROY {
        PostQuitMessage(0);
        return 0;
    }
    let result = WINDOW.with(|w| w.try_borrow_mut().ok()?.as_mut()?.handle(hwnd, msg, wp, lp));
    result.unwrap_or_else(|| DefWindowProcW(hwnd, msg, wp, lp))
}
/// Un geste dans le panneau du volume.
pub unsafe fn popup_event(hwnd: HWND, event: super::popup::Event, y: i32) {
    WINDOW.with(|w| {
        if let Ok(mut w) = w.try_borrow_mut() {
            if let Some(w) = w.as_mut() {
                w.volume_event(hwnd, event, y);
            }
        }
    });
}
pub unsafe fn style_window(hwnd: HWND) -> i32 {
    let set = |attr: i32, value: i32| {
        DwmSetWindowAttribute(
            hwnd,
            attr as u32,
            (&value as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        )
    };
    set(DWMWA_USE_IMMERSIVE_DARK_MODE, 1);
    // Let Windows handle snapping, maximization and DPI without clipping the resize handles.
    set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND)
}
pub unsafe fn set_window_icons(hwnd: HWND, dpi: u32) {
    for (kind, metric) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
        let n = GetSystemMetricsForDpi(metric, dpi);
        let icon = LoadImageW(
            GetModuleHandleW(null()),
            101 as *const u16,
            IMAGE_ICON,
            n,
            n,
            LR_SHARED,
        );
        if !icon.is_null() {
            SendMessageW(hwnd, WM_SETICON, kind as usize, icon as isize);
        }
    }
}
pub unsafe fn fallback(hwnd: HWND) {
    let flags = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    SetWindowLongPtrW(
        hwnd,
        GWL_EXSTYLE,
        flags & !(WS_EX_NOREDIRECTIONBITMAP as isize),
    );
    SetWindowPos(
        hwnd,
        null_mut(),
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
    );
}
pub fn run() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(null());
        let name = std::env::current_exe()
            .ok()
            .and_then(|p| p.file_stem().map(|n| n.to_string_lossy().to_lowercase()))
            .unwrap_or_default();
        let preview =
            name.starts_with("sillage-apercu") || std::env::args_os().any(|a| a == "--apercu");
        let safe = name.ends_with("-secours") || std::env::args_os().any(|a| a == "--classique");
        let class = wide(if preview {
            "SillagePreview6"
        } else {
            "SillageSoloistNative"
        });
        let other = FindWindowW(class.as_ptr(), null());
        if !other.is_null() {
            let mut title = [0u16; 80];
            let n = GetWindowTextW(other, title.as_mut_ptr(), 80);
            if String::from_utf16_lossy(&title[..n as usize]) != "Spotilight" {
                MessageBoxW(null_mut(),wide(tr("Une ancienne version de Sillage est ouverte. Ferme-la puis relance Spotilight. Ta configuration sera conservée.")).as_ptr(),wide(tr("Passage à Spotilight")).as_ptr(),MB_OK|MB_ICONINFORMATION);
                return;
            }
            ShowWindow(other, SW_RESTORE);
            SetForegroundWindow(other);
            return;
        }
        let wc = WNDCLASSW {
            hIcon: LoadIconW(instance, 101 as *const u16),
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            return;
        }
        let dpi = GetDpiForSystem();
        let scale = dpi as f32 / 96.;
        let style = WS_POPUP | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;
        let mut bounds = RECT::default();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut bounds as *mut RECT).cast(), 0);
        let mut r = RECT {
            left: 0,
            top: 0,
            right: (W as f32 * scale).round() as i32,
            bottom: (H as f32 * scale).round() as i32,
        };
        r.right = r.right.min((bounds.right - bounds.left - 40).max(790));
        r.bottom = r.bottom.min((bounds.bottom - bounds.top - 40).max(555));
        let hwnd = CreateWindowExW(
            if safe { 0 } else { WS_EX_NOREDIRECTIONBITMAP },
            class.as_ptr(),
            wide("Spotilight").as_ptr(),
            style,
            bounds.left + (bounds.right - bounds.left - r.right) / 2,
            bounds.top + (bounds.bottom - bounds.top - r.bottom) / 2,
            r.right,
            r.bottom,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return;
        }
        if !preview {
            super::update::cleanup();
        }
        set_window_icons(hwnd, GetDpiForWindow(hwnd));
        style_window(hwnd);
        let scene = if safe {
            None
        } else {
            glass::Scene::new(hwnd).ok()
        };
        if !safe && scene.is_none() {
            fallback(hwnd);
        }
        let mut app = App::new(!preview);
        app.options.glass_unavailable = scene.is_none();
        if preview {
            app.act(Action::Demo, 0, None);
        }
        WINDOW.with(|w| {
            *w.borrow_mut() = Some(Window {
                pip: Default::default(),
                pending: None,
                animation: None,
                scene,
                frame: None,
                slider: None,
                queue_drag: None,
                app,
                hits: vec![],
                hover: None,
                scale: GetDpiForWindow(hwnd) as f32 / 96.,
            })
        });
        SetTimer(hwnd, 1, 40, None);
        ShowWindow(hwnd, SW_SHOWNORMAL);
        InvalidateRect(hwnd, null(), 0);
        UpdateWindow(hwnd);
        let mut msg = MSG::default();
        loop {
            // Pace scroll and live waves with DXGI. Keep dispatching input and
            // playback events while the compositor owns the previous frame.
            let signal = WINDOW.with(|w| {
                let state = w.borrow();
                let win = state.as_ref()?;
                if win.live_glass() && IsIconic(hwnd) == 0 && IsWindowVisible(hwnd) != 0 {
                    return win.scene.as_ref()?.frame_signal();
                }
                win.animation?;
                win.frame_signal()
            });
            if let Some(signal) = signal {
                if MsgWaitForMultipleObjectsEx(1, &signal, 40, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
                    == WAIT_OBJECT_0
                {
                    WINDOW.with(|w| {
                        if let Some(win) = w.borrow_mut().as_mut() {
                            if win.animation.is_some() {
                                win.animation_frame(hwnd);
                            }
                            if win.live_glass() && win.pending.is_none() {
                                win.request_region(hwnd, Redraw::Wave);
                            }
                        }
                    });
                    UpdateWindow(hwnd);
                }
                if PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) == 0 {
                    continue;
                }
                if msg.message == WM_QUIT {
                    break;
                }
            } else if GetMessageW(&mut msg, null_mut(), 0, 0) <= 0 {
                break;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        WINDOW.with(|w| *w.borrow_mut() = None);
    }
}
