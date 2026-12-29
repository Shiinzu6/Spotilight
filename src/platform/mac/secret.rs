//! Session dans le Trousseau. Le fichier de Sillage n'en garde qu'une empreinte,
//! qui sert aussi d'identité au cache de la bibliothèque.
use super::cf::{Cf, Ref};
use crate::account::{Result, AUTH, TOKEN};
use crate::langue::{a_traduire, tr};
use sha2::{Digest, Sha256};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};

#[link(name = "Security", kind = "framework")]
extern "C" {
    static kSecClass: Ref;
    static kSecClassGenericPassword: Ref;
    static kSecAttrService: Ref;
    static kSecAttrAccount: Ref;
    static kSecAttrLabel: Ref;
    static kSecValueData: Ref;
    static kSecReturnData: Ref;
    static kSecReturnRef: Ref;
    fn SecItemAdd(item: Ref, out: *mut Ref) -> i32;
    fn SecItemDelete(query: Ref) -> i32;
    fn SecItemCopyMatching(query: Ref, out: *mut Ref) -> i32;
    fn SecKeychainItemDelete(item: Ref) -> i32;
    fn SecKeychainSetUserInteractionAllowed(state: u8) -> i32;
}
/// macOS a refusé la lecture, ou l'utilisateur l'a refusée : ne plus demander.
static REFUSED: AtomicBool = AtomicBool::new(false);
/// Lit sans fenêtre, puis avec : le réglage vaut pour toute l'app.
static READING: Mutex<()> = Mutex::new(());
const DENIED: &str = a_traduire(
    "macOS n’a pas donné accès à ta session. Rouvre Spotilight et accepte, ou reconnecte-toi.",
);
#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFBooleanTrue: Ref;
    fn CFDataGetLength(d: Ref) -> isize;
    fn CFDataGetBytePtr(d: Ref) -> *const u8;
}
const NOT_FOUND: i32 = -25300;
fn marker(secret: &[u8]) -> Vec<u8> {
    let hash = Sha256::digest([b"sillage-session\0", secret].concat());
    let hex: String = hash.iter().map(|b| format!("{b:02x}")).collect();
    format!("trousseau:{hex}\n").into_bytes()
}
struct Item {
    service: Cf,
    account: Cf,
}
impl Item {
    fn new(service: &str) -> Option<Self> {
        Some(Self {
            service: Cf::string(service)?,
            account: Cf::string("bibliotheque")?,
        })
    }
    unsafe fn query(&self, more: &[(Ref, Ref)]) -> Option<Cf> {
        let mut pairs = vec![
            (kSecClass, kSecClassGenericPassword),
            (kSecAttrService, self.service.get()),
            (kSecAttrAccount, self.account.get()),
        ];
        pairs.extend_from_slice(more);
        Cf::dictionary(&pairs)
    }
    /// Recrée l'élément : il appartient ainsi toujours à l'app qui l'écrit,
    /// et macOS ne demande pas d'accès aux lancements suivants.
    fn write(&self, secret: &[u8]) -> Option<()> {
        unsafe {
            let data = Cf::data(secret)?;
            let label = Cf::string("Spotilight · Bibliothèque Spotify")?;
            let item = self.query(&[(kSecValueData, data.get()), (kSecAttrLabel, label.get())])?;
            self.delete();
            (SecItemAdd(item.get(), std::ptr::null_mut()) == 0).then_some(())
        }
    }
    /// L'app n'est pas signée par Apple : après une mise à jour, macOS la prend
    /// pour une autre et demande l'accès. Une fois accepté, l'élément est
    /// recréé au nom de cette version, qui ne le redemandera plus.
    fn read(&self) -> Option<Vec<u8>> {
        let _one = READING.lock().ok()?;
        unsafe {
            SecKeychainSetUserInteractionAllowed(0);
            let quiet = self.copy();
            SecKeychainSetUserInteractionAllowed(1);
            match quiet {
                Ok(secret) => return Some(secret),
                Err(NOT_FOUND) => return None,
                Err(_) if REFUSED.load(Ordering::Relaxed) => return None,
                Err(_) => {}
            }
            let Ok(secret) = self.copy() else {
                REFUSED.store(true, Ordering::Relaxed);
                return None;
            };
            self.write(&secret);
            Some(secret)
        }
    }
    unsafe fn copy(&self) -> std::result::Result<Vec<u8>, i32> {
        let mut out: Ref = std::ptr::null();
        let query = self
            .query(&[(kSecReturnData, kCFBooleanTrue)])
            .ok_or(NOT_FOUND)?;
        let code = SecItemCopyMatching(query.get(), &mut out);
        if code != 0 {
            return Err(code);
        }
        let data = Cf::own(out).ok_or(NOT_FOUND)?;
        let n = CFDataGetLength(data.get()) as usize;
        Ok(std::slice::from_raw_parts(CFDataGetBytePtr(data.get()), n).to_vec())
    }
    fn delete(&self) {
        unsafe {
            let Some(q) = self.query(&[]) else { return };
            if matches!(SecItemDelete(q.get()), 0 | NOT_FOUND) {
                return;
            }
            // Élément d'une autre version de l'app : SecItemDelete le refuse
            // (-25244), et il bloquerait toute nouvelle connexion.
            let mut out: Ref = std::ptr::null();
            let found = self.query(&[(kSecReturnRef, kCFBooleanTrue)]);
            if found.is_some_and(|q| SecItemCopyMatching(q.get(), &mut out) == 0) {
                if let Some(item) = Cf::own(out) {
                    SecKeychainItemDelete(item.get());
                }
            }
        }
    }
}

#[cfg(not(any(test, feature = "session-fichier")))]
mod store {
    use super::Item;
    pub fn write(secret: &[u8]) -> Option<()> {
        Item::new("local.sillage.mac")?.write(secret)
    }
    pub fn read() -> Option<Vec<u8>> {
        Item::new("local.sillage.mac")?.read()
    }
    pub fn forget() {
        if let Some(item) = Item::new("local.sillage.mac") {
            item.delete();
        }
    }
}
/// Essais pendant le développement uniquement : chaque nouvelle compilation
/// ferait réapparaître la demande d'accès au Trousseau.
#[cfg(all(not(test), feature = "session-fichier"))]
mod store {
    use std::{fs, io::Write, os::unix::fs::OpenOptionsExt};
    pub fn write(secret: &[u8]) -> Option<()> {
        let path = super::provisional();
        let tmp = path.with_extension("tmp");
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)
            .ok()?;
        f.write_all(secret).ok()?;
        fs::rename(tmp, path).ok()
    }
    pub fn read() -> Option<Vec<u8>> {
        fs::read(super::provisional()).ok()
    }
    pub fn forget() {
        let _ = fs::remove_file(super::provisional());
    }
}
/// Les tests ne touchent jamais à la vraie session.
#[cfg(test)]
mod store {
    use std::sync::Mutex;
    static SECRET: Mutex<Option<Vec<u8>>> = Mutex::new(None);
    pub fn write(secret: &[u8]) -> Option<()> {
        *SECRET.lock().ok()? = Some(secret.to_vec());
        Some(())
    }
    pub fn read() -> Option<Vec<u8>> {
        SECRET.lock().ok()?.clone()
    }
    pub fn forget() {
        if let Ok(mut s) = SECRET.lock() {
            *s = None;
        }
    }
}
fn provisional() -> std::path::PathBuf {
    crate::engine::home().join("session-provisoire.json")
}

/// `save` range le secret et renvoie l'empreinte à écrire dans le fichier.
/// Sinon, retrouve le secret désigné par l'empreinte.
pub fn protect(bytes: &[u8], save: bool) -> Result<Vec<u8>> {
    if save {
        store::write(bytes).ok_or(tr(TOKEN))?;
        REFUSED.store(false, Ordering::Relaxed);
        return Ok(marker(bytes));
    }
    let secret = store::read().ok_or_else(|| {
        tr(if REFUSED.load(Ordering::Relaxed) {
            DENIED
        } else {
            AUTH
        })
    })?;
    if marker(&secret) != bytes {
        return Err(tr(AUTH).into());
    }
    Ok(secret)
}
/// Déconnexion : le jeton ne doit pas survivre au fichier.
pub fn forget() {
    store::forget();
}
/// Reprend une connexion faite pendant l'installation, puis efface sa copie.
pub fn adopt() {
    let path = provisional();
    let Ok(secret) = std::fs::read(&path) else {
        return;
    };
    let session = crate::account::session_path();
    // Une session déjà lisible dans le Trousseau garde la priorité.
    if !cfg!(feature = "session-fichier")
        && std::fs::read(&session).is_ok_and(|mark| protect(&mark, false).is_ok())
    {
        return;
    }
    let mark = marker(&secret);
    if cfg!(feature = "session-fichier") && std::fs::read(&session).is_ok_and(|old| old == mark) {
        return;
    }
    if protect(&secret, true).is_ok_and(|mark| std::fs::write(&session, mark).is_ok())
        && !cfg!(feature = "session-fichier")
        && protect(&mark, false).is_ok_and(|read| read == secret)
    {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn marker_changes_with_the_token_and_hides_it() {
        let (a, b) = (marker(b"jeton-un"), marker(b"jeton-deux"));
        assert_ne!(a, b);
        assert_eq!(a, marker(b"jeton-un"));
        assert!(!String::from_utf8(a).unwrap().contains("jeton"));
    }
    /// Mise à jour de l'app : deux copies du programme de test, signées
    /// différemment, écrivent tour à tour le même élément sans fenêtre.
    #[test]
    #[ignore = "Deux programmes signés différemment, voir le commentaire"]
    fn another_build_can_replace_the_session() {
        let item = Item::new("local.sillage.essai").unwrap();
        match std::env::var("SILLAGE_ETAPE").as_deref() {
            Ok("ancienne") => item.write(b"ancienne").unwrap(),
            Ok("nouvelle") => {
                unsafe {
                    SecKeychainSetUserInteractionAllowed(0);
                    assert!(item.copy().is_err_and(|e| e != NOT_FOUND));
                }
                item.write(b"nouvelle").unwrap();
                assert_eq!(item.read().unwrap(), b"nouvelle");
            }
            _ => {
                item.delete();
                assert!(unsafe { item.copy() } == Err(NOT_FOUND));
            }
        }
    }
    #[test]
    #[ignore = "Écrit puis efface un élément de test dans le Trousseau"]
    fn keychain_round_trip() {
        let item = Item::new("local.sillage.essai").unwrap();
        item.delete();
        assert!(item.read().is_none());
        for secret in [b"premier".as_slice(), b"second"] {
            item.write(secret).unwrap();
            assert_eq!(item.read().unwrap(), secret);
        }
        item.delete();
        assert!(item.read().is_none());
    }
}
