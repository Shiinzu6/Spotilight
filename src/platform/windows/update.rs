//! Remplacement de l'app par une version téléchargée.
//! À côté de `Spotilight.exe` : `.nouvelle.exe` (préparée) puis `.ancienne.exe` (sauvegarde).
use crate::langue::{a_traduire, tr};
use crate::ui::wide;
use std::{
    env,
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::windows::{ffi::OsStringExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    ptr::null,
    sync::Mutex,
    thread::{self, sleep},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    System::{SystemInformation::GetSystemDirectoryW, Threading::CREATE_NO_WINDOW},
    UI::WindowsAndMessaging::FindWindowW,
};

pub const ASSET: &str = "Spotilight-Windows.zip";
const MEMBER: &str = "Spotilight/Spotilight.exe";
const PLACE: &str =
    a_traduire("Place d’abord Spotilight dans un dossier à toi, puis ouvre-la depuis ce dossier.");
const FAILED: &str = a_traduire("Impossible de préparer la mise à jour. Réessaie plus tard.");
const INVALID: &str = a_traduire("Le fichier reçu n’est pas la version attendue de Spotilight.");
/// Durée pendant laquelle la nouvelle app doit rester ouverte.
const ALIVE: Duration = Duration::from_secs(5);

/// Exe à remplacer, une fois la nouvelle app prête. Reste verrouillé pendant
/// l'échange, pour que le nettoyage différé ne s'en mêle pas.
static READY: Mutex<Option<PathBuf>> = Mutex::new(None);

fn new_path(exe: &Path) -> PathBuf {
    exe.with_extension("nouvelle.exe")
}
fn old_path(exe: &Path) -> PathBuf {
    exe.with_extension("ancienne.exe")
}

/// Raison, déjà traduite, qui empêche de remplacer l'app là où elle est.
pub fn obstacle() -> Option<&'static str> {
    let usable = env::current_exe().is_ok_and(|exe| {
        exe.parent()
            .is_some_and(|folder| !temporary(folder) && writable(folder))
    });
    (!usable).then(|| tr(PLACE))
}
/// Un exe ouvert depuis l'intérieur d'un zip est copié dans le dossier temporaire.
fn temporary(folder: &Path) -> bool {
    // Chemins réels : TEMP est parfois écrit en noms courts (« PRENOM~1 »).
    match (folder.canonicalize(), env::temp_dir().canonicalize()) {
        (Ok(folder), Ok(temp)) => folder.starts_with(temp),
        _ => false,
    }
}
fn writable(folder: &Path) -> bool {
    let Ok(n) = getrandom::u64() else {
        return false;
    };
    let probe = folder.join(format!("spotilight-essai-{n:x}.tmp"));
    let created = OpenOptions::new().write(true).create_new(true).open(&probe);
    created.is_ok() && {
        drop(created);
        retry(|| fs::remove_file(&probe))
    }
}

/// Thread de travail. `package` est déjà vérifié (SHA-256). Prépare et contrôle la
/// nouvelle app à côté de l'actuelle, sans toucher à celle-ci.
pub fn prepare(package: &[u8], version: &str) -> Result<(), String> {
    if let Some(reason) = obstacle() {
        return Err(reason.into());
    }
    let exe = env::current_exe().map_err(|_| tr(FAILED))?;
    prepare_at(&exe, package, version)?;
    *READY.lock().map_err(|_| tr(FAILED))? = Some(exe);
    Ok(())
}
fn prepare_at(exe: &Path, package: &[u8], version: &str) -> Result<(), &'static str> {
    let bytes = extract(package).map_err(|_| tr(FAILED))?;
    if !valid(&bytes, version) {
        return Err(tr(INVALID));
    }
    let new = new_path(exe);
    // Relue après écriture : un antivirus a pu la retirer.
    let written = File::create(&new)
        .and_then(|mut f| f.write_all(&bytes).and_then(|_| f.sync_all()))
        .and_then(|_| fs::read(&new));
    if written.is_ok_and(|copy| copy == bytes) {
        return Ok(());
    }
    retry(|| fs::remove_file(&new));
    Err(tr(FAILED))
}
/// Seul l'exe est extrait, dans un dossier temporaire à nous, toujours effacé.
fn extract(package: &[u8]) -> io::Result<Vec<u8>> {
    let n = getrandom::u64().map_err(|_| io::ErrorKind::Other)?;
    let folder = env::temp_dir().join(format!("spotilight-maj-{n:x}"));
    fs::create_dir(&folder)?;
    let result = (|| {
        fs::write(folder.join("paquet.zip"), package)?;
        // Noms relatifs : tar lit mal certains chemins accentués.
        let mut tar = Command::new(system()?.join("tar.exe"))
            .args(["-xf", "paquet.zip", MEMBER])
            .current_dir(&folder)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        match wait(&mut tar, Duration::from_secs(60)) {
            Some(status) if status.success() => fs::read(folder.join(MEMBER)),
            Some(_) => Err(io::ErrorKind::InvalidData.into()),
            None => {
                let _ = tar.kill().and_then(|_| tar.wait());
                Err(io::ErrorKind::TimedOut.into())
            }
        }
    })();
    retry(|| fs::remove_dir_all(&folder));
    result
}
/// Dossier System32 donné par Windows, sans passer par les variables d'environnement.
fn system() -> io::Result<PathBuf> {
    let mut buffer = [0u16; 260];
    let n = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    if n == 0 || n >= buffer.len() {
        return Err(io::Error::last_os_error());
    }
    Ok(OsString::from_wide(&buffer[..n]).into())
}

/// Programme Windows x64 de taille plausible, portant exactement `version`.
fn valid(exe: &[u8], version: &str) -> bool {
    let header = exe
        .get(0x3c..0x40)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
        .and_then(|at| exe.get(at..)?.get(..26));
    (1_000_000..100_000_000).contains(&exe.len())
        && exe.starts_with(b"MZ")
        // Signature PE, machine x64, format 64 bits.
        && header.is_some_and(|h| {
            h.starts_with(b"PE\0\0\x64\x86") && h[24..] == [0x0b, 0x02]
        })
        && has_version(exe, version)
}
/// Cherche la ressource VS_FIXEDFILEINFO dans le fichier. Passer par version.dll
/// permettrait à une DLL du même nom, posée à côté de l'app, d'être chargée.
fn has_version(exe: &[u8], version: &str) -> bool {
    let parts: Option<Vec<u16>> = version.split('.').map(|n| n.parse().ok()).collect();
    let Some([a, b, c]) = parts.as_deref() else {
        return false;
    };
    // Signature, version de la structure, puis version du fichier en deux mots.
    let mut wanted = Vec::from([0xbd, 0x04, 0xef, 0xfe, 0, 0, 1, 0]);
    for n in [b, a, &0, c] {
        wanted.extend(n.to_le_bytes());
    }
    exe.windows(wanted.len()).any(|w| w == wanted)
}

/// Après la fermeture de la fenêtre : si `prepare` a réussi, échange les deux
/// apps, ouvre la nouvelle et la surveille. Si elle ne tient pas, remet l'ancienne.
pub fn finish() {
    let Ok(ready) = READY.lock() else {
        return;
    };
    let Some(exe) = ready.as_ref() else {
        return;
    };
    if !closed() {
        // Une autre fenêtre de Spotilight est ouverte : ne rien remplacer.
        retry(|| fs::remove_file(new_path(exe)));
        return;
    }
    let args: Vec<_> = env::args_os().skip(1).collect();
    swap(exe, &args);
}
/// Attend la fin de la fenêtre, que la nouvelle app prendrait pour une instance
/// déjà ouverte, et celle de Soloist. Faux si une fenêtre reste ouverte.
fn closed() -> bool {
    let class = wide("SillageSoloistNative");
    let window = || !unsafe { FindWindowW(class.as_ptr(), null()) }.is_null();
    // Windows refuse d'ouvrir en écriture un programme en cours (erreur 32).
    let soloist = || {
        OpenOptions::new()
            .write(true)
            .open(crate::engine::binary())
            .is_err_and(|e| e.raw_os_error() == Some(32))
    };
    let start = Instant::now();
    while (window() || soloist()) && start.elapsed() < Duration::from_secs(5) {
        sleep(Duration::from_millis(100));
    }
    !window()
}
/// Rend la nouvelle app si elle tient. Sinon l'ancienne est remise et rouverte.
fn swap(exe: &Path, args: &[OsString]) -> Option<Child> {
    let (new, old) = (new_path(exe), old_path(exe));
    // Windows permet de renommer un programme en cours, pas de l'écraser.
    if !new.is_file() || !retry(|| fs::rename(exe, &old)) {
        retry(|| fs::remove_file(&new));
        let _ = launch(exe, args);
        return None;
    }
    if retry(|| fs::rename(&new, exe)) {
        if let Ok(mut child) = launch(exe, args) {
            // Même un code 0 est un échec : l'app devait rester ouverte.
            if wait(&mut child, ALIVE).is_none() {
                return Some(child);
            }
        }
    }
    // Remplace la nouvelle en une fois : le chemin n'est jamais vide.
    let back = retry(|| fs::rename(&old, exe)) || (!exe.exists() && fs::copy(&old, exe).is_ok());
    retry(|| fs::remove_file(&new));
    let _ = launch(if back { exe } else { &old }, args);
    None
}
/// Chemin complet, cité par la bibliothèque standard. Le dossier courant est
/// System32, pour qu'aucune DLL ne vienne d'un autre dossier courant.
fn launch(exe: &Path, args: &[OsString]) -> io::Result<Child> {
    Command::new(exe)
        .args(args)
        .current_dir(system()?)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}
/// Code de fin, ou rien si le processus vit encore après `limit`.
fn wait(child: &mut Child, limit: Duration) -> Option<ExitStatus> {
    let start = Instant::now();
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            return Some(status);
        }
        if start.elapsed() >= limit {
            return None;
        }
        sleep(Duration::from_millis(50));
    }
}
/// Deux secondes d'essais : un antivirus peut retenir un fichier tout neuf.
/// Un fichier déjà absent n'est pas réessayé.
fn retry(mut action: impl FnMut() -> io::Result<()>) -> bool {
    for _ in 0..10 {
        match action() {
            Ok(()) => return true,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return false,
            Err(_) => sleep(Duration::from_millis(200)),
        }
    }
    false
}

/// Au démarrage : efface les restes d'une mise à jour passée.
pub fn cleanup() {
    let Ok(exe) = env::current_exe() else {
        return;
    };
    // Tout de suite, avant qu'une nouvelle préparation puisse commencer.
    let _ = fs::remove_file(new_path(&exe));
    let old = old_path(&exe);
    if !old.exists() {
        return;
    }
    // L'ancienne app nous surveille encore : sa sauvegarde attend qu'elle ait fini.
    thread::spawn(move || {
        for _ in 0..4 {
            sleep(Duration::from_secs(30));
            // Une autre mise à jour est prête : cette sauvegarde n'est plus à nous.
            let Ok(ready) = READY.lock() else {
                return;
            };
            if ready.is_some() || fs::remove_file(&old).is_ok() || !old.exists() {
                return;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dossier d'essai avec espace et accent, effacé à la fin.
    struct Folder(PathBuf);
    impl Folder {
        fn new() -> Self {
            let n = getrandom::u64().unwrap();
            let path = env::temp_dir().join(format!("spotilight essai é {n:x}"));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            retry(|| fs::remove_dir_all(&self.0));
        }
    }
    fn fake(version: [u16; 3]) -> Vec<u8> {
        let mut exe = vec![0; 1_000_000];
        exe[..2].copy_from_slice(b"MZ");
        exe[0x3c] = 0x80;
        exe[0x80..0x86].copy_from_slice(b"PE\0\0\x64\x86");
        exe[0x98..0x9a].copy_from_slice(&[0x0b, 0x02]);
        exe.extend([0xbd, 0x04, 0xef, 0xfe, 0, 0, 1, 0]);
        for n in [version[1], version[0], 0, version[2]] {
            exe.extend(n.to_le_bytes());
        }
        exe
    }
    #[test]
    fn only_the_expected_program_is_valid() {
        let exe = fake([1, 20, 3]);
        assert!(valid(&exe, "1.20.3"));
        for version in ["1.20.4", "20.1.3", "1.20", "1.20.3.0", ""] {
            assert!(!valid(&exe, version));
        }
        let mut arm = exe.clone();
        arm[0x84..0x86].copy_from_slice(&[0x64, 0xaa]);
        assert!(!valid(&arm, "1.20.3"));
        assert!(!valid(&exe[..500], "1.20.3"));
        assert!(!valid(b"MZ", "1.20.3"));
    }
    #[test]
    fn places() {
        let folder = Folder::new();
        assert!(temporary(&folder.0) && writable(&folder.0));
        assert!(!temporary(&system().unwrap()));
        assert!(!writable(&folder.0.join("absent")));
        assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 0);
        let exe = Path::new(r"C:\Mes apps\Spotilight.exe");
        assert_eq!(
            new_path(exe),
            Path::new(r"C:\Mes apps\Spotilight.nouvelle.exe")
        );
        assert_eq!(
            old_path(exe),
            Path::new(r"C:\Mes apps\Spotilight.ancienne.exe")
        );
    }
    /// whoami se termine aussitôt, ping dure : l'un échoue, l'autre tient.
    #[test]
    fn a_short_lived_app_is_rolled_back() {
        let folder = Folder::new();
        let exe = folder.0.join("Spotilight.exe");
        let system = system().unwrap();
        let args = ["-n", "15", "127.0.0.1"].map(OsString::from);
        let whoami = fs::read(system.join("whoami.exe")).unwrap();
        let mut previous = whoami.clone();
        previous.push(0);
        fs::write(&exe, &previous).unwrap();
        fs::write(new_path(&exe), &whoami).unwrap();
        assert!(swap(&exe, &args).is_none());
        assert_eq!(fs::read(&exe).unwrap(), previous);
        assert!(!old_path(&exe).exists() && !new_path(&exe).exists());

        let ping = fs::read(system.join("ping.exe")).unwrap();
        fs::write(new_path(&exe), &ping).unwrap();
        let mut child = swap(&exe, &args).expect("ping dure plus de cinq secondes");
        let _ = child.kill().and_then(|_| child.wait());
        assert_eq!(fs::read(&exe).unwrap(), ping);
        assert_eq!(fs::read(old_path(&exe)).unwrap(), previous);
        assert!(!new_path(&exe).exists());
    }
    #[test]
    #[ignore = "Ouvre la vraie app. SPOTILIGHT_ZIP : paquet, SPOTILIGHT_VERSION : sa version."]
    fn real_package() {
        let package = fs::read(env::var_os("SPOTILIGHT_ZIP").unwrap()).unwrap();
        let version = env::var("SPOTILIGHT_VERSION").unwrap();
        let folder = Folder::new();
        let exe = folder.0.join("Spotilight.exe");
        fs::write(&exe, b"ancienne").unwrap();
        assert!(prepare_at(&exe, &package, "0.0.1").is_err());
        assert!(!new_path(&exe).exists());
        prepare_at(&exe, &package, &version).unwrap();
        assert_eq!(fs::read(&exe).unwrap(), b"ancienne");
        assert!(closed(), "ferme d'abord Spotilight");
        let mut child = swap(&exe, &[]).expect("la nouvelle app doit tenir");
        let _ = child.kill().and_then(|_| child.wait());
        assert!(valid(&fs::read(&exe).unwrap(), &version));
        assert_eq!(fs::read(old_path(&exe)).unwrap(), b"ancienne");
    }
}
