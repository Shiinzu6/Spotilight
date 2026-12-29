use crate::langue::tr;
use crate::{
    account::{self, Result, Session},
    player::{spotify_uri, Item},
};
use serde_json::Value;
use std::{
    fs,
    sync::mpsc::{channel, Receiver, Sender},
    thread,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Preferences,
    Queue,
    History,
    Pins,
    Likes,
    Lists,
    Playlist(usize),
    Login,
    Results,
    Artist,
    Album,
}
pub const MISSING: usize = usize::MAX;
pub const UNAVAILABLE: usize = usize::MAX - 1;
#[path = "views.rs"]
mod views;
pub(crate) use views::{Done, Edit, Outcome};
/// Réponse aux modifications demandées pour un titre.
pub(crate) type Edited = (Item, Vec<Outcome>);
#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct Collection {
    pub items: Vec<Item>,
    // Positions brutes de l'API, indépendantes du nombre de lignes affichables.
    pub cursors: [Option<usize>; 5],
    pub artists: Vec<Item>,
    pub albums: Vec<Item>,
    pub playlists: Vec<Item>,
    pub total: usize,
    pub fetched: usize,
    pub more: bool,
    pub positions: Vec<usize>,
    pub collaborative: std::collections::HashSet<String>,
}
impl Collection {
    fn from_desktop(items: Vec<Item>) -> Self {
        let total = items.len();
        Self {
            items,
            total,
            fetched: total,
            positions: (0..total).collect(),
            ..Default::default()
        }
    }
    pub fn extend_search(&mut self, k: u8, items: Vec<Item>, next: Option<usize>) {
        let target = match k {
            1 => &mut self.items,
            2 => &mut self.albums,
            3 => &mut self.artists,
            4 => &mut self.playlists,
            _ => return,
        };
        for item in items {
            if !target.iter().any(|old| old.uri == item.uri) {
                target.push(item);
            }
        }
        self.cursors[k as usize] = next;
        if k == 1 {
            self.more = next.is_some();
            self.fetched = next.unwrap_or(self.items.len());
            self.total = self.total.max(self.items.len());
        }
    }
    pub fn from_page(v: &Value, lists: bool) -> Result<Self> {
        let rows = v["items"]
            .as_array()
            .ok_or(tr("Format de réponse Spotify inconnu."))?;
        let mut items = Vec::with_capacity(rows.len());
        let mut positions = Vec::new();
        let mut collaborative = std::collections::HashSet::new();
        for row in rows {
            if let Some(item) = parse(row, lists) {
                if !lists {
                    positions.push(items.len());
                }
                if lists && row["collaborative"] == true {
                    collaborative.insert(item.uri.clone());
                }
                items.push(item);
            } else if !lists {
                positions.push(UNAVAILABLE);
            }
        }
        Ok(Self {
            items,
            collaborative,
            positions,
            total: v["total"].as_u64().unwrap_or(rows.len() as u64) as usize,
            fetched: rows.len(),
            more: !rows.is_empty() && v["next"].is_string(),
            ..Default::default()
        })
    }
    // Les indices des morceaux reçus restent stables. Un saut au morceau 3500
    // n'oblige pas à récupérer les 69 pages qui précèdent.
    fn place(&mut self, offset: usize, mut page: Self) {
        let size = page.total.max(offset + page.fetched).min(1_000_000);
        if offset == 0 {
            *self = Self::default();
        }
        self.positions.resize(size, MISSING);
        let base = self.items.len();
        for (i, key) in page.positions.iter().enumerate() {
            if let Some(pos) = self.positions.get_mut(offset + i) {
                if *pos == MISSING {
                    self.fetched += 1;
                }
                *pos = if *key == UNAVAILABLE {
                    UNAVAILABLE
                } else {
                    base + key
                };
            }
        }
        self.items.append(&mut page.items);
        self.total = size;
        self.more = self.fetched < size && page.fetched > 0;
    }
    pub fn next_offset(
        &self,
        start: usize,
        rows: usize,
        reverse: bool,
        all: bool,
    ) -> Option<usize> {
        if !self.more {
            return None;
        }
        if self.positions.is_empty() {
            return Some(self.fetched);
        }
        let n = self.positions.len();
        let start = start.min(n);
        let resolve = |i: usize| if reverse { n - 1 - i } else { i };
        let end = (start + rows + 85).min(n);
        let next = (start..end)
            .chain((start.saturating_sub(40)..start).rev())
            .map(resolve)
            .find(|&i| self.positions[i] == MISSING)
            .or_else(|| {
                if all {
                    self.positions.iter().position(|v| *v == MISSING)
                } else {
                    None
                }
            })?;
        let base = next / 50 * 50;
        (base..=next).find(|&i| self.positions[i] == MISSING)
    }
    pub(crate) fn append(&mut self, mut other: Self) {
        for (target, extra) in [
            (&mut self.artists, other.artists),
            (&mut self.albums, other.albums),
            (&mut self.playlists, other.playlists),
        ] {
            for item in extra {
                if !target.iter().any(|old| old.uri == item.uri) {
                    target.push(item);
                }
            }
        }
        if !self.positions.is_empty() {
            let base = self.items.len();
            self.positions
                .extend(other.positions.into_iter().map(|pos| match pos {
                    MISSING | UNAVAILABLE => pos,
                    _ => base + pos,
                }));
        }
        self.collaborative.extend(other.collaborative);
        self.items.append(&mut other.items);
        self.total = other.total;
        self.fetched += other.fetched;
        self.more = other.more;
    }
}
fn field(v: &Value) -> String {
    v.as_str().unwrap_or_default().into()
}
pub(crate) fn image(v: &Value) -> String {
    v.as_array()
        .and_then(|a| {
            a.iter()
                .filter(|i| i["url"].as_str().is_some_and(|s| !s.is_empty()))
                .min_by_key(|i| i["width"].as_u64().unwrap_or(320).abs_diff(320))
        })
        .map(|i| field(&i["url"]))
        .unwrap_or_default()
}
/// Écrit en français dans le cache, traduit par `langue::contenu`.
pub(crate) fn song_count(n: u64) -> String {
    if n == 1 {
        "1 titre".to_owned()
    } else {
        format!("{n} titres")
    }
}
pub(crate) fn parse(row: &Value, lists: bool) -> Option<Item> {
    let t = if lists {
        row
    } else if row["item"].is_object() {
        &row["item"]
    } else {
        &row["track"]
    };
    let uri = spotify_uri(t["uri"].as_str()?)?;
    if lists {
        let total = t["items"]["total"]
            .as_u64()
            .or_else(|| t["tracks"]["total"].as_u64());
        return Some(Item {
            name: field(&t["name"]),
            uri,
            artist: field(&t["owner"]["display_name"]),
            artist_uri: field(&t["owner"]["uri"]),
            cover: image(&t["images"]),
            album: total.map(song_count).unwrap_or_default(),
            ..Default::default()
        });
    }
    let mut track = metadata(t, uri);
    track.added = field(&row["added_at"]);
    Some(track)
}

// Métadonnées communes aux titres, aux albums et aux fiches artistes.
pub(crate) fn entity(v: &Value) -> Option<Item> {
    Some(metadata(v, spotify_uri(v["uri"].as_str()?)?))
}

fn metadata(t: &Value, uri: String) -> Item {
    let is_album = uri.starts_with("spotify:album:");
    let is_artist = uri.starts_with("spotify:artist:");
    let name = field(&t["name"]);
    let mut artist = t["artists"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| field(&a["name"]))
        .collect::<Vec<_>>()
        .join(", ");
    let mut cover = image(&t["album"]["images"]);
    if cover.is_empty() {
        cover = image(&t["images"])
    }
    let artist_uri = if is_artist {
        artist = name.clone();
        uri.clone()
    } else {
        t["artists"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|a| a["uri"].as_str().and_then(spotify_uri))
            .find(|s| s.starts_with("spotify:artist:"))
            .unwrap_or_default()
    };
    let (album, album_uri) = if is_album {
        let kind = match t["album_type"].as_str() {
            Some("single") => "Single",
            Some("compilation") => "Compilation",
            _ => "Album",
        };
        (kind.to_owned(), uri.clone())
    } else {
        (
            field(&t["album"]["name"]),
            t["album"]["uri"]
                .as_str()
                .and_then(spotify_uri)
                .filter(|s| s.starts_with("spotify:album:"))
                .unwrap_or_default(),
        )
    };
    Item {
        name,
        artist,
        artist_uri,
        cover,
        uri,
        album,
        album_uri,
        duration: t["duration_ms"].as_u64().unwrap_or(0),
        added: field(&t["release_date"]),
    }
}

#[path = "likes.rs"]
mod likes;
pub(crate) use likes::{cached_search, renew_cache, save_search};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Read {
    Search,
    Page(u8),
    Detail,
}

fn read_scope(job: &crate::remote::Job) -> Option<Read> {
    use crate::remote::Job;
    match job {
        Job::Search(..) => Some(Read::Search),
        Job::Next(_, tab, _) => Some(Read::Page(*tab)),
        Job::Detail(_) => Some(Read::Detail),
        Job::Like(..) | Job::Check(_) | Job::Cover(_) => None,
    }
}

enum Request {
    DesktopLikes(String, bool),
    EditLists(Item, Vec<Edit>, Sender<Edited>),
    Holding(String, Vec<String>, Sender<Vec<String>>),
    Validate(View, String),
    BlendInfo(String, Sender<Option<Item>>),
    Avatar(Sender<Result<(String, String)>>),
    Connect(crate::connect::Task, Sender<Result<crate::connect::Reply>>),
    Remote(
        crate::remote::Job,
        Sender<crate::remote::Answer>,
        Option<Weak<()>>,
    ),
    Login(String, Weak<()>),
    Get(View, String, usize, bool),
    MixPage(View, String, usize, Sender<Option<Collection>>),
    Logout,
}
enum Reply {
    LikesLimited(Instant, String),
    RestoredLikes(Box<Collection>, Duration),
    Library(Box<Collection>, bool, bool),
    DesktopBackup(Box<Collection>),
    Unchanged(View),
    SignedIn,
    Page(View, usize, Box<Collection>),
    SignedOut,
    Error(View, String),
}
fn page_path(view: View, id: &str, offset: usize) -> Result<String> {
    let base = match view {
        View::Likes => "me/tracks".into(),
        View::Lists => "me/playlists".into(),
        View::Playlist(_) if id.len() == 22 && id.bytes().all(|c| c.is_ascii_alphanumeric()) => {
            format!("playlists/{id}/items")
        }
        _ => return Err(tr("Sélection invalide.").into()),
    };
    Ok(format!("/v1/{base}?limit=50&offset={offset}"))
}
fn desktop_reply(owner: &str, force: bool, read: Result<Option<Vec<Item>>>) -> Reply {
    match read {
        Ok(Some(items)) => {
            let data = Collection::from_desktop(items);
            let stored = likes::save_desktop(owner, &data);
            Reply::Library(Box::new(data), false, stored)
        }
        Ok(None) => Reply::Unchanged(View::Likes),
        Err(msg) if force => match likes::restore_desktop(owner) {
            Some(data) => Reply::DesktopBackup(Box::new(data)),
            None => Reply::Error(View::Likes, msg),
        },
        Err(msg) => Reply::Error(View::Likes, msg),
    }
}

// Keep account changes as strict FIFO barriers. Only reorder work that has
// not started, so a user action never interrupts a write already in progress.
fn priority(req: &Request) -> u8 {
    use crate::{connect::Task, remote::Job};
    match req {
        Request::Remote(Job::Like(..), ..)
        | Request::EditLists(..)
        | Request::Holding(..)
        | Request::Connect(Task::Transfer(_) | Task::Control(..), _) => 0,
        Request::Avatar(_)
        | Request::BlendInfo(..)
        | Request::Remote(Job::Cover(_) | Job::Check(_), ..)
        | Request::Connect(Task::State, _)
        | Request::Get(View::Lists, ..) => 2,
        _ => 1,
    }
}
fn next_request(
    rx: &Receiver<Request>,
    pending: &mut std::collections::VecDeque<Request>,
) -> Option<Request> {
    if pending.is_empty() {
        pending.push_back(rx.recv().ok()?);
    }
    pending.extend(rx.try_iter().take(32usize.saturating_sub(pending.len())));
    let idx = pending
        .iter()
        .take_while(|r| !matches!(r, Request::Login(..) | Request::Logout))
        .enumerate()
        .min_by_key(|(_, r)| priority(r))
        .map_or(0, |(idx, _)| idx);
    pending.remove(idx)
}

fn worker(rx: Receiver<Request>, tx: Sender<Reply>) {
    let mut session = Session::default();
    let mut cache = views::Views::default();
    let mut desktop = crate::blends::desktop::Desktop::default();
    let mut mirror = likes::Mirror::default();
    let mut returning_from_desktop = false;
    let mut pending = std::collections::VecDeque::new();
    while let Some(req) = next_request(&rx, &mut pending) {
        if matches!(req, Request::Logout | Request::Login(..)) {
            cache = views::Views::default();
        }
        let msg = match req {
            Request::BlendInfo(uri, out) => {
                let data = uri
                    .strip_prefix("spotify:playlist:")
                    .and_then(|id| session.get(&format!("/v1/playlists/{id}")).ok())
                    .and_then(|v| parse(&v, true))
                    .filter(|item| item.uri == uri);
                let _ = out.send(data);
                continue;
            }
            Request::Avatar(out) => {
                let _ = out.send(session.get("/v1/me").map(|v| {
                    let mut owner = field(&v["uri"]);
                    if owner.is_empty() {
                        if let Some(id) = v["id"].as_str().filter(|id| !id.is_empty()) {
                            owner = format!("spotify:user:{id}");
                        }
                    }
                    (image(&v["images"]), owner)
                }));
                continue;
            }
            Request::EditLists(track, edits, out) => {
                let mut api = |method, path: &str, body: &str| session.lists(method, path, body);
                let done = edits
                    .into_iter()
                    .map(|edit| cache.edit(&track.uri, edit, &mut api))
                    .collect();
                let _ = out.send((track, done));
                continue;
            }
            Request::Holding(track, lists, out) => {
                let _ = out.send(cache.holding(&track, lists));
                continue;
            }
            Request::Connect(task, out) => {
                let _ = out.send(task.run(&mut session));
                continue;
            }
            Request::Remote(job, out, token) => {
                let current = || token.as_ref().is_none_or(|t| t.strong_count() > 0);
                if current() {
                    let answer =
                        cache.remote(job, |job| crate::remote::run(&mut session, job, current));
                    if matches!(&answer, crate::remote::Answer::Liked(..)) {
                        mirror.invalidate_freshness();
                    }
                    let _ = out.send(answer);
                }
                continue;
            }
            Request::Login(id, permit) => session
                .login(id, || permit.strong_count() > 0)
                .map(|_| {
                    mirror.reset();
                    Reply::SignedIn
                })
                .unwrap_or_else(|e| Reply::Error(View::Login, e)),
            Request::Logout => {
                mirror.reset();
                session = Session::default();
                crate::platform::secret::forget();
                match fs::remove_file(account::session_path()) {
                    Ok(()) => Reply::SignedOut,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Reply::SignedOut,
                    _ => Reply::Error(
                        View::Login,
                        tr("Impossible de retirer la session locale.").into(),
                    ),
                }
            }
            Request::MixPage(view, id, offset, out) => {
                let page = if view == View::Likes {
                    mirror.mix_page(offset, || {
                        let path = page_path(view, &id, offset).ok()?;
                        let raw = session.get(&path).ok()?;
                        if !raw["total"].is_u64()
                            || raw["offset"].as_u64().is_some_and(|at| at != offset as u64)
                        {
                            return None;
                        }
                        Collection::from_page(&raw, false).ok()
                    })
                } else {
                    cache
                        .page(view, &id, offset, false, |path| session.get(path))
                        .ok()
                };
                let _ = out.send(page);
                continue;
            }
            Request::Validate(view, id) => match cache.unchanged(&id, |path| session.get(path)) {
                Ok(true) => Reply::Unchanged(view),
                Ok(false) => cache
                    .page(view, &id, 0, false, |path| session.get(path))
                    .map(|page| Reply::Page(view, 0, Box::new(page)))
                    .unwrap_or_else(|e| Reply::Error(view, e)),
                Err(e) => Reply::Error(view, e),
            },
            Request::Get(View::Lists, ..) => cache
                .all_lists(|path| session.get(path))
                .map(|page| Reply::Page(View::Lists, 0, Box::new(page)))
                .unwrap_or_else(|e| Reply::Error(View::Lists, e)),
            Request::DesktopLikes(owner, force) => {
                returning_from_desktop = true;
                let read = crate::blends::desktop::profile(&owner)
                    .and_then(|(_, dir)| desktop.read(&dir, force));
                desktop_reply(&owner, force, read)
            }
            Request::Get(View::Likes, _, offset, refresh) => {
                let result = mirror.request(offset, refresh, |at| {
                    let path = page_path(View::Likes, "", at)?;
                    let raw = session.get(&path)?;
                    if raw["offset"].as_u64().is_some_and(|n| n as usize != at)
                        || !raw["total"].is_u64()
                    {
                        return Err(tr("Page de likes incomplète.").into());
                    }
                    Collection::from_page(&raw, false)
                });
                match result {
                    Ok(reply) => {
                        // An unchanged Web mirror can differ from the displayed Desktop list.
                        let resume = std::mem::take(&mut returning_from_desktop);
                        if resume && matches!(reply, Reply::Unchanged(View::Likes)) {
                            mirror.publish(false)
                        } else {
                            reply
                        }
                    }
                    Err(e) => match session.likes_limited_until() {
                        Some(until) => Reply::LikesLimited(until, e),
                        None => Reply::Error(View::Likes, e),
                    },
                }
            }
            Request::Get(view, id, offset, refresh) => cache
                .page(view, &id, offset, refresh, |path| session.get(path))
                .map(|page| Reply::Page(view, offset, Box::new(page)))
                .unwrap_or_else(|e| Reply::Error(view, e)),
        };
        if tx.send(msg).is_err() {
            break;
        }
    }
}
// Independent of page loading: a missing photo must never change the current
// view, its pending request or its error. Dropping this receiver on sign-out
// also discards late answers from the previous account.
#[derive(Default)]
struct Avatar {
    fallback: String,
    owner: String,
    url: String,
    pending: Option<Receiver<Result<(String, String)>>>,
    refresh: Option<std::time::Instant>,
}
impl Avatar {
    fn cached() -> Self {
        let mut avatar = Self::default();
        if !cfg!(test) && account::session_path().exists() {
            avatar.fallback = fs::read_to_string(crate::engine::home().join("avatar-local.txt"))
                .ok()
                .filter(|url| crate::art::profile_url(url))
                .unwrap_or_default();
            if let Some((owner, url)) = fs::read(crate::engine::home().join("avatar.json"))
                .ok()
                .and_then(|b| serde_json::from_slice::<(String, String)>(&b).ok())
            {
                if owner.starts_with("spotify:user:") && crate::art::profile_url(&url) {
                    avatar.owner = owner;
                    avatar.url = url;
                }
            }
        }
        avatar
    }
    fn save(&self) {
        if cfg!(test) {
            return;
        }
        let path = crate::engine::home().join("avatar.json");
        if self.owner.starts_with("spotify:user:") && crate::art::profile_url(&self.url) {
            if let Ok(bytes) = serde_json::to_vec(&(&self.owner, &self.url)) {
                let _ = fs::write(path, bytes);
            }
        } else {
            let _ = fs::remove_file(path);
        }
    }
}
const LIKES_RETURN_INTERVAL: Duration = Duration::from_secs(5 * 60);

pub struct Catalog {
    pub blends: crate::blends::Shelf,
    editing: Option<Receiver<Edited>>,
    sync_due: Option<Instant>,
    return_due: Option<Instant>,
    entering_likes: bool,
    edit_due: Option<Instant>,
    pub(crate) like_overlay: crate::features::LikeOverlay,
    pub background: bool,
    lists_due: Instant,
    pub library_changed: bool,
    pub partial_like_page: bool,
    refreshing_likes: bool,
    login_permit: Option<Arc<()>>,
    pub storage_failed: bool,
    pub likes_ready: bool,
    pub desktop_owner: Option<String>,
    pub desktop_backup: bool,
    pub fallback_enabled: bool,
    pub saved_desktop: Option<String>,
    limited_until: Option<Instant>,
    refresh_queued: bool,
    profile_pending: bool,
    desktop_edits: Vec<(Item, bool)>,
    blend_info: Vec<Receiver<Option<Item>>>,
    avatar: Avatar,
    pub results: Collection,
    pub detail: Collection,
    pub releases: Vec<Item>,
    pub credits: Vec<String>,
    pub entity: Item,
    pub answer: Option<Receiver<crate::remote::Answer>>,
    read: Option<(Read, Arc<()>, String, usize)>,
    pub connected: bool,
    pub pending: Option<View>,
    pub message: String,
    pub error: Option<View>,
    pub likes: Collection,
    pub lists: Collection,
    pub tracks: Collection,
    pub selected: Option<usize>,
    tx: Sender<Request>,
    rx: Receiver<Reply>,
}
impl Catalog {
    pub fn new() -> Self {
        let (tx, cmd) = channel();
        let (res, rx) = channel();
        thread::spawn(move || worker(cmd, res));
        let mut lists = likes::cached_playlist("library").unwrap_or_default();
        let blends = if !cfg!(test) && account::session_path().exists() {
            crate::blends::Shelf::open()
        } else {
            Default::default()
        };
        blends.merge(&mut lists.items);
        lists.items.sort_by_key(|i| !crate::blends::is(&i.uri));
        lists.total = lists.total.max(lists.items.len());
        Self {
            blends,
            editing: None,
            sync_due: None,
            return_due: None,
            entering_likes: false,
            edit_due: None,
            like_overlay: Default::default(),
            background: false,
            lists_due: Instant::now(),
            library_changed: false,
            partial_like_page: false,
            refreshing_likes: false,
            login_permit: None,
            storage_failed: false,
            likes_ready: false,
            desktop_owner: None,
            desktop_backup: false,
            fallback_enabled: true,
            saved_desktop: None,
            limited_until: None,
            refresh_queued: false,
            profile_pending: false,
            desktop_edits: vec![],
            blend_info: vec![],
            avatar: Avatar::cached(),
            results: Default::default(),
            detail: Collection::default(),
            releases: Vec::new(),
            credits: Vec::new(),
            entity: Item::default(),
            answer: None,
            read: None,
            connected: account::session_path().exists(),
            pending: None,
            message: String::new(),
            error: None,
            likes: Collection::default(),
            lists,
            tracks: Collection::default(),
            selected: None,
            tx,
            rx,
        }
    }
    pub(crate) fn edit_lists(&mut self, track: Item, edits: Vec<Edit>) -> Result<()> {
        if !self.connected || self.pending == Some(View::Login) {
            return Err(tr("Connecte ta bibliothèque Spotify.").into());
        }
        if self.editing.is_some() {
            return Err(tr("Un ajout est déjà en cours.").into());
        }
        let (tx, rx) = channel();
        self.tx
            .send(Request::EditLists(track, edits, tx))
            .map_err(|_| tr("Service indisponible."))?;
        self.editing = Some(rx);
        Ok(())
    }
    /// Playlists déjà connues pour contenir le titre, d'après les copies locales.
    pub(crate) fn holding(&self, track: String, lists: Vec<String>) -> Receiver<Vec<String>> {
        let (tx, rx) = channel();
        let _ = self.tx.send(Request::Holding(track, lists, tx));
        rx
    }
    pub(crate) fn poll_edits(&mut self) -> Option<Result<Edited>> {
        let r = match self.editing.as_ref()?.try_recv() {
            Ok(r) => Ok(r),
            Err(std::sync::mpsc::TryRecvError::Empty) => return None,
            Err(_) => Err(tr("Ajout interrompu.").into()),
        };
        self.editing = None;
        Some(r)
    }
    pub fn local_likes(&self) -> bool {
        self.desktop_owner.is_some()
    }
    pub fn restore_source(&mut self, settings: &Value) {
        self.fallback_enabled = settings["likes_fallback"]
            .as_bool()
            .unwrap_or(settings["likes_via_web"] != true);
        self.saved_desktop = settings["desktop_likes"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        // Old builds persisted the active source. Only restore the profile
        // hint while connected. The Web API remains the primary source.
        self.desktop_owner = if !self.connected && settings["offline_likes"] == true {
            self.saved_desktop.clone()
        } else {
            None
        };
    }
    fn local_profile(&self) -> Option<String> {
        let known = self.avatar.owner.trim_start_matches("spotify:user:");
        let hint = if known.is_empty() {
            self.saved_desktop.as_deref().unwrap_or("")
        } else {
            known
        };
        crate::blends::desktop::profile(hint)
            .ok()
            .map(|(id, _)| id)
            .or_else(|| self.saved_desktop.clone().filter(|id| id == hint))
    }
    pub fn switch_source(&mut self) -> Result<()> {
        if self.pending.is_some() {
            return Err(tr("Chargement en cours. Réessaie dans un instant.").into());
        }
        if self.connected {
            self.fallback_enabled = !self.fallback_enabled;
            if self.local_likes() && !self.fallback_enabled {
                self.desktop_owner = None;
                self.reload_source();
            } else if self.fallback_enabled
                && self.limited_until.is_some_and(|t| t > Instant::now())
            {
                self.load(View::Likes, true);
            }
            return Ok(());
        }
        self.desktop_owner = if self.local_likes() {
            None
        } else {
            let id = crate::blends::desktop::profile("")?.0;
            self.saved_desktop = Some(id.clone());
            Some(id)
        };
        self.reload_source();
        Ok(())
    }
    pub fn refresh_likes(&mut self) {
        if self.pending.is_some() {
            self.refresh_queued = !self.refreshing_likes;
        } else {
            self.load(View::Likes, true);
        }
    }
    // /me can finish after the first local load. Never keep displaying the
    // local profile if the connected account turns out to be different.
    pub fn align_profile(&mut self) -> bool {
        if !self.profile_pending || self.pending.is_some() {
            return false;
        }
        self.profile_pending = false;
        let known = self.avatar.owner.trim_start_matches("spotify:user:");
        if !self.local_likes() || known.is_empty() || self.desktop_owner.as_deref() == Some(known) {
            return false;
        }
        let new = crate::blends::desktop::profile(known)
            .ok()
            .map(|(id, _)| id);
        if new == self.desktop_owner {
            return false;
        }
        self.saved_desktop = new.clone();
        self.desktop_owner = new;
        self.reload_source();
        true
    }
    fn reload_source(&mut self) {
        self.desktop_edits.clear();
        self.desktop_backup = false;
        self.likes_ready = false;
        self.like_overlay = Default::default();
        self.likes = Collection::default();
        self.sync_due = None;
        self.return_due = None;
        self.edit_due = None;
        self.error = None;
        self.message.clear();
        self.load(View::Likes, false);
    }
    // Preserve acknowledged edits until the Desktop cache catches up.
    pub fn note_edit(&mut self, item: Item, liked: bool) {
        self.desktop_edits.retain(|(e, _)| e.uri != item.uri);
        self.desktop_edits.push((item, liked));
    }
    fn reconcile(&mut self, data: &mut Collection) {
        if self.desktop_edits.is_empty() {
            return;
        }
        self.desktop_edits.retain(|(item, yes)| {
            let pos = data.items.iter().position(|v| v.uri == item.uri);
            if pos.is_some() == *yes {
                return false;
            }
            if let Some(i) = pos {
                data.items.remove(i);
            } else {
                data.items.insert(0, item.clone());
            }
            true
        });
        *data = Collection::from_desktop(std::mem::take(&mut data.items));
    }
    // A burst of confirmed writes gets just one head check, even on a different screen.
    pub(crate) fn schedule_like_sync(&mut self) {
        self.edit_due = Some(Instant::now() + Duration::from_secs(16));
    }
    pub fn maintain_lists(&mut self, active: View) {
        if self.connected
            && self.pending.is_none()
            && self.answer.is_none()
            && self.lists_due <= Instant::now()
            && self.error != Some(View::Login)
            && (!matches!(active, View::Playlist(_)) || self.lists.fetched == 0)
        {
            self.load(View::Lists, true);
            self.background = self.pending == Some(View::Lists);
        }
    }
    pub(crate) fn on_view_change(&mut self, view: View) {
        // Defer the decision until SQLite or another pending job has finished.
        self.entering_likes = view == View::Likes;
    }
    fn schedule_likes(&mut self, now: Instant, remaining: Duration) {
        self.sync_due = Some(now + remaining);
        let age = likes::FRESH_FOR.saturating_sub(remaining);
        self.return_due =
            (!self.local_likes()).then(|| now + LIKES_RETURN_INTERVAL.saturating_sub(age));
    }
    pub fn maintain_likes(&mut self, active: View) {
        if (!self.connected && !self.local_likes())
            || self.pending.is_some()
            || self.answer.is_some()
            || self.error == Some(View::Login)
        {
            return;
        }
        let now = Instant::now();
        let quota = self.limited_until;
        // Consume an entry just once. Passing the five-minute mark while still
        // reading the page must not shorten the regular fifteen-minute timer.
        let entered = std::mem::take(&mut self.entering_likes);
        let due = if let Some(t) = self.edit_due {
            now >= t
        } else {
            active == View::Likes
                && (self.sync_due.is_some_and(|t| now >= t)
                    || (entered && self.return_due.is_some_and(|t| now >= t)))
        };
        if !due || (!self.local_likes() && quota.is_some_and(|t| now < t)) {
            return;
        }
        self.request(View::Likes, true, None);
        self.background = self.pending == Some(View::Likes);
    }
    pub fn add_blend(&mut self, uri: String) {
        let known = self
            .lists
            .items
            .iter()
            .any(|i| i.uri == uri && i.name != "Blend" && !i.cover.is_empty());
        self.blends.register(Item {
            uri: uri.clone(),
            ..Default::default()
        });
        self.merge_blends();
        if !known {
            let (tx, rx) = channel();
            if self.tx.send(Request::BlendInfo(uri, tx)).is_ok() {
                self.blend_info.push(rx);
            }
        }
        self.blends.refresh();
    }
    pub fn poll_blends(&mut self) -> bool {
        if !self.connected || self.pending == Some(View::Login) {
            return false;
        }
        let mut changed = self.blends.poll(&self.avatar.owner);
        self.blend_info.retain(|rx| match rx.try_recv() {
            Ok(Some(item)) => {
                self.blends.register(item);
                changed = true;
                false
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => true,
            _ => false,
        });
        if changed {
            self.merge_blends();
            if let Some(i) = self
                .selected
                .filter(|i| self.blend_view(View::Playlist(*i)))
            {
                self.show_blend(i)
            }
        }
        changed
    }
    pub fn merge_blends(&mut self) {
        self.blends.merge(&mut self.lists.items);
        self.remember_profile();
        self.lists.total = self.lists.total.max(self.lists.items.len());
    }
    pub fn blend_view(&self, view: View) -> bool {
        matches!(view,View::Playlist(i) if self.lists.items.get(i).is_some_and(|l|crate::blends::is(&l.uri)))
    }
    pub fn show_blend(&mut self, i: usize) {
        let items = self.blends.tracks(&self.lists.items[i].uri);
        self.selected = Some(i);
        self.tracks = Collection {
            total: items.len(),
            fetched: items.len(),
            items,
            ..Default::default()
        };
        if self.error == Some(View::Playlist(i)) {
            self.error = None;
        }
    }
    pub fn playlist_target(&self, v: &Item) -> bool {
        // Si /me n'a pas encore répondu, le profil Spotify local suffit.
        let known = self.avatar.owner.strip_prefix("spotify:user:");
        let owner = known.or(self.saved_desktop.as_deref()).unwrap_or("");
        v.uri.starts_with("spotify:playlist:")
            && !crate::blends::is(&v.uri)
            && v.artist_uri != "spotify:user:spotify"
            && !v.artist.eq_ignore_ascii_case("Spotify")
            && (owner.is_empty()
                || v.artist_uri.is_empty()
                || v.artist_uri.strip_prefix("spotify:user:") == Some(owner)
                || self.lists.collaborative.contains(&v.uri))
    }
    fn remember_profile(&mut self) {
        // Quota épuisé : /me ne répond pas, mais les titres affichés viennent déjà
        // de ce profil local. Une réponse de /me pour un autre compte l'efface.
        let local = match &self.desktop_owner {
            Some(id) if self.avatar.owner.is_empty() => format!("spotify:user:{id}"),
            _ => String::new(),
        };
        let owner = if local.is_empty() {
            &self.avatar.owner
        } else {
            &local
        };
        let url = self.blends.profile_image(owner, &self.lists.items);
        if !url.is_empty() && url != self.avatar.fallback {
            self.avatar.fallback = url.to_owned();
            if !cfg!(test) {
                let _ = fs::write(crate::engine::home().join("avatar-local.txt"), url);
            }
        }
    }
    pub fn avatar(&self) -> &str {
        if self.connected {
            if self.avatar.url.is_empty() {
                &self.avatar.fallback
            } else {
                &self.avatar.url
            }
        } else {
            ""
        }
    }
    pub fn poll_avatar(&mut self) -> bool {
        use std::time::{Duration, Instant};
        if !self.connected || self.pending == Some(View::Login) {
            return false;
        }
        if self.avatar().is_empty() {
            self.remember_profile();
            if !self.avatar().is_empty() {
                return true;
            }
        }
        let photo = &mut self.avatar;
        if let Some(rx) = &photo.pending {
            let reply = match rx.try_recv() {
                Err(std::sync::mpsc::TryRecvError::Empty) => return false,
                result => result.ok().and_then(Result::ok),
            };
            photo.pending = None;
            if let Some((url, owner)) = reply {
                let owner_changed = owner != photo.owner;
                if owner_changed {
                    self.profile_pending = true;
                    photo.fallback.clear();
                    if !cfg!(test) {
                        let _ = fs::remove_file(crate::engine::home().join("avatar-local.txt"));
                    }
                }
                photo.owner = owner;
                photo.refresh = Some(Instant::now() + Duration::from_secs(1800));
                let changed = url != photo.url || owner_changed;
                photo.url = url;
                if changed {
                    photo.save();
                    self.remember_profile();
                }
                return changed;
            }
        }
        if self.pending.is_none() && photo.refresh.is_none_or(|t| t <= Instant::now()) {
            let (tx, rx) = channel();
            photo.refresh = Some(Instant::now() + Duration::from_secs(120));
            if self.tx.send(Request::Avatar(tx)).is_ok() {
                photo.pending = Some(rx);
            }
        }
        false
    }
    /// Vide les listes et les corrections de likes qui s'y rapportent.
    pub(crate) fn forget_collections(&mut self) {
        self.like_overlay = Default::default();
        self.results = Default::default();
        self.detail = Default::default();
        self.likes = Default::default();
        self.lists = Default::default();
        self.tracks = Default::default();
        self.selected = None;
    }
    pub fn data(&self, v: View) -> Option<&Collection> {
        match v {
            View::Results => Some(&self.results),
            View::Artist | View::Album => Some(&self.detail),
            View::Likes => Some(&self.likes),
            View::Lists => Some(&self.lists),
            View::Playlist(i) if self.selected == Some(i) => Some(&self.tracks),
            _ => None,
        }
    }
    fn send(&mut self, v: View, request: Request) {
        if self.pending.is_some() {
            return;
        }
        self.error = None;
        self.message.clear();
        let refresh = matches!(&request, Request::Get(View::Likes, _, 0, true));
        let check = refresh || matches!(&request, Request::DesktopLikes(..));
        if self.tx.send(request).is_ok() {
            self.refreshing_likes = refresh;
            if check && self.edit_due.is_some_and(|t| t <= Instant::now()) {
                self.edit_due = None;
            }
            self.pending = Some(v)
        } else {
            self.message = tr("Service indisponible. Relance Spotilight.").into();
            self.error = Some(v);
        }
    }
    pub fn mix_page(&self, view: View, id: String, offset: usize) -> Receiver<Option<Collection>> {
        let (tx, rx) = channel();
        if self.connected && !(view == View::Likes && self.local_likes()) {
            let _ = self.tx.send(Request::MixPage(view, id, offset, tx));
        }
        rx
    }
    pub fn finish_remote(&mut self) {
        self.read = None;
        self.answer = None;
    }
    pub fn cancel_read(&mut self, stale: impl FnOnce(Read) -> bool) -> Option<Read> {
        let (scope, ..) = self.read.as_ref()?;
        let scope = *scope;
        if !stale(scope) {
            return None;
        }
        self.finish_remote();
        Some(scope)
    }
    pub fn remote(&mut self, job: crate::remote::Job) {
        let (tx, rx) = channel();
        let read = read_scope(&job).map(|scope| {
            use crate::remote::Job;
            let (query, offset) = match &job {
                Job::Search(q, at) | Job::Next(q, _, at) => (q, *at),
                Job::Detail(uri) => (uri, 0),
                _ => unreachable!(),
            };
            (scope, Arc::new(()), query.clone(), offset)
        });
        if let (Some((a, _, q, at)), Some((b, _, other, offset))) = (&self.read, &read) {
            if a == b && q == other && at == offset {
                return;
            }
        }
        let token = read.as_ref().map(|(_, owner, ..)| Arc::downgrade(owner));
        if self.tx.send(Request::Remote(job, tx, token)).is_ok() {
            self.read = read;
            self.answer = Some(rx);
        }
    }
    pub fn connect(&self, task: crate::connect::Task) -> Receiver<Result<crate::connect::Reply>> {
        let (tx, rx) = channel();
        let _ = self.tx.send(Request::Connect(task, tx));
        rx
    }
    pub fn login(&mut self, id: String) {
        if self.pending.is_some() {
            return;
        }
        let permit = Arc::new(());
        self.send(View::Login, Request::Login(id, Arc::downgrade(&permit)));
        if self.pending == Some(View::Login) {
            self.login_permit = Some(permit);
        }
    }
    pub fn authorizing(&self) -> bool {
        self.login_permit.is_some()
    }
    pub fn cancel_login(&mut self) {
        self.login_permit = None;
    }
    pub fn logout(&mut self) {
        self.send(View::Login, Request::Logout)
    }
    pub fn load(&mut self, v: View, refresh: bool) {
        self.request(v, refresh, None);
    }
    pub fn request(&mut self, v: View, refresh: bool, at: Option<usize>) {
        if v == View::Likes {
            if self.pending.is_some() {
                return;
            }
            if self.connected && self.limited_until.is_some_and(|t| Instant::now() >= t) {
                self.limited_until = None;
                self.desktop_owner = None;
                self.desktop_backup = false;
                self.desktop_edits.clear();
                self.edit_due = None;
                self.send(v, Request::Get(v, String::new(), 0, true));
                return;
            }
            if let Some(owner) = self.desktop_owner.clone() {
                if refresh || !self.likes_ready {
                    let force = !self.likes_ready
                        || self.desktop_backup
                        || !self.desktop_edits.is_empty()
                        || self.error == Some(View::Likes);
                    self.send(v, Request::DesktopLikes(owner, force));
                }
                return;
            }
        }
        if matches!(v, View::Results | View::Artist | View::Album)
            || !self.connected
            || self.pending.is_some()
        {
            return;
        }
        let mut id = String::new();
        if let View::Playlist(i) = v {
            let Some(list) = self.lists.items.get(i) else {
                return;
            };
            if crate::blends::is(&list.uri) {
                self.show_blend(i);
                return;
            }
            id = list.uri.rsplit(':').next().unwrap_or_default().to_owned();
            if self.selected == Some(i) && !refresh && at.is_none() && self.tracks.fetched > 0 {
                if page_path(v, &id, 0).is_ok() {
                    self.send(v, Request::Validate(v, id));
                }
                return;
            }
            if self.selected != Some(i) {
                self.tracks = Collection::default();
                self.selected = Some(i);
            }
        }
        let Some(data) = self.data(v) else { return };
        if !refresh && data.fetched > 0 && !data.more {
            return;
        }
        let offset = if refresh {
            0
        } else {
            at.or_else(|| data.next_offset(0, 0, false, true))
                .unwrap_or(data.fetched)
        };
        let offset = if v == View::Likes && !refresh && self.likes_ready {
            self.like_overlay.raw_offset(offset)
        } else {
            offset
        };
        self.send(v, Request::Get(v, id, offset, refresh))
    }
    pub fn poll(&mut self) -> Option<View> {
        if self.pending.is_none() && std::mem::take(&mut self.refresh_queued) {
            self.load(View::Likes, true);
        }
        let msg = self.rx.try_recv().ok()?;
        self.pending = None;
        self.login_permit = None;
        self.partial_like_page = false;
        self.refreshing_likes = false;
        let background = self.background;
        self.background = false;
        self.library_changed = false;
        self.storage_failed = false;
        let now = Instant::now();
        let msg = if let Reply::LikesLimited(until, reason) = msg {
            self.limited_until = Some(until);
            if let Some(owner) = self
                .fallback_enabled
                .then(|| self.local_profile())
                .flatten()
            {
                self.saved_desktop = Some(owner.clone());
                self.desktop_owner = Some(owner.clone());
                self.background = background;
                self.send(View::Likes, Request::DesktopLikes(owner, true));
                return None;
            }
            Reply::Error(View::Likes, reason)
        } else {
            msg
        };
        let (msg, remaining) = match msg {
            Reply::RestoredLikes(data, left) => (Reply::Library(data, true, true), left),
            other => (other, Duration::ZERO),
        };
        let interval = if self.local_likes() {
            Duration::from_secs(30)
        } else {
            likes::FRESH_FOR
        };
        match &msg {
            Reply::Page(View::Lists, ..) => self.lists_due = now + Duration::from_secs(900),
            Reply::Error(View::Lists, _) => self.lists_due = now + Duration::from_secs(120),
            Reply::Library(_, cached, stored) => {
                self.desktop_backup = false;
                self.likes_ready = true;
                self.library_changed = true;
                self.storage_failed = !*stored;
                self.schedule_likes(now, if *cached { remaining } else { interval });
            }
            Reply::DesktopBackup(_) => {
                self.desktop_backup = true;
                self.library_changed = !self.likes_ready || self.likes.more;
                self.return_due = None;
                self.sync_due = Some(now + Duration::from_secs(30));
            }
            Reply::Unchanged(View::Likes) => {
                self.likes_ready = true;
                self.schedule_likes(now, interval);
                if !self.local_likes() && !self.like_overlay.is_empty() {
                    self.undo_like_overlay();
                    self.library_changed = true;
                }
            }
            Reply::Error(View::Likes, _) => {
                self.return_due = None;
                self.sync_due = Some(
                    now + if self.local_likes() {
                        Duration::from_secs(30)
                    } else {
                        LIKES_RETURN_INTERVAL
                    },
                );
            }
            Reply::SignedIn | Reply::SignedOut => {
                self.lists_due = now;
                self.sync_due = None;
                self.return_due = None;
                self.entering_likes = false;
                self.edit_due = None;
                self.likes_ready = false;
            }
            _ => {}
        }
        if matches!(
            msg,
            Reply::Library(..)
                | Reply::Unchanged(View::Likes)
                | Reply::DesktopBackup(_)
                | Reply::Error(View::Likes, _)
        ) {
            if let Some(until) = self.limited_until {
                self.sync_due = Some(if self.local_likes() {
                    self.sync_due.unwrap_or(until).min(until)
                } else {
                    until
                });
            }
        }
        match msg {
            Reply::RestoredLikes(..) | Reply::LikesLimited(..) => unreachable!(),
            Reply::DesktopBackup(mut data) => {
                if !self.likes_ready || self.likes.more {
                    self.reconcile(&mut data);
                    self.like_overlay = Default::default();
                    self.likes = *data;
                    self.likes_ready = true;
                }
                Some(View::Likes)
            }
            Reply::Library(mut data, _, _) => {
                if self.local_likes() {
                    self.reconcile(&mut data);
                }
                self.like_overlay = Default::default();
                self.likes = *data;
                Some(View::Likes)
            }
            Reply::Unchanged(view) => Some(view),
            Reply::SignedIn | Reply::SignedOut => {
                self.desktop_owner = None;
                self.desktop_backup = false;
                self.profile_pending = false;
                self.limited_until = None;
                self.refresh_queued = false;
                self.saved_desktop = None;
                self.desktop_edits.clear();
                self.avatar = Avatar::default();
                self.blend_info.clear();
                if !cfg!(test) {
                    let _ = fs::remove_file(crate::engine::home().join("avatar.json"));
                    let _ = fs::remove_file(crate::engine::home().join("avatar-local.txt"));
                    let _ = fs::remove_file(crate::engine::home().join("blends.json"));
                    self.blends = crate::blends::Shelf::open();
                }
                self.connected = matches!(msg, Reply::SignedIn);
                self.results = Default::default();
                self.detail = Collection::default();
                self.releases.clear();
                self.credits.clear();
                self.entity = Item::default();
                self.answer = None;
                self.read = None;
                self.like_overlay = Default::default();
                self.likes = Collection::default();
                self.lists = Collection::default();
                self.tracks = Collection::default();
                self.selected = None;
                Some(View::Login)
            }
            Reply::Error(View::Lists, _) if background && !self.lists.items.is_empty() => {
                Some(View::Lists)
            }
            Reply::Error(view, e) => {
                self.error = Some(view);
                self.message = e;
                Some(view)
            }
            Reply::Page(view, offset, page) => {
                let mut page = *page;
                if view == View::Lists && offset == 0 {
                    self.selected = None;
                    self.tracks = Collection::default();
                }
                if view == View::Likes {
                    self.undo_like_overlay();
                }
                let data = match view {
                    View::Lists => &mut self.lists,
                    View::Likes => &mut self.likes,
                    _ => &mut self.tracks,
                };
                if view != View::Lists {
                    data.place(offset, page);
                    self.partial_like_page = view == View::Likes && data.more;
                    self.library_changed = view == View::Likes && !data.more;
                } else if offset == 0 {
                    std::mem::swap(data, &mut page)
                } else if data.fetched == offset {
                    page.items.retain(|p| {
                        !crate::blends::is(&p.uri) || !data.items.iter().any(|l| l.uri == p.uri)
                    });
                    data.append(page);
                }
                if view == View::Lists {
                    self.merge_blends();
                    if offset == 0 {
                        self.lists.items.sort_by_key(|i| !crate::blends::is(&i.uri));
                    }
                }
                Some(view)
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_expired_visible_likes_revalidate_and_manual_refresh_is_coalesced() {
        let mut c = Catalog::new();
        let (tx, rx) = channel();
        let (reply, out) = channel();
        c.connected = true;
        c.tx = tx;
        c.rx = out;
        let before = Instant::now();
        reply
            .send(Reply::RestoredLikes(
                Box::default(),
                Duration::from_secs(42),
            ))
            .unwrap();
        assert_eq!(c.poll(), Some(View::Likes));
        assert!(c.sync_due.unwrap() >= before + Duration::from_secs(42));
        assert!(c.sync_due.unwrap() <= Instant::now() + Duration::from_secs(42));
        c.maintain_likes(View::Likes);
        assert!(rx.try_recv().is_err());
        c.refresh_likes();
        c.refresh_likes();
        assert!(matches!(
            rx.try_recv(),
            Ok(Request::Get(View::Likes, _, 0, true))
        ));
        reply.send(Reply::Unchanged(View::Likes)).unwrap();
        c.poll();
        c.poll();
        assert!(rx.try_recv().is_err());
        assert!(c.sync_due.unwrap() >= before + likes::FRESH_FOR);
        c.sync_due = Some(Instant::now());
        c.maintain_likes(View::Album);
        assert!(rx.try_recv().is_err());
        c.maintain_likes(View::Likes);
        assert!(matches!(
            rx.try_recv(),
            Ok(Request::Get(View::Likes, _, 0, true))
        ));
        assert!(c.background);
    }

    #[test]
    fn only_a_new_visit_uses_the_five_minute_interval() {
        let mut c = Catalog::new();
        let (tx, rx) = channel();
        let (reply, out) = channel();
        c.connected = true;
        c.tx = tx;
        c.rx = out;
        c.on_view_change(View::Likes);
        reply
            .send(Reply::RestoredLikes(
                Box::default(),
                Duration::from_secs(610),
            ))
            .unwrap();
        c.poll();
        c.maintain_likes(View::Likes);
        assert!(rx.try_recv().is_err());
        // Staying on screen after five minutes must still wait for 15 minutes.
        c.return_due = Some(Instant::now());
        c.maintain_likes(View::Likes);
        assert!(rx.try_recv().is_err());
        c.on_view_change(View::Album);
        c.on_view_change(View::Likes);
        c.pending = Some(View::Lists);
        c.maintain_likes(View::Likes);
        assert!(rx.try_recv().is_err());
        c.pending = None;
        c.maintain_likes(View::Likes);
        assert!(matches!(
            rx.try_recv(),
            Ok(Request::Get(View::Likes, _, 0, true))
        ));
        c.on_view_change(View::Album);
        c.on_view_change(View::Likes);
        let before = Instant::now();
        reply.send(Reply::Unchanged(View::Likes)).unwrap();
        c.poll();
        c.maintain_likes(View::Likes);
        assert!(rx.try_recv().is_err());
        assert!(c.return_due.unwrap() >= before + Duration::from_secs(300));
        assert!(c.sync_due.unwrap() >= before + Duration::from_secs(900));
    }

    #[test]
    fn restart_uses_age_of_sqlite_snapshot_and_respects_cooldown() {
        let mut c = Catalog::new();
        let (tx, rx) = channel();
        let (reply, out) = channel();
        c.connected = true;
        c.tx = tx;
        c.rx = out;
        c.on_view_change(View::Likes);
        reply
            .send(Reply::RestoredLikes(
                Box::default(),
                Duration::from_secs(600),
            ))
            .unwrap();
        c.poll();
        c.maintain_likes(View::Likes);
        assert!(matches!(
            rx.try_recv(),
            Ok(Request::Get(View::Likes, _, 0, true))
        ));
        c.fallback_enabled = false;
        let until = Instant::now() + Duration::from_secs(1800);
        reply
            .send(Reply::LikesLimited(until, "429".into()))
            .unwrap();
        c.poll();
        c.on_view_change(View::Album);
        c.on_view_change(View::Likes);
        c.maintain_likes(View::Likes);
        assert!(rx.try_recv().is_err());
        assert_eq!(c.sync_due, Some(until));
    }

    #[test]
    fn leaving_likes_cancels_periodic_checks_even_after_quota_expires() {
        let mut c = Catalog::new();
        let (tx, rx) = channel();
        c.connected = true;
        c.tx = tx;
        c.desktop_owner = Some("test".into());
        c.sync_due = Some(Instant::now());
        c.on_view_change(View::Likes);
        c.on_view_change(View::Album);
        c.maintain_likes(View::Album);
        c.limited_until = Some(Instant::now());
        c.maintain_likes(View::Album);
        assert!(rx.try_recv().is_err());
        c.on_view_change(View::Likes);
        c.maintain_likes(View::Likes);
        assert!(matches!(
            rx.try_recv(),
            Ok(Request::Get(View::Likes, _, 0, true))
        ));
    }

    #[test]
    fn confirmed_edits_share_one_delayed_sync_while_away() {
        let mut c = Catalog::new();
        let (tx, rx) = channel();
        c.tx = tx;
        c.connected = true;
        c.schedule_like_sync();
        c.schedule_like_sync();
        c.maintain_likes(View::Album);
        assert!(rx.try_recv().is_err());
        c.edit_due = Some(Instant::now());
        c.limited_until = Some(Instant::now() + Duration::from_secs(60));
        c.maintain_likes(View::Album);
        assert!(rx.try_recv().is_err());
        c.limited_until = None;
        c.maintain_likes(View::Album);
        assert!(matches!(
            rx.try_recv(),
            Ok(Request::Get(View::Likes, _, 0, true))
        ));
        assert!(c.edit_due.is_none());
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn cancelled_login_does_not_open_a_browser_or_replace_the_account() {
        let mut c = Catalog::new();
        let (tx, rx) = channel();
        c.tx = tx;
        c.connected = true;
        c.login("0123456789abcdef0123456789abcdef".into());
        let Request::Login(id, permit) = rx.try_recv().unwrap() else {
            panic!()
        };
        assert!(c.authorizing());
        c.cancel_login();
        assert!(!c.authorizing());
        assert_eq!(permit.strong_count(), 0);
        let mut session = Session::default();
        assert!(session
            .login(id, || permit.strong_count() > 0)
            .unwrap_err()
            .contains("annulée"));
        assert!(c.connected);
    }

    #[test]
    fn queued_clicks_precede_metadata_without_crossing_account_boundaries() {
        use crate::remote::Job;
        let (tx, rx) = channel();
        let mut pending = std::collections::VecDeque::new();
        tx.send(Request::Avatar(channel().0)).unwrap();
        tx.send(Request::Get(View::Likes, String::new(), 0, true))
            .unwrap();
        tx.send(Request::Remote(
            Job::Like("a".into(), true),
            channel().0,
            None,
        ))
        .unwrap();
        tx.send(Request::Remote(
            Job::Like("a".into(), false),
            channel().0,
            None,
        ))
        .unwrap();
        tx.send(Request::Logout).unwrap();
        tx.send(Request::Login("b".into(), Weak::new())).unwrap();
        tx.send(Request::Remote(
            Job::Like("b".into(), true),
            channel().0,
            None,
        ))
        .unwrap();
        drop(tx);
        let mut next = || next_request(&rx, &mut pending);
        assert!(matches!(
            next(),
            Some(Request::Remote(Job::Like(_, true), ..))
        ));
        assert!(matches!(
            next(),
            Some(Request::Remote(Job::Like(_, false), ..))
        ));
        assert!(matches!(next(), Some(Request::Get(View::Likes, ..))));
        assert!(matches!(next(), Some(Request::Avatar(_))));
        assert!(matches!(next(), Some(Request::Logout)));
        assert!(matches!(next(), Some(Request::Login(..))));
        assert!(matches!(
            next(),
            Some(Request::Remote(Job::Like(_, true), ..))
        ));
        assert!(next().is_none());
    }

    #[test]
    fn identical_inflight_reads_share_a_receiver_but_not_different_pages() {
        use crate::remote::Job;
        let mut c = Catalog::new();
        let (tx, rx) = channel();
        c.tx = tx;
        c.remote(Job::Next("abc".into(), 1, 10));
        c.remote(Job::Next("abc".into(), 1, 10));
        let Request::Remote(_, _, Some(token)) = rx.try_recv().unwrap() else {
            panic!()
        };
        assert!(rx.try_recv().is_err());
        assert!(token.upgrade().is_some());
        c.remote(Job::Next("abc".into(), 1, 20));
        assert!(token.upgrade().is_none());
        assert!(matches!(
            rx.try_recv(),
            Ok(Request::Remote(Job::Next(_, 1, 20), ..))
        ));
    }

    #[test]
    fn dropping_read_token_invalidates_queued_queries_but_never_likes() {
        use crate::remote::Job;
        let mut catalog = Catalog::new();
        let (tx, rx) = channel();
        catalog.tx = tx;
        catalog.remote(Job::Next("abc".into(), 2, 10));
        let Request::Remote(_, _, Some(token)) = rx.recv().unwrap() else {
            panic!()
        };
        assert_eq!(catalog.cancel_read(|s| s == Read::Detail), None);
        assert!(token.upgrade().is_some());
        assert_eq!(catalog.cancel_read(|_| true), Some(Read::Page(2)));
        assert!(token.upgrade().is_none());
        assert!(catalog.answer.is_none());
        catalog.remote(Job::Like("uri".into(), true));
        assert_eq!(catalog.cancel_read(|_| true), None);
        assert!(catalog.answer.is_some());
        assert!(matches!(rx.recv().unwrap(), Request::Remote(_, _, None)));
    }

    #[test]
    fn profile_photo_does_not_consume_page_requests_or_survive_logout() {
        let mut catalog = Catalog::new();
        let (tx, rx) = channel();
        catalog.connected = true;
        catalog.pending = Some(View::Likes);
        catalog.avatar.pending = Some(rx);
        tx.send(Ok(("avatar".into(), "spotify:user:example".into())))
            .unwrap();
        assert!(catalog.poll_avatar());
        assert_eq!(catalog.avatar(), "avatar");
        assert_eq!(catalog.pending, Some(View::Likes));
        let (tx, rx) = channel();
        catalog.rx = rx;
        tx.send(Reply::SignedOut).unwrap();
        assert_eq!(catalog.poll(), Some(View::Login));
        assert!(catalog.avatar.url.is_empty());
        assert!(catalog.avatar.pending.is_none());
    }
    #[test]
    fn saved_and_playlist_tracks_have_navigation_links() {
        let artist = "spotify:artist:2234567890123456789012";
        let album = "spotify:album:3234567890123456789012";
        let track = json!({
            "uri":"spotify:track:1234567890123456789012",
            "artists":[{"name":"Léa","uri":artist},{"name":"Ana","uri":"spotify:artist:4234567890123456789012"}],
            "album":{"name":"Lune","uri":album}
        });
        for row in [json!({"track":track}), json!({"item":track})] {
            let item = parse(&row, false).unwrap();
            assert_eq!(item.album_uri, album);
            assert_eq!(item.artist_uri, artist);
            assert_eq!(item.artist, "Léa, Ana");
        }
    }

    #[test]
    fn pages() {
        let track = json!({"name":"Été","uri":"spotify:track:1234567890123456789012","duration_ms":90000,"artists":[{"name":"Léa"}],"album":{"name":"A"}});
        let mut likes=Collection::from_page(&json!({"next":"next","total":3,"items":[{"track":track,"added_at":"2026-03-25T00:00:00Z"},{"track":null}]}),false).unwrap();
        assert_eq!(likes.items[0].added, "2026-03-25T00:00:00Z");
        assert_eq!(likes.fetched, 2);
        assert!(likes.more);
        likes.append(
            Collection::from_page(
                &json!({"items":[{"item":track}],"total":3,"next":null}),
                false,
            )
            .unwrap(),
        );
        assert_eq!(likes.items[1].artist, "Léa");
        assert!(!likes.more);
        assert_eq!(likes.fetched, 3);
        assert_eq!(
            page_path(View::Likes, "", 50).unwrap(),
            "/v1/me/tracks?limit=50&offset=50"
        );
        assert!(page_path(View::Playlist(3), "../../invalid", 0).is_err());
    }
    #[test]
    fn playlist_destinations_are_owned_or_shared() {
        let mut c = Catalog::new();
        c.avatar.owner = "spotify:user:me".into();
        let data = json!({"items":[{"uri":"spotify:playlist:1234567890123456789012","owner":{"uri":"spotify:user:me"}},{"uri":"spotify:playlist:2234567890123456789012","owner":{"uri":"spotify:user:other"}},{"uri":"spotify:playlist:3234567890123456789012","owner":{"uri":"spotify:user:other"},"collaborative":true},{"uri":"spotify:playlist:4234567890123456789012","owner":{"uri":"spotify:user:spotify"}}]});
        c.lists = Collection::from_page(&data, true).unwrap();
        assert_eq!(
            c.lists
                .items
                .iter()
                .map(|t| c.playlist_target(t))
                .collect::<Vec<_>>(),
            [true, false, true, false]
        );
    }
    #[test]
    fn playlist_entries() {
        let v = json!({"items":[{"name":"Test","uri":"spotify:playlist:1234567890123456789012","items":{"total":95},"owner":{"display_name":"Prénom"}}]});
        let c = Collection::from_page(&v, true).unwrap();
        assert_eq!(c.items[0].album, "95 titres");
        assert_eq!(
            page_path(View::Playlist(0), "1234567890123456789012", 0).unwrap(),
            "/v1/playlists/1234567890123456789012/items?limit=50&offset=0"
        );
    }
}

#[cfg(test)]
mod virtual_pages {
    use super::*;
    fn page(total: usize) -> Collection {
        Collection {
            total,
            items: vec![Item::default(); 50],
            positions: (0..50).collect(),
            fetched: 50,
            more: true,
            ..Default::default()
        }
    }
    #[test]
    fn jump_to_last_page_then_read_backward() {
        let mut data = Collection::default();
        data.place(0, page(4000));
        assert_eq!(data.next_offset(3988, 12, false, false), Some(3950));
        data.place(3950, page(4000));
        assert_eq!(data.positions.len(), 4000);
        assert_eq!(data.positions[3999], 99);
        assert_eq!(data.fetched, 100);
        assert_eq!(data.next_offset(0, 12, true, false), Some(3900));
        assert_eq!(data.next_offset(1978, 12, false, false), Some(1950));
        data.place(1950, page(4000));
        assert_eq!(data.positions[1978], 128);
        assert_eq!(data.positions[3999], 99);
        data.place(0, page(50));
        assert_eq!(data.items.len(), 50);
        assert!(!data.more);
    }
}

#[cfg(test)]
mod local_tests {
    use super::*;
    #[test]
    #[ignore = "Vérifie le dernier instantané SQLite du profil local sans lire les fichiers Spotify"]
    fn desktop_snapshot_offline() {
        let mut c = Catalog::new();
        let (profile, _) = crate::blends::desktop::profile("").unwrap();
        c.restore_source(&serde_json::json!({"desktop_likes":profile}));
        let (tx, rx) = channel();
        c.rx = rx;
        tx.send(desktop_reply(
            &profile,
            true,
            Err("Cache indisponible".into()),
        ))
        .unwrap();
        assert_eq!(c.poll(), Some(View::Likes));
        assert!(c.desktop_backup && c.likes_ready && c.likes.total > 0);
        assert!(c
            .likes
            .items
            .iter()
            .all(|i| !i.name.is_empty() && !i.uri.is_empty()));
        println!("Titres restaurés depuis SQLite {}", c.likes.total);
    }
    #[test]
    fn connected_starts_on_web_and_only_falls_back_on_quota() {
        let mut c = Catalog::new();
        c.connected = true;
        c.restore_source(&serde_json::json!({"desktop_likes":"test","likes_via_web":false}));
        assert!(!c.local_likes() && c.fallback_enabled);
        let (tx, rx) = channel();
        c.tx = tx;
        let (answer, out) = channel();
        c.rx = out;
        c.load(View::Likes, false);
        assert!(matches!(
            rx.recv().unwrap(),
            Request::Get(View::Likes, _, 0, false)
        ));
        answer
            .send(Reply::Error(View::Likes, "403".into()))
            .unwrap();
        assert_eq!(c.poll(), Some(View::Likes));
        assert!(!c.local_likes() && rx.try_recv().is_err());
        c.refresh_likes();
        assert!(matches!(
            rx.recv().unwrap(),
            Request::Get(View::Likes, _, 0, true)
        ));
        let until = Instant::now() + Duration::from_secs(8);
        answer
            .send(Reply::LikesLimited(until, "429".into()))
            .unwrap();
        assert!(c.poll().is_none());
        assert!(matches!(rx.recv().unwrap(), Request::DesktopLikes(_, true)));
        answer.send(Reply::Unchanged(View::Likes)).unwrap();
        assert_eq!(c.poll(), Some(View::Likes));
        assert_eq!(c.sync_due, Some(until));
        c.refresh_likes();
        assert!(matches!(
            rx.recv().unwrap(),
            Request::DesktopLikes(_, false)
        ));
        c.refresh_likes();
        assert!(rx.try_recv().is_err());
        answer.send(Reply::Unchanged(View::Likes)).unwrap();
        c.poll();
        c.limited_until = Some(Instant::now());
        c.poll();
        assert!(matches!(
            rx.try_recv(),
            Ok(Request::Get(View::Likes, _, 0, true))
        ));
        assert!(!c.local_likes());
    }
    #[test]
    fn local_photo_replaces_an_unavailable_profile() {
        const PHOTO: &str = "https://i.scdn.co/image/ab6775700000ee85aaaaaaaaaaaaaaaa";
        let mut c = Catalog::new();
        c.connected = true;
        c.pending = None;
        c.blends = crate::blends::Shelf::with_photo("spotify:user:me", PHOTO);
        // Aucun profil connu : ne rien deviner.
        c.poll_avatar();
        assert_eq!(c.avatar(), "");
        c.desktop_owner = Some("other".into());
        c.poll_avatar();
        assert_eq!(c.avatar(), "");
        c.desktop_owner = Some("me".into());
        assert!(c.poll_avatar());
        assert_eq!(c.avatar(), PHOTO);
        // Le compte connecté est finalement un autre.
        let (tx, rx) = channel();
        c.avatar.pending = Some(rx);
        tx.send(Ok((String::new(), "spotify:user:new".into())))
            .unwrap();
        assert!(c.poll_avatar());
        c.poll_avatar();
        assert_eq!(c.avatar(), "");
    }
    #[test]
    fn desktop_snapshot_is_replaced_by_live_changes() {
        let mut c = Catalog::new();
        c.desktop_owner = Some("test".into());
        let (tx, rx) = channel();
        c.rx = rx;
        let list = |id: &str| {
            Box::new(Collection::from_desktop(vec![Item {
                uri: id.into(),
                ..Default::default()
            }]))
        };
        tx.send(Reply::DesktopBackup(list("old"))).unwrap();
        assert_eq!(c.poll(), Some(View::Likes));
        assert!(c.desktop_backup && c.likes_ready);
        assert_eq!(c.likes.items[0].uri, "old");
        tx.send(Reply::Library(list("fresh"), false, true)).unwrap();
        assert_eq!(c.poll(), Some(View::Likes));
        assert!(!c.desktop_backup && c.likes_ready && c.library_changed);
        assert_eq!(c.likes.items[0].uri, "fresh");
        assert!(c.sync_due.unwrap() <= Instant::now() + Duration::from_secs(30));
    }
    #[test]
    fn local_mode_never_asks_web_for_likes() {
        let mut c = Catalog::new();
        let (tx, rx) = channel();
        c.tx = tx;
        c.connected = true;
        c.desktop_owner = Some("test".into());
        c.load(View::Likes, false);
        assert!(matches!(rx.try_recv(), Ok(Request::DesktopLikes(_, true))));
        c.pending = None;
        c.likes_ready = true;
        c.sync_due = Some(Instant::now());
        c.maintain_likes(View::Likes);
        assert!(matches!(rx.try_recv(), Ok(Request::DesktopLikes(_, false))));
        drop(c.mix_page(View::Likes, String::new(), 50));
        assert!(rx.try_recv().is_err());
        c.pending = None;
        c.switch_source().unwrap();
        assert!(matches!(
            rx.try_recv(),
            Ok(Request::Get(View::Likes, _, 0, _))
        ));
    }
    #[test]
    fn edits_survive_stale_desktop_updates() {
        let mut c = Catalog::new();
        let first = Item {
            uri: "first".into(),
            ..Default::default()
        };
        let last = Item {
            uri: "last".into(),
            ..Default::default()
        };
        c.note_edit(first.clone(), false);
        c.note_edit(last, true);
        let mut data = Collection::from_desktop(vec![first]);
        c.reconcile(&mut data);
        assert_eq!(data.items[0].uri, "last");
        assert_eq!(data.positions, [0]);
        assert_eq!(c.desktop_edits.len(), 2);
        c.reconcile(&mut data);
        assert!(c.desktop_edits.is_empty());
    }
}
