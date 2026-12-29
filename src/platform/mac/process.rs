//! Dossiers, processus Soloist et mémoire sous macOS.
use std::{
    ffi::c_void,
    os::unix::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
};

pub const SOLOIST: &str = "soloist";
const SUPPORT: &str = "Library/Application Support";

extern "C" {
    fn proc_listchildpids(parent: i32, out: *mut c_void, size: i32) -> i32;
    fn proc_name(pid: i32, out: *mut c_void, size: u32) -> i32;
    fn proc_pidinfo(pid: i32, flavor: i32, arg: u64, out: *mut c_void, size: i32) -> i32;
    fn kill(pid: i32, signal: i32) -> i32;
    fn proc_pid_rusage(pid: i32, flavor: i32, out: *mut c_void) -> i32;
}

pub fn home() -> PathBuf {
    std::env::home_dir()
        .expect("HOME")
        .join(SUPPORT)
        .join("Sillage")
}
/// Profils de Spotify Desktop, lus sans jamais être modifiés.
pub fn spotify_users() -> Option<PathBuf> {
    Some(
        std::env::home_dir()?
            .join(SUPPORT)
            .join("Spotify/PersistentCache/Users"),
    )
}

pub fn hide_console(_: &mut Command) {}
/// Installateur intégré, sans texte venu du réseau ou du presse-papiers.
pub fn install_soloist() -> bool {
    Command::new("/bin/sh")
        .args([
            "-c",
            include_str!("../../../Installer-Soloist.sh"),
            "sillage",
            "-FromSillage",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

pub fn child_ram(child: &Child) -> usize {
    let pid = child.id();
    ram(pid) + helper_pids(pid).into_iter().map(ram).sum::<usize>()
}
pub fn app_ram() -> usize {
    ram(std::process::id())
}
/// Empreinte mémoire, la valeur affichée par le Moniteur d'activité.
fn ram(pid: u32) -> usize {
    #[repr(C)]
    #[derive(Default)]
    struct Usage {
        uuid: [u8; 16],
        times: [u64; 5],
        wired: u64,
        resident: u64,
        footprint: u64,
        dates: [u64; 2],
    }
    let mut usage = Usage::default();
    let ok = unsafe { proc_pid_rusage(pid as i32, 0, (&raw mut usage).cast()) };
    if ok == 0 {
        usage.footprint as usize
    } else {
        0
    }
}
// Ne compter que les enfants directs de notre propre moteur.
pub fn helper_pids(parent: u32) -> Vec<u32> {
    let mut pids = [0i32; 64];
    let n = unsafe {
        proc_listchildpids(
            parent as i32,
            pids.as_mut_ptr().cast(),
            size_of_val(&pids) as i32,
        )
    };
    pids.iter()
        .take(n.clamp(0, 64) as usize)
        .filter(|&&pid| pid > 0 && soloist(pid))
        .map(|&pid| pid as u32)
        .collect()
}
fn soloist(pid: i32) -> bool {
    let mut name = [0u8; 64];
    let n = unsafe { proc_name(pid, name.as_mut_ptr().cast(), 64) };
    name[..n.clamp(0, 64) as usize].starts_with(SOLOIST.as_bytes())
}
fn parent(pid: i32) -> Option<u32> {
    // PROC_PIDTBSDINFO : le parent est le cinquième champ de `proc_bsdinfo`.
    let mut info = [0u32; 34];
    let size = size_of_val(&info) as i32;
    let n = unsafe { proc_pidinfo(pid, 3, 0, info.as_mut_ptr().cast(), size) };
    (n == size).then_some(info[4])
}
/// Arrête Soloist même si l'app plante ou est tuée : sa mort ferme le tube, et
/// ce petit processus, qui n'attend que cela, arrête alors le moteur.
pub struct Guard(Child);
impl Guard {
    pub fn new(child: &Child) -> Option<Self> {
        Command::new("/bin/sh")
            .args(["-c", "read -r _; kill -9 \"$1\"", "spotilight"])
            .arg(child.id().to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .ok()
            .map(Self)
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        // Avant de fermer le tube : le moteur est déjà arrêté, son numéro peut resservir.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
/// Arrête un Soloist resté seul, dont le Spotilight a planté, ou le nôtre en
/// quittant. Un Soloist lancé par un autre programme encore ouvert est laissé.
pub fn stop_leftover(pid: u32) {
    let Some(pid) = i32::try_from(pid).ok().filter(|&p| p > 1) else {
        return;
    };
    let ours = || soloist(pid) && parent(pid).is_some_and(|p| p == 1 || p == std::process::id());
    if ours() && unsafe { kill(pid, 9) } == 0 {
        for _ in 0..100 {
            if !ours() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_engine_stops_when_the_app_dies() {
        use std::os::unix::process::ExitStatusExt;
        let sleep = || Command::new("/bin/sleep").arg("30").spawn().unwrap();
        let mut engine = sleep();
        let mut guard = Guard::new(&engine).unwrap();
        // Un autre programme n'est pas un Soloist resté seul.
        stop_leftover(engine.id());
        assert!(engine.try_wait().unwrap().is_none());
        // La mort de l'app ferme son bout du tube.
        drop(guard.0.stdin.take());
        assert_eq!(engine.wait().unwrap().signal(), Some(9));
        // Une fermeture normale ne tue rien d'autre.
        let mut engine = sleep();
        drop(Guard::new(&engine));
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(engine.try_wait().unwrap().is_none());
        engine.kill().unwrap();
        engine.wait().unwrap();
    }
    #[test]
    fn memory() {
        assert!(app_ram() > 1_000_000);
        assert_eq!(ram(u32::MAX), 0);
        assert!(helper_pids(std::process::id()).is_empty());
    }
}
