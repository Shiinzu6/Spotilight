//! Dossiers, processus Soloist et mémoire sous macOS.
use crate::langue::tr;
use std::{
    ffi::c_void,
    fs, io,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};

pub const SOLOIST: &str = "soloist";
const SUPPORT: &str = "Library/Application Support";

extern "C" {
    fn proc_listchildpids(parent: i32, out: *mut c_void, size: i32) -> i32;
    fn proc_name(pid: i32, out: *mut c_void, size: u32) -> i32;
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

fn quoted(p: &Path) -> String {
    format!("'{}'", p.to_string_lossy().replace('\'', r"'\''"))
}
/// La clé est saisie dans Terminal, directement dans le processus officiel.
/// L'enfant renvoyé attend seulement le code de sortie de Soloist.
pub fn setup_key(data: &Path) -> io::Result<Child> {
    let dir = home();
    let (script, status) = (dir.join("Configurer Soloist.command"), dir.join("cle.etat"));
    let _ = fs::remove_file(&status);
    fs::write(
        &script,
        format!(
            "#!/bin/sh\nclear\ncd {}\n{} setup-api-key --data-dir {}\necho $? > {}\n\
             echo\necho {}\n",
            quoted(&dir),
            quoted(&crate::engine::binary()),
            quoted(data),
            quoted(&status),
            quoted(Path::new(tr(
                "Tu peux fermer cette fenêtre et revenir dans Spotilight."
            ))),
        ),
    )?;
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700))?;
    if !Command::new("/usr/bin/open")
        .args(["-a", "Terminal"])
        .arg(&script)
        .status()?
        .success()
    {
        return Err(io::Error::other(tr("Terminal indisponible")));
    }
    // Dix minutes pour saisir la clé, puis abandon.
    Command::new("/bin/sh")
        .args([
            "-c",
            "i=0; while [ ! -s \"$1\" ]; do i=$((i+1)); [ $i -gt 1200 ] && exit 1; sleep 0.5; done; exit \"$(cat \"$1\")\"",
            "sillage",
        ])
        .arg(&status)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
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
        .filter(|&&pid| {
            let mut name = [0u8; 64];
            let n = unsafe { proc_name(pid, name.as_mut_ptr().cast(), 64) };
            pid > 0 && name[..n.clamp(0, 64) as usize].starts_with(SOLOIST.as_bytes())
        })
        .map(|&pid| pid as u32)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn memory_and_quotes() {
        assert!(app_ram() > 1_000_000);
        assert_eq!(ram(u32::MAX), 0);
        assert!(helper_pids(std::process::id()).is_empty());
        assert_eq!(quoted(Path::new("/a b/l'été")), r"'/a b/l'\''été'");
    }
}
