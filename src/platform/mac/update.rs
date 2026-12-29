//! Remplacement de l'app par une version téléchargée.
//!
//! La nouvelle app est préparée à côté de l'actuelle, sous un nom caché, puis les
//! deux échangent leur nom : le nom caché désigne alors la sauvegarde.
use crate::langue::{a_traduire, tr};
use std::{
    ffi::{c_void, CString, OsStr},
    fs, io,
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, PermissionsExt},
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
    thread::sleep,
    time::{Duration, Instant, SystemTime},
};

pub const ASSET: &str = "Spotilight.dmg";
const ID: &str = "local.sillage.mac";
const EXE: &str = "Contents/MacOS/Sillage";
const HIDDEN: &str = ".Spotilight-maj.app";
/// Un reste plus récent peut encore servir de sauvegarde.
const OLD: Duration = Duration::from_secs(600);

const MOVE: &str =
    a_traduire("Glisse d’abord Spotilight dans Applications, puis ouvre-la depuis ce dossier.");
const LOCKED: &str = a_traduire(
    "Ton compte ne peut pas modifier Spotilight à cet endroit. Glisse-la dans un dossier à toi, puis rouvre-la.",
);
const UNREADABLE: &str = a_traduire("Impossible d’ouvrir la mise à jour téléchargée. Réessaie.");
const COPY: &str =
    a_traduire("Impossible de copier la nouvelle version. Vérifie l’espace libre, puis réessaie.");
const INVALID: &str =
    a_traduire("La nouvelle version n’a pas passé les contrôles. Spotilight n’a pas été modifiée.");

extern "C" {
    fn access(path: *const i8, mode: i32) -> i32;
    fn renamex_np(from: *const i8, to: *const i8, flags: u32) -> i32;
    fn proc_listallpids(pids: *mut c_void, bytes: i32) -> i32;
    fn proc_pidpath(pid: i32, path: *mut c_void, bytes: u32) -> i32;
}

/// App dont la nouvelle version est prête.
static READY: Mutex<Option<PathBuf>> = Mutex::new(None);

fn c_path(path: &Path) -> io::Result<CString> {
    Ok(CString::new(path.as_os_str().as_bytes())?)
}
/// Paquet `.app` qui contient cet exécutable.
fn bundle_of(exe: &Path) -> Option<&Path> {
    let app = exe.ancestors().nth(3)?;
    (app.extension()? == "app" && exe.parent()? == app.join("Contents/MacOS")).then_some(app)
}
fn bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    bundle_of(&exe).map(Path::to_owned)
}
fn blocked(app: Option<&Path>) -> Option<&'static str> {
    let Some(app) = app.filter(|a| !a.to_string_lossy().contains("/AppTranslocation/")) else {
        return Some(MOVE);
    };
    for path in [app.parent()?, app] {
        // W_OK. Un DMG ouvert est un volume en lecture seule.
        if c_path(path).is_ok_and(|p| unsafe { access(p.as_ptr(), 2) } != 0) {
            let error = io::Error::last_os_error().kind();
            return Some(if error == io::ErrorKind::ReadOnlyFilesystem {
                MOVE
            } else {
                LOCKED
            });
        }
    }
    None
}
/// Raison, déjà traduite, qui empêche de remplacer l'app là où elle est.
pub fn obstacle() -> Option<&'static str> {
    blocked(bundle().as_deref()).map(tr)
}

/// Sortie d'un outil de macOS, s'il réussit.
fn tool(program: &str, args: &[&OsStr]) -> Option<String> {
    let out = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}
fn remove(path: &Path) {
    let _ = fs::remove_dir_all(path);
}
/// Dossier privé où l'image disque est écrite et montée.
struct Disk(PathBuf);
impl Disk {
    fn open(package: &[u8]) -> Option<Self> {
        let mut n = [0; 8];
        getrandom::fill(&mut n).ok()?;
        let name = format!("Spotilight-{:016x}", u64::from_ne_bytes(n));
        let disk = Self(std::env::temp_dir().join(name));
        fs::DirBuilder::new().mode(0o700).create(&disk.0).ok()?;
        fs::create_dir(disk.mount()).ok()?;
        let file = disk.0.join(ASSET);
        fs::write(&file, package).ok()?;
        tool(
            "/usr/bin/hdiutil",
            &[
                "attach".as_ref(),
                "-nobrowse".as_ref(),
                "-readonly".as_ref(),
                "-noautoopen".as_ref(),
                "-mountpoint".as_ref(),
                disk.mount().as_os_str(),
                file.as_os_str(),
            ],
        )?;
        Some(disk)
    }
    fn mount(&self) -> PathBuf {
        self.0.join("volume")
    }
    fn app(&self) -> Option<PathBuf> {
        fs::read_dir(self.mount())
            .ok()?
            .flatten()
            .find(|e| {
                e.path().extension() == Some("app".as_ref())
                    && e.file_type().is_ok_and(|t| t.is_dir())
            })
            .map(|e| e.path())
    }
}
impl Drop for Disk {
    fn drop(&mut self) {
        let mount = self.mount();
        let detach = |force: &[&str]| {
            let mut args: Vec<&OsStr> = vec!["detach".as_ref(), mount.as_os_str()];
            args.extend(force.iter().map(OsStr::new));
            tool("/usr/bin/hdiutil", &args).is_some()
        };
        // Sans effet si l'image n'a pas pu être montée.
        let _ = detach(&[]) || detach(&["-force"]);
        remove(&self.0);
    }
}

fn valid(app: &Path, version: &str) -> bool {
    let plist = app.join("Contents/Info.plist");
    let value = |key: &str| {
        let args = ["-extract", key, "raw", "-o", "-"].map(OsStr::new);
        tool(
            "/usr/bin/plutil",
            &[&args[..], &[plist.as_os_str()]].concat(),
        )
    };
    let sign = ["--verify", "--deep", "--strict"].map(OsStr::new);
    fs::symlink_metadata(app.join(EXE))
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o100 != 0)
        && value("CFBundleExecutable").as_deref() == Some("Sillage")
        && value("CFBundleIdentifier").as_deref() == Some(ID)
        && value("CFBundleShortVersionString").as_deref() == Some(version)
        && tool(
            "/usr/bin/codesign",
            &[&sign[..], &[app.as_os_str()]].concat(),
        )
        .is_some()
}
/// Date du dossier, lue par `cleanup`.
fn touch(app: &Path) -> io::Result<()> {
    fs::File::open(app)?.set_modified(SystemTime::now())
}
fn stage(app: &Path, package: &[u8], version: &str) -> Result<(), &'static str> {
    let new = app.with_file_name(HIDDEN);
    remove(&new);
    let disk = Disk::open(package).ok_or(UNREADABLE)?;
    let source = disk.app().ok_or(UNREADABLE)?;
    let copied = tool("/usr/bin/ditto", &[source.as_os_str(), new.as_os_str()]).is_some()
        && touch(&new).is_ok();
    let result = match copied {
        false => Err(COPY),
        true if !valid(&new, version) => Err(INVALID),
        true => Ok(()),
    };
    if result.is_err() {
        remove(&new);
    }
    result
}
/// Thread de travail. `package` est déjà vérifié (SHA-256). Prépare et contrôle la
/// nouvelle app à côté de l'actuelle, sans toucher à celle-ci.
pub fn prepare(package: &[u8], version: &str) -> Result<(), String> {
    let app = bundle();
    if let Some(reason) = blocked(app.as_deref()) {
        return Err(tr(reason).into());
    }
    let app = app.ok_or(tr(MOVE))?;
    stage(&app, package, version).map_err(tr)?;
    *READY.lock().unwrap() = Some(app);
    Ok(())
}
/// `finish` a une nouvelle version à installer.
pub fn ready() -> bool {
    READY.lock().unwrap().is_some()
}

/// Échange deux dossiers voisins, en une seule opération sur un disque APFS.
fn swap(app: &Path, other: &Path) -> io::Result<()> {
    let (a, b) = (c_path(app)?, c_path(other)?);
    // RENAME_SWAP
    if unsafe { renamex_np(a.as_ptr(), b.as_ptr(), 2) } == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    if error.kind() != io::ErrorKind::Unsupported {
        return Err(error);
    }
    let aside = app.with_file_name(".Spotilight-echange.app");
    fs::rename(app, &aside)?;
    if let Err(e) = fs::rename(other, app) {
        fs::rename(&aside, app)?;
        return Err(e);
    }
    fs::rename(aside, other)
}
fn open(app: &Path) -> Command {
    let mut open = Command::new("/usr/bin/open");
    open.arg("-n");
    // Les essais gardent leur dossier personnel séparé.
    #[cfg(any(test, feature = "mesures"))]
    if let Ok(home) = std::env::var("HOME") {
        open.arg("--env").arg(format!("HOME={home}"));
    }
    open.arg(app).stdin(Stdio::null());
    open
}
/// Processus dont l'exécutable est à ce chemin.
fn running(exe: &Path) -> Vec<i32> {
    let mut pids = vec![0i32; 16384];
    let n = unsafe { proc_listallpids(pids.as_mut_ptr().cast(), (pids.len() * 4) as i32) };
    pids.truncate(n.max(0) as usize);
    pids.retain(|&pid| {
        let mut path = [0u8; 4096];
        let n = unsafe { proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32) };
        n > 0 && &path[..n as usize] == exe.as_os_str().as_bytes()
    });
    pids
}
/// Ouvre l'app : elle a vingt secondes pour apparaître et doit tenir cinq secondes.
fn holds(app: &Path) -> bool {
    let exe = app.join(EXE);
    let before = running(&exe);
    let Ok(mut opener) = open(app).spawn() else {
        return false;
    };
    let begin = Instant::now();
    let mut seen: Option<(i32, Instant)> = None;
    loop {
        sleep(Duration::from_millis(50));
        let refused = matches!(opener.try_wait(), Ok(Some(s)) if !s.success());
        let now = running(&exe);
        match seen {
            Some((pid, _)) if !now.contains(&pid) => return false,
            Some((_, since)) if since.elapsed() > Duration::from_secs(5) => return true,
            Some(_) => {}
            None if refused || begin.elapsed() > Duration::from_secs(20) => {
                let _ = opener.kill();
                return false;
            }
            None => {
                let new = now.into_iter().find(|pid| !before.contains(pid));
                seen = new.map(|pid| (pid, Instant::now()));
            }
        }
    }
}
/// Vrai si la nouvelle version est en place et tient.
fn replace(app: &Path) -> bool {
    let other = app.with_file_name(HIDDEN);
    // L'ancienne reçoit la date du jour : la nouvelle ne l'effacera pas en s'ouvrant.
    let swapped = touch(app).and_then(|()| swap(app, &other)).is_ok();
    let kept = swapped && holds(app);
    if !kept {
        // Sans retour possible, la nouvelle reste en place et l'ancienne à côté.
        if swapped && swap(app, &other).is_err() {
            return false;
        }
        let _ = open(app).status();
    }
    remove(&other);
    kept
}
/// Après la fermeture de la fenêtre : si `prepare` a réussi, échange les deux
/// apps, ouvre la nouvelle et la surveille. Si elle ne tient pas, remet l'ancienne.
pub fn finish() {
    let app = READY.lock().unwrap().take();
    if let Some(app) = app {
        replace(&app);
    }
}

fn clean(app: &Path) {
    let rest = app.with_file_name(HIDDEN);
    let old = fs::symlink_metadata(&rest)
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().is_ok_and(|age| age > OLD));
    if old && app.join(EXE).is_file() {
        remove(&rest);
    }
}
/// Au démarrage : efface les restes d'une mise à jour passée.
pub fn cleanup() {
    if let Some(app) = bundle() {
        clean(&app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Folder(PathBuf);
    impl Folder {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir()
                .canonicalize()
                .unwrap()
                .join(format!("sillage-maj-{name}-{}", std::process::id()));
            remove(&dir);
            for app in ["Mon app.app", HIDDEN] {
                let exe = dir.join(app).join(EXE);
                fs::create_dir_all(exe.parent().unwrap()).unwrap();
                fs::write(exe, app).unwrap();
            }
            Self(dir)
        }
        fn app(&self) -> PathBuf {
            self.0.join("Mon app.app")
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            remove(&self.0);
        }
    }
    #[test]
    fn places_where_the_app_cannot_be_replaced() {
        let dir = Folder::new("lieux");
        let app = dir.app();
        assert_eq!(bundle_of(&app.join(EXE)), Some(app.as_path()));
        assert_eq!(bundle_of(Path::new("/a/target/debug/sillage")), None);
        assert_eq!(blocked(Some(&app)), None);
        assert_eq!(blocked(None), Some(MOVE));
        let moved = Path::new("/private/var/AppTranslocation/X/d/Spotilight.app");
        assert_eq!(blocked(Some(moved)), Some(MOVE));
        fs::set_permissions(&dir.0, fs::Permissions::from_mode(0o500)).unwrap();
        let reason = blocked(Some(&app));
        fs::set_permissions(&dir.0, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(reason, Some(LOCKED));
    }
    #[test]
    fn swapping_keeps_both_apps() {
        let dir = Folder::new("echange");
        let (app, other) = (dir.app(), dir.0.join(HIDDEN));
        swap(&app, &other).unwrap();
        assert_eq!(fs::read_to_string(app.join(EXE)).unwrap(), HIDDEN);
        assert_eq!(fs::read_to_string(other.join(EXE)).unwrap(), "Mon app.app");
        remove(&other);
        assert!(swap(&app, &other).is_err() && app.join(EXE).is_file());
    }
    #[test]
    fn only_old_leftovers_are_removed() {
        let dir = Folder::new("restes");
        let rest = dir.0.join(HIDDEN);
        clean(&dir.app());
        assert!(rest.exists());
        let past = SystemTime::now() - OLD - Duration::from_secs(5);
        fs::File::open(&rest).unwrap().set_modified(past).unwrap();
        clean(&dir.app());
        assert!(!rest.exists() && dir.app().exists());
    }
    #[test]
    fn unreadable_package_leaves_the_app_alone() {
        let dir = Folder::new("illisible");
        assert_eq!(stage(&dir.app(), b"pas un DMG", "1.0.0"), Err(UNREADABLE));
        assert!(!dir.0.join(HIDDEN).exists() && dir.app().join(EXE).is_file());
    }
    /// SILLAGE_MAJ_APP, _DMG et _VERSION, avec un HOME d'essai.
    #[test]
    #[ignore = "Remplace et ouvre une vraie app d'essai"]
    fn real_update() {
        let var = |name: &str| std::env::var(format!("SILLAGE_MAJ_{name}")).unwrap();
        let app = PathBuf::from(var("APP")).canonicalize().unwrap();
        stage(&app, &fs::read(var("DMG")).unwrap(), &var("VERSION")).unwrap();
        let begin = Instant::now();
        let kept = replace(&app);
        println!("gardée : {kept}, en {:?}", begin.elapsed());
        println!("processus : {:?}", running(&app.join(EXE)));
        assert!(!app.with_file_name(HIDDEN).exists());
        assert_eq!(kept, var("ATTENDU") == "oui");
    }
}
