//! SQLite fourni par le système. Une connexion courte sur le thread du catalogue.
//! Les blocs sont numérotés depuis les titres les plus anciens pour qu'un
//! ajout en tête n'entraîne pas la réécriture des autres blocs.
use crate::{account, engine, player::Item};
use sha2::{Digest, Sha256};
use std::{
    ffi::{c_char, c_int, c_void, CString},
    fs, ptr,
};

type Handle = *mut c_void;
#[cfg_attr(windows, link(name = "winsqlite3", kind = "raw-dylib"))]
#[cfg_attr(not(windows), link(name = "sqlite3"))]
extern "C" {
    fn sqlite3_open(name: *const c_char, db: *mut Handle) -> c_int;
    fn sqlite3_close(db: Handle) -> c_int;
    fn sqlite3_prepare_v2(
        db: Handle,
        sql: *const c_char,
        n: c_int,
        stmt: *mut Handle,
        tail: *mut *const c_char,
    ) -> c_int;
    fn sqlite3_step(stmt: Handle) -> c_int;
    fn sqlite3_finalize(stmt: Handle) -> c_int;
    fn sqlite3_column_int(stmt: Handle, col: c_int) -> c_int;
    fn sqlite3_column_int64(stmt: Handle, col: c_int) -> i64;
    fn sqlite3_column_text(stmt: Handle, col: c_int) -> *const u8;
    fn sqlite3_column_bytes(stmt: Handle, col: c_int) -> c_int;
    fn sqlite3_bind_text(
        stmt: Handle,
        index: c_int,
        text: *const c_char,
        n: c_int,
        free: Option<unsafe extern "C" fn(Handle)>,
    ) -> c_int;
}
const ROW: i32 = 100;
const DONE: i32 = 101;
const BLOCK: usize = 50;
struct Db(Handle);
struct Statement(Handle);
type Result<T> = std::result::Result<T, ()>;
type Snapshot = (Vec<super::Slot>, u64);
impl Drop for Db {
    fn drop(&mut self) {
        unsafe {
            sqlite3_close(self.0);
        }
    }
}
impl Drop for Statement {
    fn drop(&mut self) {
        unsafe {
            sqlite3_finalize(self.0);
        }
    }
}
impl Db {
    fn open(path: &str) -> Result<Self> {
        let path = CString::new(path).map_err(|_| ())?;
        let mut db = Self(ptr::null_mut());
        if unsafe { sqlite3_open(path.as_ptr(), &mut db.0) } != 0 {
            return Err(());
        }
        db.run(
            "CREATE TABLE IF NOT EXISTS likes_v1 (block INTEGER PRIMARY KEY, data TEXT NOT NULL)",
            None,
        )?;
        db.run("CREATE TABLE IF NOT EXISTS playlist_cache (session TEXT NOT NULL,cache_key TEXT NOT NULL,data TEXT NOT NULL,PRIMARY KEY(session,cache_key))",None)?;
        db.run(
            "CREATE TABLE IF NOT EXISTS search_cache (
            session TEXT NOT NULL,cache_key TEXT NOT NULL,saved INTEGER NOT NULL,
            data TEXT NOT NULL,PRIMARY KEY(session,cache_key))",
            None,
        )?;
        Ok(db)
    }
    fn local() -> Result<Self> {
        let path = engine::home().join("likes.sqlite3");
        Self::open(path.to_str().ok_or(())?)
    }
    fn prepare(&self, sql: &str) -> Result<Statement> {
        let mut stmt = Statement(ptr::null_mut());
        if unsafe {
            sqlite3_prepare_v2(
                self.0,
                sql.as_ptr().cast(),
                sql.len() as i32,
                &mut stmt.0,
                ptr::null_mut(),
            )
        } != 0
            || stmt.0.is_null()
        {
            return Err(());
        }
        Ok(stmt)
    }
    fn run(&self, sql: &str, value: Option<&str>) -> Result<()> {
        let stmt = self.prepare(sql)?;
        // SQLITE_STATIC : la chaîne reste valide jusqu'à la finalisation ici.
        unsafe {
            if let Some(v) = value {
                if sqlite3_bind_text(
                    stmt.0,
                    1,
                    v.as_ptr().cast(),
                    v.len().try_into().map_err(|_| ())?,
                    None,
                ) != 0
                {
                    return Err(());
                }
            }
            if sqlite3_step(stmt.0) != DONE {
                return Err(());
            }
        }
        Ok(())
    }
    fn load(&self, owner: &str) -> Result<Option<Snapshot>> {
        let stmt = self.prepare("SELECT block,data FROM likes_v1 ORDER BY block")?;
        let mut rows = Vec::new();
        let mut total = None;
        // Les bases antérieures n'ont pas de date de vérification.
        let mut checked = 0;
        loop {
            match unsafe { sqlite3_step(stmt.0) } {
                DONE => break,
                ROW => {}
                _ => return Err(()),
            }
            let block = unsafe { sqlite3_column_int(stmt.0, 0) };
            let bytes = unsafe {
                let p = sqlite3_column_text(stmt.0, 1);
                let len = sqlite3_column_bytes(stmt.0, 1);
                if p.is_null() || !(1..=4_000_000).contains(&len) {
                    return Err(());
                }
                std::slice::from_raw_parts(p, len as usize)
            };
            if block == -2 {
                checked = serde_json::from_slice(bytes).unwrap_or_default();
                continue;
            }
            if block == -1 {
                let (saved, n): (String, usize) = serde_json::from_slice(bytes).map_err(|_| ())?;
                if saved != owner || n > 1_000_000 {
                    return Ok(None);
                }
                total = Some(n);
                continue;
            }
            if block < 0 || block as usize * BLOCK != rows.len() {
                return Err(());
            }
            type Record = (
                String,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
                u64,
            );
            let chunk: Vec<Option<Record>> = serde_json::from_slice(bytes).map_err(|_| ())?;
            if chunk.len() > BLOCK || rows.len() + chunk.len() > total.ok_or(())? {
                return Err(());
            }
            rows.extend(chunk.into_iter().map(|row| {
                row.map(
                    |(uri, added, name, artist, artist_uri, album, album_uri, cover, duration)| {
                        Item {
                            uri,
                            added,
                            name,
                            artist,
                            artist_uri,
                            album,
                            album_uri,
                            cover,
                            duration,
                        }
                    },
                )
            }));
        }
        if total != Some(rows.len()) {
            return Ok(None);
        }
        rows.reverse();
        Ok(Some((rows, checked)))
    }
    // Même transaction que les blocs modifiés. Si rien n'a changé, une seule
    // écriture suffit sans resérialiser tous les titres.
    fn mark_checked(&self, checked: u64) -> Result<()> {
        self.run(
            "INSERT OR REPLACE INTO likes_v1(block,data) VALUES(-2,?1)",
            Some(&checked.to_string()),
        )
    }
    fn write(
        &self,
        owner: &str,
        rows: &[Option<Item>],
        changed: Option<std::ops::Range<usize>>,
        checked: u64,
    ) -> Result<()> {
        self.run("BEGIN IMMEDIATE", None)?;
        let result = (|| {
            let n = rows.len();
            let meta = serde_json::to_string(&(owner, n)).map_err(|_| ())?;
            let put = |block: i32, text: &str| {
                self.run(
                    &format!("INSERT OR REPLACE INTO likes_v1(block,data) VALUES({block},?1)"),
                    Some(text),
                )
            };
            put(-1, &meta)?;
            self.mark_checked(checked)?;
            self.run(
                &format!("DELETE FROM likes_v1 WHERE block >= {}", n.div_ceil(BLOCK)),
                None,
            )?;
            let range = changed.unwrap_or(0..n);
            for b in
                n.saturating_sub(range.end) / BLOCK..n.saturating_sub(range.start).div_ceil(BLOCK)
            {
                let end = n - b * BLOCK;
                let chunk: Vec<_> = rows[end.saturating_sub(BLOCK)..end]
                    .iter()
                    .rev()
                    .map(|slot| {
                        slot.as_ref().map(|t| {
                            (
                                &t.uri,
                                &t.added,
                                &t.name,
                                &t.artist,
                                &t.artist_uri,
                                &t.album,
                                &t.album_uri,
                                &t.cover,
                                t.duration,
                            )
                        })
                    })
                    .collect();
                let text = serde_json::to_string(&chunk).map_err(|_| ())?;
                put(b as i32, &text)?;
            }
            self.run("COMMIT", None)
        })();
        if result.is_err() {
            let _ = self.run("ROLLBACK", None);
        }
        result
    }
}
fn owner() -> Result<String> {
    let data = fs::read(account::session_path()).map_err(|_| ())?;
    Ok(identity(&data))
}
fn identity(data: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(Sha256::digest(data))
}
pub(crate) fn renew_cache(old: &[u8], new: &[u8]) {
    if !engine::home().join("likes.sqlite3").is_file() {
        return;
    }
    if let Ok(db) = Db::local() {
        // Base64 of a fixed-size hash contains no SQL delimiters.
        let sql = format!(
            "UPDATE likes_v1 SET data=replace(data,?1,'{}') WHERE block=-1",
            identity(new)
        );
        let _ = db.run(&sql, Some(&identity(old)));
        let _ = db.run(
            &format!(
                "UPDATE OR REPLACE playlist_cache SET session='{}' WHERE session=?1",
                identity(new)
            ),
            Some(&identity(old)),
        );
        let _ = db.run(
            &format!(
                "UPDATE OR REPLACE search_cache SET session='{}' WHERE session=?1",
                identity(new)
            ),
            Some(&identity(old)),
        );
    }
}
pub(super) fn restore() -> Option<Snapshot> {
    let key = owner().ok()?;
    Db::local().ok()?.load(&key).ok().flatten()
}
// A Desktop snapshot must never become a page in the Web API mirror.
// The two sources can have different ordering and unavailable tracks.
const DESKTOP_KEY: &str = "desktop-likes-v1";

fn desktop_key(profile: &str) -> String {
    identity(format!("desktop:{profile}").as_bytes())
}

pub(crate) fn save_desktop(profile: &str, data: &crate::catalog::Collection) -> bool {
    !data.items.is_empty()
        && Db::local()
            .and_then(|db| db.put_playlist(&desktop_key(profile), DESKTOP_KEY, data))
            .is_ok()
}

pub(crate) fn restore_desktop(profile: &str) -> Option<crate::catalog::Collection> {
    let data = Db::local()
        .ok()?
        .cached_playlist(&desktop_key(profile), &identity(DESKTOP_KEY.as_bytes()))
        .ok()??;
    (!data.items.is_empty()
        && data.items.len() == data.total
        && data.fetched == data.total
        && data.positions.iter().copied().eq(0..data.total))
    .then_some(data)
}

pub(super) fn mark_checked(checked: u64) -> bool {
    Db::local().and_then(|db| db.mark_checked(checked)).is_ok()
}

pub(super) fn save(
    rows: &[Option<Item>],
    range: Option<std::ops::Range<usize>>,
    checked: u64,
) -> bool {
    owner()
        .and_then(|key| Db::local()?.write(&key, rows, range, checked))
        .is_ok()
}
pub(super) fn clear() {
    if engine::home().join("likes.sqlite3").is_file() {
        if let Ok(db) = Db::local() {
            let _ = db.run("DELETE FROM likes_v1", None);
            let _ = db.run("DELETE FROM playlist_cache", None);
            let _ = db.run("DELETE FROM search_cache", None);
        }
    }
}
// The index and track pages share the likes session boundary, never the audio.
impl Db {
    fn cached_playlist(
        &self,
        owner: &str,
        key: &str,
    ) -> Result<Option<crate::catalog::Collection>> {
        let stmt = self.prepare(&format!(
            "SELECT data FROM playlist_cache WHERE session='{owner}' AND cache_key=?1"
        ))?;
        unsafe {
            if sqlite3_bind_text(
                stmt.0,
                1,
                key.as_ptr().cast(),
                key.len().try_into().map_err(|_| ())?,
                None,
            ) != 0
            {
                return Err(());
            }
            if sqlite3_step(stmt.0) != ROW {
                return Ok(None);
            }
            let p = sqlite3_column_text(stmt.0, 0);
            let len = sqlite3_column_bytes(stmt.0, 0);
            if p.is_null() || !(1..=16_000_000).contains(&len) {
                return Err(());
            }
            Ok(serde_json::from_slice(std::slice::from_raw_parts(p, len as usize)).ok())
        }
    }
    fn put_playlist(
        &self,
        owner: &str,
        key: &str,
        page: &crate::catalog::Collection,
    ) -> Result<()> {
        let data = serde_json::to_string(page).map_err(|_| ())?;
        // Both SQL identifiers below are base64 hashes, never raw metadata.
        let key = identity(key.as_bytes());
        self.run(&format!("INSERT OR REPLACE INTO playlist_cache(session,cache_key,data) VALUES('{owner}','{key}',?1)"),Some(&data))?;
        self.run("DELETE FROM playlist_cache WHERE rowid IN (SELECT rowid FROM playlist_cache ORDER BY rowid DESC LIMIT -1 OFFSET 1024)",None)
    }
}
pub(crate) fn cached_playlist(key: &str) -> Option<crate::catalog::Collection> {
    if cfg!(test) {
        return None;
    }
    let user = owner().ok()?;
    Db::local()
        .ok()?
        .cached_playlist(&user, &identity(key.as_bytes()))
        .ok()
        .flatten()
}
pub(crate) fn save_playlist(key: &str, page: &crate::catalog::Collection) {
    if !cfg!(test) {
        if let (Ok(user), Ok(db)) = (owner(), Db::local()) {
            let _ = db.put_playlist(&user, key, page);
        }
    }
}
#[test]
fn desktop_snapshot_is_separate_from_web_and_other_profiles() {
    let db = Db::open(":memory:").unwrap();
    let page = crate::catalog::Collection::from_desktop(vec![Item::default()]);
    db.put_playlist(&desktop_key("local"), DESKTOP_KEY, &page)
        .unwrap();
    let key = identity(DESKTOP_KEY.as_bytes());
    assert_eq!(
        db.cached_playlist(&desktop_key("local"), &key)
            .unwrap()
            .unwrap()
            .total,
        1
    );
    assert!(db
        .cached_playlist(&desktop_key("other"), &key)
        .unwrap()
        .is_none());
    assert!(db.load(&desktop_key("local")).unwrap().is_none());
}

#[test]
fn playlist_disk_roundtrip_isolated_by_snapshot_and_account() {
    let db = Db::open(":memory:").unwrap();
    let p = crate::catalog::Collection {
        items: vec![Item {
            name: "Liste".into(),
            ..Default::default()
        }],
        total: 1,
        fetched: 1,
        ..Default::default()
    };
    db.put_playlist("first", "id-v1-0", &p).unwrap();
    let key = identity(b"id-v1-0");
    assert_eq!(
        db.cached_playlist("first", &key).unwrap().unwrap().items[0].name,
        "Liste"
    );
    assert!(db.cached_playlist("second", &key).unwrap().is_none());
    assert!(db
        .cached_playlist("first", &identity(b"id-v2-0"))
        .unwrap()
        .is_none());
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_snapshot_and_invalidated_snapshot_remain_readable_but_stale() {
        let db = Db::open(":memory:").unwrap();
        db.write("a", &[Some(Item::default()), None], None, 100)
            .unwrap();
        db.run("DELETE FROM likes_v1 WHERE block=-2", None).unwrap();
        let (rows, checked) = db.load("a").unwrap().unwrap();
        assert_eq!(checked, 0);
        assert_eq!(rows.len(), 2);
        db.mark_checked(200).unwrap();
        assert_eq!(db.load("a").unwrap().unwrap().1, 200);
        db.mark_checked(0).unwrap();
        let (rows, checked) = db.load("a").unwrap().unwrap();
        assert_eq!(checked, 0);
        assert!(rows[0].is_some());
        assert!(rows[1].is_none());
    }

    #[test]
    fn sqlite_roundtrip_and_session_isolation() {
        let db = Db::open(":memory:").unwrap();
        let mut rows: Vec<_> = (0..135)
            .map(|i| {
                Some(Item {
                    uri: i.to_string(),
                    name: "L'été 🎧".into(),
                    ..Default::default()
                })
            })
            .collect();
        rows[88] = None;
        db.write("a", &rows, None, 123).unwrap();
        assert!(db.load("b").unwrap().is_none());
        let (saved, checked) = db.load("a").unwrap().unwrap();
        assert_eq!(checked, 123);
        assert_eq!(saved[60].as_ref().unwrap().name, "L'été 🎧");
        assert!(saved[88].is_none());
        rows[88] = Some(Item {
            uri: "found".into(),
            ..Default::default()
        });
        db.write("a", &rows, Some(88..89), 123).unwrap();
        assert_eq!(
            db.load("a").unwrap().unwrap().0[88].as_ref().unwrap().uri,
            "found"
        );
        rows.insert(0, Some(Item::default()));
        db.write("a", &rows, Some(0..1), 124).unwrap();
        assert_eq!(
            db.load("a").unwrap().unwrap().0[89].as_ref().unwrap().uri,
            "found"
        );
        db.write("a", &[], None, 125).unwrap();
        assert!(db.load("a").unwrap().unwrap().0.is_empty());
    }

    #[test]
    fn disk_cache_survives_restart() {
        let folder = std::env::temp_dir().join(format!(
            "sillage-likes-{}-{}",
            std::process::id(),
            getrandom::u64().unwrap()
        ));
        fs::create_dir(&folder).unwrap();
        let file = folder.join("likes.sqlite3");
        let path = file.to_str().unwrap();
        let rows: Vec<_> = (0..10000)
            .map(|id| {
                Some(Item {
                    uri: format!("spotify:track:{id:022}"),
                    added: "2026-04-04T00:00:00Z".into(),
                    name: format!("Titre de test {id}"),
                    artist: "Exemple de nom".into(),
                    album: "Album de démonstration".into(),
                    album_uri: format!("spotify:album:{id:022}"),
                    artist_uri: format!("spotify:artist:{id:022}"),
                    cover: format!("https://i.scdn.co/image/{id:040}"),
                    duration: 240000,
                })
            })
            .collect();
        Db::open(path)
            .unwrap()
            .write("test", &rows, None, 5000)
            .unwrap();
        let (restored, checked) = Db::open(path).unwrap().load("test").unwrap().unwrap();
        assert_eq!(checked, 5000);
        assert_eq!(restored.len(), 10000);
        for (src, dst) in rows.iter().zip(restored) {
            assert_eq!(src.as_ref().unwrap().uri, dst.unwrap().uri);
        }
        fs::remove_file(file).unwrap();
        fs::remove_dir(folder).unwrap();
    }
}

// Keep short-lived search results separate so browsing cannot evict playlists.
const SEARCH_PAGES: usize = 96;
const SEARCH_BYTES: usize = 128 * 1024;
impl Db {
    fn search(&self, user: &str, key: &str) -> Option<(u64, crate::catalog::Collection)> {
        // Only hashed keys and session fingerprints are used as SQL literals.
        let key = identity(key.as_bytes());
        let stmt = self
            .prepare(&format!(
                "SELECT saved,data FROM search_cache WHERE session='{user}' AND cache_key='{key}'"
            ))
            .ok()?;
        unsafe {
            if sqlite3_step(stmt.0) != ROW {
                return None;
            }
            let saved = u64::try_from(sqlite3_column_int64(stmt.0, 0)).ok()?;
            let p = sqlite3_column_text(stmt.0, 1);
            let len = sqlite3_column_bytes(stmt.0, 1) as usize;
            if p.is_null() || !(1..=SEARCH_BYTES).contains(&len) {
                return None;
            }
            Some((
                saved,
                serde_json::from_slice(std::slice::from_raw_parts(p, len)).ok()?,
            ))
        }
    }

    fn put_search(
        &self,
        user: &str,
        key: &str,
        saved: u64,
        page: &crate::catalog::Collection,
    ) -> Result<()> {
        let data = serde_json::to_string(page).map_err(|_| ())?;
        if data.len() > SEARCH_BYTES {
            return Err(());
        }
        let key = identity(key.as_bytes());
        self.run(
            &format!(
                "INSERT OR REPLACE INTO search_cache(session,cache_key,saved,data)
             VALUES('{user}','{key}',{saved},?1)"
            ),
            Some(&data),
        )?;
        let cutoff = saved.saturating_sub(crate::remote::SEARCH_TTL);
        self.run(
            &format!(
                "DELETE FROM search_cache WHERE saved <= {cutoff} OR saved > {saved} OR rowid IN
             (SELECT rowid FROM search_cache ORDER BY rowid DESC LIMIT -1 OFFSET {SEARCH_PAGES})"
            ),
            None,
        )
    }
}

pub(crate) fn cached_search(key: &str) -> Option<(u64, crate::catalog::Collection)> {
    if cfg!(test) {
        return None;
    }
    let user = owner().ok()?;
    Db::local().ok()?.search(&user, key)
}

pub(crate) fn save_search(key: &str, saved: u64, page: &crate::catalog::Collection) {
    if !cfg!(test) {
        if let (Ok(user), Ok(db)) = (owner(), Db::local()) {
            let _ = db.put_search(&user, key, saved, page);
        }
    }
}

#[test]
fn sqlite_search_is_scoped_bounded_and_expires() {
    let db = Db::open(":memory:").unwrap();
    let mut page = crate::catalog::Collection::default();
    page.cursors[4] = Some(40);
    db.put_search("one", "4:30:l'été", 1000, &page).unwrap();
    let (saved, stored) = db.search("one", "4:30:l'été").unwrap();
    assert_eq!((saved, stored.cursors[4]), (1000, Some(40)));
    assert!(db.search("two", "4:30:l'été").is_none());
    db.put_search("one", "old", 1000 + crate::remote::SEARCH_TTL, &page)
        .unwrap();
    assert!(db.search("one", "4:30:l'été").is_none());
    for i in 0..SEARCH_PAGES {
        db.put_search(
            "one",
            &i.to_string(),
            1000 + crate::remote::SEARCH_TTL,
            &page,
        )
        .unwrap();
    }
    assert!(db.search("one", "old").is_none());
    assert!(db.search("one", "0").is_some());
    page.items.push(Item {
        name: "x".repeat(SEARCH_BYTES),
        ..Default::default()
    });
    assert!(db.put_search("one", "too_big", 1400, &page).is_err());
    assert!(db.search("one", "too_big").is_none());
}
