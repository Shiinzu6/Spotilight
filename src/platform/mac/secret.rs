//! Session dans le Trousseau. Le fichier de Sillage n'en garde qu'une empreinte,
//! qui sert aussi d'identité au cache de la bibliothèque.
use super::cf::{Cf, Ref};
use crate::account::{Result, TOKEN};
use crate::langue::tr;
use sha2::{Digest, Sha256};

#[link(name = "Security", kind = "framework")]
extern "C" {
    static kSecClass: Ref;
    static kSecClassGenericPassword: Ref;
    static kSecAttrService: Ref;
    static kSecAttrAccount: Ref;
    static kSecAttrLabel: Ref;
    static kSecValueData: Ref;
    static kSecReturnData: Ref;
    fn SecItemAdd(item: Ref, out: *mut Ref) -> i32;
    fn SecItemDelete(query: Ref) -> i32;
    fn SecItemCopyMatching(query: Ref, out: *mut Ref) -> i32;
}
#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFBooleanTrue: Ref;
    fn CFDataGetLength(d: Ref) -> isize;
    fn CFDataGetBytePtr(d: Ref) -> *const u8;
}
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
    fn read(&self) -> Option<Vec<u8>> {
        unsafe {
            let mut out: Ref = std::ptr::null();
            let query = self.query(&[(kSecReturnData, kCFBooleanTrue)])?;
            if SecItemCopyMatching(query.get(), &mut out) != 0 {
                return None;
            }
            let data = Cf::own(out)?;
            let n = CFDataGetLength(data.get()) as usize;
            Some(std::slice::from_raw_parts(CFDataGetBytePtr(data.get()), n).to_vec())
        }
    }
    fn delete(&self) {
        unsafe {
            if let Some(q) = self.query(&[]) {
                SecItemDelete(q.get());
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
        return Ok(marker(bytes));
    }
    let secret = store::read().ok_or(tr(TOKEN))?;
    if marker(&secret) != bytes {
        return Err(tr(TOKEN).into());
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
