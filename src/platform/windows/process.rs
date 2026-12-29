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
        JobObjects::*,
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::{
            GetCurrentProcess, OpenProcess, TerminateProcess, WaitForSingleObject,
            CREATE_NO_WINDOW, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
            PROCESS_TERMINATE, PROCESS_VM_READ,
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
    processes()
        .into_iter()
        .filter(|p| p.parent == parent && p.soloist)
        .map(|p| p.id)
        .collect()
}
/// Arrête Soloist même si l'app plante ou est tuée : Windows ferme alors cet
/// objet, et avec lui les processus qu'il contient.
pub struct Guard(HANDLE);
impl Guard {
    pub fn new(child: &Child) -> Option<Self> {
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return None;
            }
            let guard = Self(job);
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let size = std::mem::size_of_val(&info) as u32;
            let set = SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                size,
            );
            (set != 0 && AssignProcessToJobObject(job, child.as_raw_handle()) != 0).then_some(guard)
        }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}
struct Process {
    id: u32,
    parent: u32,
    soloist: bool,
}
/// Arrête un Soloist resté seul, dont le Spotilight a planté, ou le nôtre en
/// quittant. Un Soloist lancé par un autre programme encore ouvert est laissé.
pub fn stop_leftover(pid: u32) {
    let all = processes();
    let Some(p) = all.iter().find(|p| p.id == pid && p.soloist) else {
        return;
    };
    if p.parent != std::process::id() && all.iter().any(|q| q.id == p.parent) {
        return;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, 0, pid);
        if !handle.is_null() {
            if TerminateProcess(handle, 1) != 0 {
                WaitForSingleObject(handle, 1000);
            }
            CloseHandle(handle);
        }
    }
}
fn processes() -> Vec<Process> {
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
            let end = row
                .szExeFile
                .iter()
                .position(|&b| b == 0)
                .unwrap_or(row.szExeFile.len());
            ids.push(Process {
                id: row.th32ProcessID,
                parent: row.th32ParentProcessID,
                soloist: String::from_utf16_lossy(&row.szExeFile[..end])
                    .eq_ignore_ascii_case(SOLOIST),
            });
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_engine_stops_when_the_app_dies() {
        let mut engine = Command::new("ping")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let guard = Guard::new(&engine).expect("objet de travail");
        // Un autre programme n'est pas un Soloist resté seul.
        stop_leftover(engine.id());
        assert!(engine.try_wait().unwrap().is_none());
        // Windows ferme l'objet de la même façon quand l'app est tuée.
        let start = std::time::Instant::now();
        drop(guard);
        engine.wait().unwrap();
        assert!(start.elapsed().as_secs() < 10);
    }
}
