//! Dossiers, processus Soloist et mémoire sous Windows.
use std::{
    env,
    os::windows::{io::AsRawHandle, process::CommandExt},
    path::PathBuf,
    process::{Child, Command},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE},
    System::{
        Diagnostics::ToolHelp::*,
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::{
            GetCurrentProcess, OpenProcess, CREATE_NO_WINDOW, PROCESS_QUERY_LIMITED_INFORMATION,
            PROCESS_VM_READ,
        },
    },
};

pub const SOLOIST: &str = "soloist.exe";
pub fn home() -> PathBuf {
    PathBuf::from(env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA")).join("Sillage")
}
/// Profils de Spotify Desktop, lus sans jamais être modifiés.
pub fn spotify_users() -> Option<PathBuf> {
    Some(PathBuf::from(env::var_os("LOCALAPPDATA")?).join("Spotify/Users"))
}
fn powershell() -> Option<PathBuf> {
    let root = PathBuf::from(env::var_os("SystemRoot")?);
    Some(root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
}
pub fn hide_console(cmd: &mut Command) {
    cmd.creation_flags(CREATE_NO_WINDOW);
}
/// Installateur PowerShell intégré, sans texte venu du réseau ou du presse-papiers.
pub fn install_soloist() -> bool {
    let Some(shell) = powershell() else {
        return false;
    };
    let script = format!(
        "& {{\n{}\n}} -FromSillage",
        include_str!("../../../Installer-Soloist.ps1")
    );
    Command::new(shell)
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}
pub fn child_ram(child: &Child) -> usize {
    ram(child.as_raw_handle()) + helper_ram(child.id())
}
pub fn app_ram() -> usize {
    ram(unsafe { GetCurrentProcess() })
}

fn ram(handle: HANDLE) -> usize {
    let mut info = PROCESS_MEMORY_COUNTERS::default();
    let size = std::mem::size_of_val(&info) as u32;
    info.cb = size;
    unsafe {
        K32GetProcessMemoryInfo(handle, &mut info, size);
    }
    info.WorkingSetSize
}

// Soloist peut créer un second processus soloist.exe. Ne compter que les enfants
// directs de notre propre moteur, jamais les autres sessions du même utilisateur.
pub fn helper_pids(parent: u32) -> Vec<u32> {
    let mut ids = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return ids;
        }
        let mut row = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ok = Process32FirstW(snap, &mut row);
        while ok != 0 {
            if row.th32ParentProcessID == parent {
                let end = row
                    .szExeFile
                    .iter()
                    .position(|&b| b == 0)
                    .unwrap_or(row.szExeFile.len());
                if String::from_utf16_lossy(&row.szExeFile[..end])
                    .eq_ignore_ascii_case("soloist.exe")
                {
                    ids.push(row.th32ProcessID);
                }
            }
            ok = Process32NextW(snap, &mut row);
        }
        CloseHandle(snap);
    }
    ids
}
fn helper_ram(parent: u32) -> usize {
    let mut total = 0;
    for pid in helper_pids(parent) {
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, 0, pid);
            if !handle.is_null() {
                total += ram(handle);
                CloseHandle(handle);
            }
        }
    }
    total
}
