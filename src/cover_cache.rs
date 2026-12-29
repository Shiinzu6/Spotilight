//! JPEG du CDN uniquement. Tous les accès passent par les workers de art.rs.
use sha2::{Digest, Sha256};
use std::{
    fmt::Write as _,
    fs,
    io::{self, Read, Write},
    path::PathBuf,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant, SystemTime},
};

pub(super) const MAX_IMAGE: usize = 1_500_000;
const LIMIT: u64 = 100 * 1024 * 1024;
const TTL: Duration = Duration::from_secs(7 * 86400);

pub(super) fn key(url: &str) -> String {
    let mut name = String::with_capacity(68);
    for byte in Sha256::digest(url) {
        write!(&mut name, "{byte:02x}").unwrap();
    }
    name.push_str(".jpg");
    name
}

fn cache() -> Option<&'static Cache> {
    static CACHE: OnceLock<Option<Cache>> = OnceLock::new();
    CACHE
        .get_or_init(|| Cache::open(crate::engine::home().join("pochettes"), LIMIT).ok())
        .as_ref()
}

pub(super) fn read(name: &str) -> Option<Vec<u8>> {
    cache()?.read(name).ok()
}

pub(super) fn store(name: &str, data: &[u8]) {
    if let Some(cache) = cache() {
        // Une erreur disque ne doit pas masquer une pochette déjà décodée.
        let _ = cache.store(name, data);
    }
}

struct Budget {
    size: u64,
    scanned: Instant,
}

struct Cache {
    dir: PathBuf,
    limit: u64,
    budget: Mutex<Budget>,
}

fn expired(time: SystemTime) -> bool {
    time.elapsed().map_or(true, |age| age >= TTL)
}

impl Cache {
    fn open(dir: PathBuf, limit: u64) -> io::Result<Self> {
        fs::create_dir_all(&dir)?;
        if !dir.symlink_metadata()?.is_dir() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let cache = Self {
            dir,
            limit,
            budget: Mutex::new(Budget {
                size: 0,
                scanned: Instant::now(),
            }),
        };
        cache.budget.lock().unwrap().size = cache.trim(limit)?;
        Ok(cache)
    }

    fn trim(&self, target: u64) -> io::Result<u64> {
        let mut files = Vec::new();
        let mut size = 0u64;
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(stem) = name.to_str().and_then(|n| n.strip_suffix(".jpg")) else {
                continue;
            };
            if stem.len() != 64 || !stem.bytes().all(|c| c.is_ascii_hexdigit()) {
                continue;
            }
            let meta = entry.metadata()?;
            if !meta.is_file() {
                continue;
            }
            let modified = meta.modified()?;
            let len = meta.len();
            if (expired(modified) || len == 0 || len > MAX_IMAGE as u64)
                && fs::remove_file(entry.path()).is_ok()
            {
                continue;
            }
            size += len;
            files.push((modified, len, entry.path()));
        }
        if size > target {
            files.sort_unstable_by_key(|file| file.0);
            for (_, len, path) in files {
                if size <= target {
                    break;
                }
                if fs::remove_file(path).is_ok() {
                    size -= len;
                }
            }
        }
        Ok(size)
    }

    fn read(&self, name: &str) -> io::Result<Vec<u8>> {
        let path = self.dir.join(name);
        let meta = path.symlink_metadata()?;
        if !meta.is_file() || meta.len() > MAX_IMAGE as u64 || expired(meta.modified()?) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut bytes = vec![0; meta.len() as usize];
        fs::File::open(path)?.read_exact(&mut bytes)?;
        Ok(bytes)
    }

    fn store(&self, name: &str, data: &[u8]) -> io::Result<()> {
        let len = data.len() as u64;
        if len == 0 || len > self.limit || data.len() > MAX_IMAGE {
            return Ok(());
        }
        let mut budget = self.budget.lock().unwrap();
        // Éviction par lots pour éviter un parcours par pochette à saturation.
        if budget.size + len > self.limit || budget.scanned.elapsed() >= Duration::from_secs(3600) {
            budget.size = self.trim((self.limit - len).min(self.limit * 9 / 10))?;
            budget.scanned = Instant::now();
            if budget.size + len > self.limit {
                return Ok(());
            }
        }
        let path = self.dir.join(name);
        // Réparer les entrées expirées ou dont le décodage a échoué.
        if let Ok(meta) = path.symlink_metadata() {
            if !meta.is_file() {
                return Ok(());
            }
            fs::remove_file(&path)?;
            budget.size = budget.size.saturating_sub(meta.len());
        }
        let mut file = fs::File::create_new(&path)?;
        budget.size += len;
        if let Err(error) = file.write_all(data) {
            drop(file);
            if fs::remove_file(path).is_ok() {
                budget.size -= len;
            }
            return Err(error);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_cache_survives_restart_expires_and_respects_budget() {
        let dir =
            std::env::temp_dir().join(format!("sillage-covers-{}", getrandom::u64().unwrap()));
        fs::create_dir(&dir).unwrap();
        let a = key("a");
        let b = key("b");
        let foreign = dir.join("other.jpg");
        fs::write(&foreign, b"ignore").unwrap();
        Cache::open(dir.clone(), 10)
            .unwrap()
            .store(&a, b"first")
            .unwrap();
        let cache = Cache::open(dir.clone(), 10).unwrap();
        assert_eq!(cache.read(&a).unwrap(), b"first");
        cache.store(&b, b"second").unwrap();
        assert!(!dir.join(&a).exists());
        assert_eq!(cache.read(&b).unwrap(), b"second");
        fs::File::options()
            .write(true)
            .open(dir.join(&b))
            .unwrap()
            .set_modified(SystemTime::now() - TTL - Duration::from_secs(5))
            .unwrap();
        assert!(cache.read(&b).is_err());
        Cache::open(dir.clone(), 10).unwrap();
        assert!(!dir.join(&b).exists());
        assert_eq!(fs::read(&foreign).unwrap(), b"ignore");
        fs::remove_file(foreign).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
