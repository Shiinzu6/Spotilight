//! Spotify Desktop sous Windows : ouverture et UI Automation.
use crate::langue::tr;
use crate::{
    jam::{status, ACTIVE, CONNECT, CREATE, MANUAL, START},
    ui::wide,
};
use std::{
    ptr::{null, null_mut},
    thread,
    time::{Duration, Instant},
};
use windows::core::Interface;
use windows::Win32::{
    System::{Com::*, Variant::VARIANT},
    UI::Accessibility::*,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND},
    System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    },
    UI::{Shell::ShellExecuteW, WindowsAndMessaging::*},
};

pub fn open(url: &str) -> bool {
    unsafe {
        ShellExecuteW(
            null_mut(),
            wide("open").as_ptr(),
            wide(url).as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        ) as usize
            > 32
    }
}

pub fn launch(target: &str) -> bool {
    // Avoid dispatch through the configurable spotify: protocol handler.
    std::env::var_os("APPDATA")
        .map(|dir| {
            std::path::PathBuf::from(dir)
                .join("Spotify")
                .join("Spotify.exe")
        })
        .filter(|exe| exe.is_file())
        .is_some_and(|exe| {
            std::process::Command::new(exe)
                .arg(format!("--protocol-uri={target}"))
                .spawn()
                .is_ok()
        })
}

fn automation<T>(work: impl FnOnce(&IUIAutomation) -> T) -> Option<T> {
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return None;
        }
        let result =
            CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
                .ok()
                .map(|api| work(&api));
        CoUninitialize();
        result
    }
}
pub fn start_jam(title: &str) -> &'static str {
    automation(|api| unsafe { run(api, title) }).unwrap_or(tr(MANUAL))
}
pub fn find_audio_preferences() -> bool {
    automation(|api| unsafe { open_preferences(api) }).unwrap_or(false)
}

unsafe fn open_preferences(api: &IUIAutomation) -> bool {
    let start = Instant::now();
    let mut seen = None;
    let mut opened = false;
    while start.elapsed() < Duration::from_secs(6) {
        thread::sleep(Duration::from_millis(350));
        let Some(h) = spotify_window() else {
            if seen.is_some() {
                return false;
            }
            continue;
        };
        if seen.is_some_and(|previous| previous != h) {
            return false;
        }
        seen = Some(h);
        let Ok(root) = api.ElementFromHandle(windows::Win32::Foundation::HWND(h)) else {
            continue;
        };
        // Deux libellés du menu de compte. Ne jamais activer une commande
        // « Paramètres » générique d'un autre panneau de Spotify.
        if let Some(settings) = button(api, &root, &["Préférences", "Settings", "Preferences"]) {
            if settings.CurrentControlType().ok() == Some(UIA_MenuItemControlTypeId)
                && button(api, &root, &["Déconnexion", "Log out"]).is_some()
            {
                return invoke(&settings, h);
            }
        }
        if opened {
            continue;
        }
        // Certaines versions n'exposent que le nom de l'utilisateur sur le
        // bouton du profil. Dans ce cas, ne pas deviner quel bouton actionner.
        for label in [
            "Barre supérieure et menu utilisateur",
            "Top bar and user menu",
        ] {
            let Ok(condition) =
                api.CreatePropertyCondition(UIA_NamePropertyId, &VARIANT::from(label))
            else {
                continue;
            };
            let Ok(bar) = root.FindFirst(TreeScope_Descendants, &condition) else {
                continue;
            };
            if let Some(menu) = button(
                api,
                &bar,
                &[
                    "Menu utilisateur",
                    "Menu du profil",
                    "User menu",
                    "Profile menu",
                ],
            ) {
                if !invoke(&menu, h) {
                    return false;
                }
                opened = true;
                break;
            }
        }
    }
    false
}

unsafe fn spotify_window() -> Option<HWND> {
    let h = GetForegroundWindow();
    let mut pid = 0;
    GetWindowThreadProcessId(h, &mut pid);
    let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if p.is_null() {
        return None;
    }
    let mut path = [0u16; 1024];
    let mut n = path.len() as u32;
    let ok = QueryFullProcessImageNameW(p, 0, path.as_mut_ptr(), &mut n);
    CloseHandle(p);
    (ok != 0
        && String::from_utf16_lossy(&path[..n as usize])
            .to_ascii_lowercase()
            .ends_with("\\spotify.exe"))
    .then_some(h)
}

unsafe fn visible_named(
    api: &IUIAutomation,
    root: &IUIAutomationElement,
    names: &[&str],
    text: bool,
) -> Option<IUIAutomationElement> {
    let mut cond = api
        .CreatePropertyCondition(UIA_NamePropertyId, &VARIANT::from(names[0]))
        .ok()?;
    for name in &names[1..] {
        let property = api
            .CreatePropertyCondition(UIA_NamePropertyId, &VARIANT::from(*name))
            .ok()?;
        cond = api.CreateOrCondition(&cond, &property).ok()?;
    }
    let items = root.FindAll(TreeScope_Descendants, &cond).ok()?;
    for i in 0..items.Length().ok()? {
        let e = items.GetElement(i).ok()?;
        let kind = e.CurrentControlType().ok()?;
        if (if text {
            kind == UIA_TextControlTypeId
        } else {
            kind == UIA_ButtonControlTypeId || kind == UIA_MenuItemControlTypeId
        }) && e.CurrentIsEnabled().ok()?.as_bool()
            && !e.CurrentIsOffscreen().ok()?.as_bool()
        {
            return Some(e);
        }
    }
    None
}

unsafe fn button(
    api: &IUIAutomation,
    root: &IUIAutomationElement,
    names: &[&str],
) -> Option<IUIAutomationElement> {
    visible_named(api, root, names, false)
}

unsafe fn active(api: &IUIAutomation, root: &IUIAutomationElement) -> bool {
    button(api, root, ACTIVE).is_some()
        || (visible_named(api, root, &["Dans ce Jam", "In this Jam"], true).is_some()
            && button(api, root, &["Inviter", "Invite"]).is_some())
}

unsafe fn invoke(e: &IUIAutomationElement, h: HWND) -> bool {
    if spotify_window() != Some(h) {
        return false;
    }
    if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
        return p.Invoke().is_ok();
    }
    if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(
        UIA_LegacyIAccessiblePatternId,
    ) {
        return p.DoDefaultAction().is_ok();
    }
    false
}

// Seuls les contrôles nommés du client Spotify au premier plan sont éligibles.
// Ne jamais envoyer de touches globales, de clics par coordonnées ni d'invitation.
unsafe fn run(api: &IUIAutomation, title: &str) -> &'static str {
    let start = Instant::now();
    let mut seen = None;
    let mut opened_at: Option<Instant> = None;
    let mut tried_create = false;
    let mut tried_connect = false;
    let mut sent = false;
    let mut deadline = start + Duration::from_secs(12);
    let mut tried_menu = false;
    while Instant::now() < deadline {
        thread::sleep(Duration::from_millis(450));
        let Some(h) = spotify_window() else {
            if seen.is_some() {
                break;
            }
            continue;
        };
        if seen.is_some_and(|prev| prev != h) {
            break;
        }
        seen = Some(h);
        let Ok(root) = api.ElementFromHandle(windows::Win32::Foundation::HWND(h)) else {
            continue;
        };
        if active(api, &root) {
            return status(sent, true);
        }
        // Après l'envoi, observation uniquement, même si le menu reste ouvert.
        if sent {
            continue;
        }
        if let Some(e) = button(api, &root, START) {
            if !invoke(&e, h) {
                return tr(MANUAL);
            }
            sent = true;
            deadline = Instant::now() + Duration::from_secs(5);
            continue;
        }
        if opened_at.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
            continue;
        }
        if !tried_create && !tried_connect && !tried_menu {
            if let Some(e) = button(api, &root, CREATE) {
                tried_create = true;
                if invoke(&e, h) {
                    opened_at = Some(Instant::now());
                    continue;
                }
            }
        }
        if !tried_menu && !tried_connect {
            if let Some(e) = button(api, &root, CONNECT) {
                tried_connect = true;
                if invoke(&e, h) {
                    opened_at = Some(Instant::now());
                    continue;
                }
            }
        }
        // Certaines versions n'affichent la commande que dans le menu du morceau.
        // Vérifier le nom et le type du lien avant de demander le menu natif.
        if !tried_menu && !title.is_empty() && start.elapsed() > Duration::from_secs(3) {
            if let Some(link) = track_link(api, &root, title) {
                tried_menu = true;
                if spotify_window() != Some(h) {
                    break;
                }
                if link.ShowContextMenu().is_ok() {
                    continue;
                }
            }
        }
    }
    status(sent, false)
}

unsafe fn track_link(
    api: &IUIAutomation,
    root: &IUIAutomationElement,
    title: &str,
) -> Option<IUIAutomationElement3> {
    let name = api
        .CreatePropertyCondition(UIA_NamePropertyId, &VARIANT::from(title))
        .ok()?;
    let hyperlinks = api
        .CreatePropertyCondition(
            UIA_ControlTypePropertyId,
            &VARIANT::from(UIA_HyperlinkControlTypeId.0),
        )
        .ok()?;
    let cond = api.CreateAndCondition(&name, &hyperlinks).ok()?;
    let links = root.FindAll(TreeScope_Descendants, &cond).ok()?;
    for i in 0..links.Length().ok()? {
        let link = links.GetElement(i).ok()?;
        if !link.CurrentIsOffscreen().ok()?.as_bool() && link.CurrentIsEnabled().ok()?.as_bool() {
            return link.cast().ok();
        }
    }
    None
}
