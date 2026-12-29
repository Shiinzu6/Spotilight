use crate::catalog::{Catalog, View};
use crate::langue::tr;
use crate::{
    art,
    engine::{self, Engine, Update},
    jam,
    player::{command, spotify_uri, Item, Player},
};
use serde_json::{json, Value};
use std::{
    fs,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Survol seulement : détail de la mémoire.
    Memory,
    Go(View),
    NavBack,
    NavNext,
    Sidebar,
    Panel,
    LikeCurrent,
    TrackDots(crate::track_menu::Source),
    TrackChoice(crate::track_menu::Choice),
    DismissTrackMenu,
    TrackMenuBack,
    TrackPage(bool),
    AddTrackTo(usize),
    Pick(crate::playlist_picker::Pick),
    SleepMinutes(u8),
    Like(usize),
    PlayRecent(usize),
    Global,
    ClearGlobal,
    SuggestPlay(usize),
    SuggestLike(usize),
    SuggestStep(bool),
    ShowResults,
    ResultTab(u8),
    RetryPage,
    ResultOpen(u8, usize),
    ResultPlay(u8, usize),
    Reconnect,
    RefreshDevices,
    CastHelp,
    Transfer(usize),
    ArtMode,
    Portrait,
    Lyrics,
    ExpandLyrics,
    FullPreview,
    BackToNow,
    PasteLyrics,
    FollowLyrics,
    LyricAt(u64),
    ExpandLibrary,
    SearchLists,
    ToggleGrid,
    Density,
    PlayQueued(usize),
    RemoveQueued(usize),
    DropQueued(usize, bool),
    Sort,
    Refresh,
    More,
    SignIn,
    Authorize,
    CancelLogin,
    Later,
    InstallSoloist,
    SignOut,
    Dashboard,
    CopyRedirect,
    StartList,
    OpenItem,
    OpenArtist(usize),
    OpenAlbum(usize),
    OpenRelease(usize),
    MoreTracks,
    AllReleases,
    FilterReleases(u8),
    ArtistLikes,
    ViewDiscography,
    ProfileMenu,
    CloseMenu,
    Preferences,
    Adjust(crate::preferences::Setting),
    /// Installe la version proposée, sinon vérifie.
    Update,
    EntityArtist,
    CurrentArtist,
    CurrentAlbum,
    SuggestArtist(usize),
    SuggestAlbum(usize),
    RetryDetail,
    Mini,
    ExitMini,
    Minimize,
    Maximize,
    Quit,
    Jam,
    Dj,
    Host,
    Join,
    History,
    Search,
    Clear,
    Home,
    Mute,
    OpenDesktop,
    KeyPage,
    Setup,
    PasteKey,
    SaveKey,
    Start,
    Download,
    Settings,
    Back,
    Demo,
    Play,
    Next,
    Prev,
    Shuffle,
    Repeat,
    Volume,
    Opacity,
    PastelHue,
    Seek,
    Paste,
    OpenBlend,
    PasteBlend,
    BlendField,
    SaveBlend,
    CloseBlend,
    Pin,
    Queue,
    Pins,
    Launch(usize),
    Remove(usize),
    Activate,
}
struct SearchResult {
    view: View,
    sort: u8,
    query: String,
    count: usize,
    ids: Vec<usize>,
}
pub struct App {
    pub pane: crate::panels::Pane,
    pub online: crate::features::Online,
    results: std::cell::RefCell<Option<SearchResult>>,
    index_text: std::cell::RefCell<Vec<String>>,
    pub preview_slider: Option<(Action, u64)>,
    pub load_all: bool,
    defer_art: bool,
    last_request: Instant,
    pub web: Catalog,
    pub view: View,
    pub previous: Vec<crate::explore::Location>,
    pub forward: Vec<crate::explore::Location>,
    pub release_indices: Vec<usize>,
    pub more_tracks: bool,
    pub all_releases: bool,
    pub release_filter: u8,
    pub jump_shelf: bool,
    pub import: Option<crate::blend_input::Dialog>,
    pub profile_menu: bool,
    pub track_menu: Option<crate::track_menu::Menu>,
    pub picker: Option<crate::playlist_picker::Picker>,
    pub sleep_until: Option<Instant>,
    pub audio: crate::audio::Audio,
    pub options: crate::preferences::Options,
    pub updater: crate::update::Updater,
    pub select_all: bool,
    pub expanded: bool,
    pub slide: crate::slide::Slide,
    pub left_width: i32,
    pub right_width: i32,
    pub list_mode: bool,
    pub page: crate::layout::Motion,
    pub now_scroll: crate::layout::Motion,
    pub hot_handle: Option<crate::layout::Handle>,
    pub drag: Option<crate::layout::Drag>,
    pub rail: crate::layout::Motion,
    pub hot_scroll: Option<crate::layout::Handle>,
    pub dense: bool,
    pub panel: bool,
    pub immersive: bool,
    pub portrait: bool,
    pub mix: crate::mix::Mix,
    pub order: crate::library_order::Order,
    pub list_offset: usize,
    pub sort: u8,
    pub maximized: bool,
    pub cover_color: crate::palette::CoverColor,
    pub library: art::Library,
    pub jam_open: bool,
    pub host_status: Option<std::sync::mpsc::Receiver<&'static str>>,
    pub jam_info: String,
    pub connect: crate::connect::Connect,
    pub lyrics_large: bool,
    pub lyrics_direct: bool,
    pub lyrics: crate::lyrics::Panel,
    pub searching: bool,
    pub filter_progress: f32,
    pub caret_visible: bool,
    pub caret_start: Instant,
    pub query: String,
    pub history: bool,
    pub rows: usize,
    volume_before_mute: u64,
    pub engine: Option<Engine>,
    pub player: Player,
    pub prefs: bool,
    pub demo: bool,
    pub pins: Vec<(String, String)>,
    pub favorites: bool,
    pub offset: usize,
    pub notice: String,
    pub until: Option<Instant>,
    pub ram: usize,
    pub audio_ram: usize,
    memory_time: Instant,
    queue_request: Option<Instant>,
    pub(crate) local_queue: Option<crate::queue_edit::LocalQueue>,
    pub(crate) queue_edits: crate::track_actions::QueueEdits,
    last_second: u64,
    pub(crate) guide: crate::onboarding::Guide,
    pub installed: bool,
    pub configured: bool,
}

fn saved() -> std::path::PathBuf {
    engine::home().join("raccourcis.json")
}
fn marker() -> std::path::PathBuf {
    engine::home().join("configured")
}

impl App {
    pub fn new(autostart: bool) -> Self {
        let pins: Vec<(String, String)> = fs::read(saved())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let mut a = Self {
            pane: crate::panels::Pane::Now,
            online: Default::default(),
            results: Default::default(),
            index_text: Default::default(),
            preview_slider: None,
            load_all: false,
            defer_art: false,
            last_request: Instant::now(),
            web: Catalog::new(),
            view: View::Login,
            previous: vec![],
            release_indices: vec![],
            more_tracks: false,
            all_releases: false,
            release_filter: 0,
            jump_shelf: false,
            import: None,
            profile_menu: false,
            track_menu: None,
            picker: None,
            sleep_until: None,
            audio: crate::audio::Audio::load(),
            options: Default::default(),
            updater: Default::default(),
            select_all: false,
            forward: vec![],
            expanded: true,
            slide: Default::default(),
            left_width: 420,
            right_width: 420,
            list_mode: false,
            page: Default::default(),
            now_scroll: Default::default(),
            hot_handle: None,
            drag: None,
            rail: Default::default(),
            hot_scroll: None,
            dense: false,
            panel: true,
            immersive: true,
            portrait: false,
            mix: Default::default(),
            order: crate::library_order::Order::load(),
            list_offset: 0,
            sort: 0,
            maximized: false,
            cover_color: Default::default(),
            library: art::Library::new(),
            jam_open: false,
            host_status: None,
            jam_info: String::new(),
            connect: Default::default(),
            lyrics_large: false,
            lyrics_direct: false,
            lyrics: Default::default(),
            searching: false,
            filter_progress: 0.,
            caret_visible: false,
            caret_start: Instant::now(),
            query: String::new(),
            history: false,
            rows: 4,
            volume_before_mute: 50,
            engine: None,
            player: Player::default(),
            prefs: false,
            demo: false,
            pins: pins
                .into_iter()
                .filter(|(u, _)| spotify_uri(u).is_some())
                .collect(),
            favorites: false,
            offset: 0,
            notice: String::new(),
            until: None,
            ram: engine::app_ram(),
            audio_ram: 0,
            memory_time: Instant::now(),
            queue_request: None,
            local_queue: None,
            queue_edits: Default::default(),
            last_second: 0,
            guide: Default::default(),
            installed: engine::binary().is_file(),
            configured: marker().exists(),
        };
        a.guide.key_unsaved = fs::read(marker()).is_ok_and(|v| v == b"0");
        if autostart {
            a.restore_layout();
        }
        if autostart && a.configured && a.installed {
            a.start();
            a.navigate(
                if a.guide.deferred && !a.web.connected && !a.web.local_likes() {
                    View::Queue
                } else {
                    View::Likes
                },
            );
        }
        a
    }
    pub fn ready(&self) -> bool {
        self.demo || self.engine.as_ref().is_some_and(|e| e.connected) && self.player.paired
    }
    pub fn tell(&mut self, msg: &str) {
        self.notice = msg.to_owned();
        self.until = Some(Instant::now() + Duration::from_secs(6));
    }
    /// Arrête Soloist et oublie la lecture en cours.
    pub(crate) fn stop_engine(&mut self) {
        self.local_queue = None;
        self.engine = None;
        self.player = Player::default();
        self.mix = Default::default();
    }
    pub(crate) fn remember_key(&mut self) {
        self.configured = true;
        self.guide.key_unsaved = false;
        let _ = fs::write(marker(), b"1");
    }
    /// Une nouvelle clé remplace l'ancienne : rien n'est sûr avant la réponse de Soloist.
    pub(crate) fn doubt_key(&mut self) {
        if self.configured {
            self.guide.key_unsaved = true;
            let _ = fs::write(marker(), b"0");
        }
    }
    pub fn start(&mut self) {
        if self.guide.installing.is_some() || self.guide.key.saving.is_some() {
            return;
        }
        self.guide.engine_error = None;
        self.guide.key = Default::default();
        self.stop_engine();
        self.prefs = false;
        self.demo = false;
        self.notice.clear();
        self.installed = engine::binary().is_file();
        match Engine::spawn() {
            Ok(e) => self.engine = Some(e),
            Err(_) => {
                self.guide.engine_error =
                    Some(tr("Soloist ne démarre pas. Vérifie son installation."))
            }
        }
    }
    pub fn preview_drag(&mut self, action: Action, pct: u64) {
        let first = self.preview_slider.is_none();
        self.preview_slider = Some((action, pct));
        if first || self.player.volume_ready() {
            self.flush_volume();
        }
    }
    fn flush_volume(&mut self) {
        if let Some((Action::Volume, pct)) = self.preview_slider {
            if pct != self.player.display_volume() {
                self.send(json!({"type":"command","command":"set_volume","volume":pct.min(100)}));
            }
        }
    }
    pub(crate) fn invalidate_like_filter(&mut self) {
        if self.view == View::Likes {
            self.results.get_mut().take();
            self.index_text.get_mut().clear();
        }
    }
    pub fn tick(&mut self) -> bool {
        if self.player.volume_ready() {
            self.flush_volume();
        }
        let expired = self.player.expire_seek() | self.player.expire_volume();
        if expired && !self.demo && self.player.paired {
            self.send(command("get_state"));
        }
        let second = self.player.position() / 1000;
        let mut dirty =
            self.connect_tick() | self.online_tick() || expired || second != self.last_second;
        if self.sleep_until.is_some_and(|end| Instant::now() >= end) {
            self.sleep_until = None;
            if self.player.playing() {
                self.send(command("pause"));
            }
            self.tell(tr("Minuteur de veille terminé."));
            dirty = true;
        }
        dirty |= self.picker_tick();
        dirty |= self.view == View::Preferences && crate::account::api_stats_changed();
        let caret = !self.select_all
            && (self.online.focus
                || self.searching
                || self.import.is_some()
                || self.picker.is_some())
            && self.caret_start.elapsed().as_millis() % 1060 < 530;
        dirty |= self.caret_visible != caret;
        self.caret_visible = caret;
        let saved_blend = if self.web.pending == Some(View::Lists) {
            if let View::Playlist(i) = self.view {
                self.web.lists.items.get(i).map(|p| p.uri.clone())
            } else {
                None
            }
        } else {
            None
        };
        if let Some(done) = self.web.poll() {
            if done == View::Lists {
                if let Some(index) = saved_blend
                    .and_then(|uri| self.web.lists.items.iter().position(|v| v.uri == uri))
                {
                    self.view = View::Playlist(index);
                    if self.web.blend_view(self.view) {
                        self.web.show_blend(index);
                    }
                } else if matches!(self.view, View::Playlist(_)) {
                    self.navigate(View::Lists);
                }
            }
            if done == View::Login {
                if self.web.error == Some(View::Login) {
                    self.guide.login_error = Some(self.web.message.clone());
                } else {
                    self.guide.reset_login();
                    self.guide.deferred = false;
                }
            }
            if self.web.partial_like_page {
                self.merge_like_page();
            } else if self.web.library_changed {
                self.invalidate_like_checks();
                if self.web.desktop_backup {
                    self.tell(tr(
                        "Dernière copie des titres likés enregistrée par Spotilight.",
                    ));
                }
            }
            if self.web.storage_failed {
                self.tell(crate::os!(
                    tr("Sauvegarde des likes indisponible sur ce PC."),
                    tr("Sauvegarde des likes indisponible sur ce Mac.")
                ));
            }
            self.results.get_mut().take();
            if done == self.view {
                self.index_text.get_mut().clear();
            }
            dirty = true;
            if self.web.error.is_none() {
                if done == View::Login {
                    if !cfg!(test) {
                        self.save_layout();
                    }
                    self.connect = Default::default();
                    if self.jam_open && self.web.connected {
                        self.refresh_devices();
                    }
                    self.online = Default::default();
                    self.previous.clear();
                    self.forward.clear();
                    self.list_offset = 0;
                    self.rail.jump(0);
                    self.navigate(if self.web.connected {
                        View::Likes
                    } else {
                        View::Login
                    });
                } else if matches!(self.view, View::Likes | View::Lists | View::Playlist(_))
                    && self.web.data(self.view).is_none_or(|d| d.fetched == 0)
                    && self.view != done
                    && !(self.view == View::Likes && self.web.likes_ready)
                {
                    self.web.load(self.view, false);
                }
            } else if self.view != done || self.web.data(self.view).is_some_and(|d| d.fetched > 0) {
                self.tell(&self.web.message.clone());
            }
            if self.web.error.is_some() || self.web.data(self.view).is_none_or(|d| !d.more) {
                self.load_all = false;
            }
        }
        if let Some(rx) = &self.options.quality_request {
            match rx.try_recv() {
                Ok(msg) => {
                    self.options.quality_request = None;
                    self.tell(msg);
                    dirty = true;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.options.quality_request = None
                }
                _ => {}
            }
        }
        if let Some(rx) = &self.host_status {
            match rx.try_recv() {
                Ok(msg) => {
                    self.jam_info = msg.into();
                    self.host_status = None;
                    dirty = true;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.jam_info = tr(jam::MANUAL).into();
                    self.host_status = None;
                    dirty = true;
                }
                _ => {}
            }
        }
        self.last_second = second;
        dirty |= self
            .updater
            .tick(self.options.updates && !self.demo && !cfg!(test));
        if self.until.is_some_and(|t| Instant::now() > t) {
            self.notice.clear();
            self.until = None;
            dirty = true;
        }
        if self.memory_time.elapsed() >= Duration::from_secs(2) {
            self.memory_time = Instant::now();
            let ram = engine::app_ram();
            let audio = self.engine.as_ref().map(Engine::memory).unwrap_or_default();
            // Redessiner pour un seul Mo coûterait plus de mémoire qu'il n'en montre.
            if (ram + audio).abs_diff(self.ram + self.audio_ram) >= 2_000_000 {
                dirty |= self.options.memory;
                self.ram = ram;
                self.audio_ram = audio;
            }
        }
        dirty |= self.poll_installation();
        dirty |= self.poll_key();
        let mut events = vec![];
        if let Some(engine) = &mut self.engine {
            let prev = (engine.connected, engine.advice);
            let update = engine.update(&mut events);
            dirty |= prev != (engine.connected, engine.advice);
            match update {
                Update::Wait => {}
                Update::Failed(msg) => {
                    self.stop_engine();
                    self.guide.engine_error = Some(msg);
                    return true;
                }
            }
        }
        dirty |= !events.is_empty();
        for ev in events {
            if self.connect.selected.is_some() {
                if ev["is_active"] == true || ev["type"] == "auth_state" && ev["logged_in"] == false
                {
                    self.connect.local();
                } else if ev["type"] != "auth_state" {
                    continue;
                }
            }
            if ev["type"] == "track_changed" && self.pane == crate::panels::Pane::Now {
                self.now_scroll.jump(0);
            }
            self.local_event(&ev);
            if self.local_queue.is_some() && ev["type"] == "queue_changed" {
                continue;
            }
            if ev["type"] == "queue_changed" {
                let added = self.queue_edits.observe(&ev);
                self.player
                    .group_queue(&ev, &self.mix, &self.queue_edits.confirmed);
                if let Some(position) = added {
                    self.tell(tr("Titre ajouté à la file d’attente"));
                    if self.panel && self.pane == crate::panels::Pane::Queue {
                        let row = self
                            .player
                            .queue_order
                            .iter()
                            .position(|&i| i + 1 == position)
                            .unwrap_or_default();
                        self.now_scroll.jump((row.saturating_sub(2) * 64) as i32);
                    }
                }
                let requested = self
                    .queue_request
                    .take()
                    .is_some_and(|t| t.elapsed() < Duration::from_secs(8));
                let truncated = ["upcoming", "previous"]
                    .iter()
                    .any(|k| ev[*k].as_array().is_some_and(|q| q.len() == 10));
                if self.web.connected && !self.demo && crate::blends::is(&self.player.context.uri) {
                    if truncated && !requested {
                        self.send(json!({"type":"command","command":"get_queue","limit":0}));
                    } else if self.web.blends.capture(
                        &self.player.context.uri,
                        &self.player.item,
                        &ev,
                    ) {
                        if let Some(i) = self.web.selected.filter(|&i| {
                            self.web
                                .lists
                                .items
                                .get(i)
                                .is_some_and(|v| v.uri == self.player.context.uri)
                        }) {
                            self.web.show_blend(i);
                            self.results.get_mut().take();
                            self.index_text.get_mut().clear();
                        }
                    }
                } else if truncated
                    && !requested
                    && self.panel
                    && matches!(
                        self.pane,
                        crate::panels::Pane::Queue | crate::panels::Pane::History
                    )
                {
                    self.send(json!({"type":"command","command":"get_queue","limit":0}));
                }
            }
            if ev["type"] == "auth_state" && !self.configured {
                self.remember_key();
            }
            if ev["type"] == "error" {
                self.tell(tr(
                    "Commande refusée par Soloist. Vérifie l’appareil actif.",
                ));
            }
            for cmd in self
                .player
                .event(&ev)
                .into_iter()
                .chain(if self.local_queue.is_none() {
                    self.mix.event(&ev)
                } else {
                    Vec::new()
                })
            {
                self.send(cmd);
            }
            if self.web.connected
                && !self.demo
                && matches!(
                    ev["type"].as_str(),
                    Some("playback_state" | "context_changed" | "auth_state")
                )
                && self.web.blends.activate(&self.player.context)
            {
                self.web.merge_blends();
                self.send(json!({"type":"command","command":"get_queue","limit":0}));
            }
            if ev["type"] == "track_changed" && !self.player.item.name.is_empty() {
                if self.options.show_now
                    && self.view != View::Preferences
                    && !self.jam_open
                    && !(self.panel
                        && matches!(
                            self.pane,
                            crate::panels::Pane::Lyrics | crate::panels::Pane::History
                        ))
                {
                    self.show_pane(crate::panels::Pane::Now);
                }
                if self.options.notify {
                    self.tell(&format!(
                        "{}  ·  {}",
                        self.player.item.name, self.player.item.artist
                    ));
                }
            }
        }

        if self.ready() && !self.demo {
            if !matches!(self.view, View::Results | View::Artist | View::Album)
                && self.web.pending.is_none()
                && self.web.error.is_none()
            {
                if let Some(d) = self.web.data(self.view) {
                    let direct = self.indexed().is_some();
                    let at = if direct {
                        d.next_offset(self.offset, self.rows, self.sort == 2, self.load_all)
                    } else if self.load_all
                        || (!self.query.is_empty()
                            && matches!(self.view, View::Likes | View::Playlist(_)))
                        || (d.positions.is_empty()
                            && self.query.is_empty()
                            && self.offset + self.rows >= d.items.len())
                    {
                        d.next_offset(0, 0, false, true)
                    } else {
                        None
                    };
                    if let Some(at) = at {
                        let urgent = direct && self.visible(0).contains(&crate::catalog::MISSING);
                        if self.last_request.elapsed()
                            >= Duration::from_millis(if urgent { 125 } else { 450 })
                        {
                            self.last_request = Instant::now();
                            self.web.request(self.view, false, Some(at));
                        }
                    }
                }
            }
            if !self.online.waiting && !self.load_all && self.page.pos == self.page.target {
                self.web.maintain_likes(self.view);
                self.web.maintain_lists(self.view);
            }
            dirty |= self.web.poll_avatar();
            if self.web.align_profile() {
                self.invalidate_like_checks();
                self.results.get_mut().take();
                self.index_text.get_mut().clear();
                dirty = true;
            }
            if self.web.poll_blends() {
                self.results.get_mut().take();
                self.index_text.get_mut().clear();
                dirty = true;
            }
            let items = if let Some(d) = self.web.data(self.view) {
                &d.items
            } else if self.history {
                &self.player.history
            } else {
                &self.player.queue
            };
            self.order.refresh(&self.web.lists.items);
            let visible = self.visible(10);
            let hero = match self.view {
                View::Artist | View::Album => self.web.entity.cover.as_str(),
                View::Playlist(i) => self.web.lists.items.get(i).map_or("", |t| t.cover.as_str()),
                _ => "",
            };
            let blend = match self.view {
                View::Playlist(i) => self.web.lists.items.get(i).map_or("", |t| t.uri.as_str()),
                _ => "",
            };
            let urls = [self.player.item.cover.as_str(), hero, self.web.avatar()]
                .into_iter()
                .chain(self.web.blends.photos(blend))
                .chain(crate::results::covers(
                    &self.web.results,
                    self.online.tab,
                    self.offset,
                    if self.view == View::Results {
                        self.rows + 4
                    } else {
                        0
                    },
                ))
                .chain(
                    self.release_indices
                        .iter()
                        .filter_map(|&i| self.web.releases.get(i))
                        .map(|t| t.cover.as_str()),
                )
                .chain(
                    self.web
                        .results
                        .items
                        .iter()
                        .take(if self.online.focus { 5 } else { 0 })
                        .map(|t| t.cover.as_str()),
                )
                .chain(
                    visible
                        .iter()
                        .take(self.rows)
                        .filter(|_| !self.favorites)
                        .filter_map(|&i| items.get(i))
                        .map(|t| t.cover.as_str()),
                )
                .chain(crate::panels::playback_covers(
                    self.panel.then_some(self.pane),
                    &self.player,
                    &self.now_scroll,
                ))
                .chain(
                    (self.list_offset.saturating_sub(1)..self.list_offset + 20)
                        .filter_map(|i| self.web.lists.items.get(self.order.index(i)))
                        .map(|p| p.cover.as_str()),
                )
                .chain(
                    visible
                        .iter()
                        .skip(self.rows)
                        .filter(|_| !self.favorites)
                        .filter_map(|&i| items.get(i))
                        .map(|t| t.cover.as_str()),
                )
                .chain(
                    items
                        .iter()
                        .take(self.offset.min(items.len()))
                        .rev()
                        .take(6)
                        .map(|t| t.cover.as_str()),
                );
            let loaded = self.library.update(urls);
            // The scrolling pane already draws the newest thumbnails. Refresh
            // stationary artwork once the motion ends, not on every arrival.
            let scrolling_page = self.page.pos != self.page.target
                && matches!(self.view, View::Likes | View::Playlist(_));
            let scrolling_list = self.panel
                && self.now_scroll.pos != self.now_scroll.target
                && matches!(
                    self.pane,
                    crate::panels::Pane::Queue | crate::panels::Pane::History
                );
            if self.options.glass && (scrolling_page || scrolling_list) {
                self.defer_art |= loaded;
            } else {
                dirty |= loaded | std::mem::take(&mut self.defer_art);
            }
        }
        if !self.demo && self.connect.selected.is_none() && !self.connect.transferring {
            let waiting = self.mix.waiting();
            if let Some(cmd) = self.mix.poll(&self.web) {
                self.send(cmd);
            } else if waiting && !self.mix.waiting() {
                self.tell(tr("Aucun titre disponible pour le mélange."));
                dirty = true;
            }
        }
        dirty |= self.check_queue_edits();
        dirty |= self.tick_local_queue();
        self.sync_pastel();
        dirty | self.lyrics_tick()
    }
    pub fn items(&self) -> &[Item] {
        if let Some(data) = self.web.data(self.view) {
            return &data.items;
        }
        if matches!(self.view, View::Playlist(_) | View::Login) {
            return &[];
        }
        if self.history {
            &self.player.history
        } else {
            &self.player.queue
        }
    }
    pub fn indexed(&self) -> Option<&[usize]> {
        if self.sort == 1 || !self.query.is_empty() {
            return None;
        }
        self.web
            .data(self.view)
            .map(|d| d.positions.as_slice())
            .filter(|v| !v.is_empty())
    }
    pub fn row_count(&self) -> usize {
        if let Some(pos) = self.indexed() {
            return pos.len();
        }
        if !self.query.is_empty() {
            return self.filtered().len();
        }
        if self.favorites {
            self.pins.len()
        } else {
            self.items().len()
        }
    }
    pub fn visible(&self, extra: usize) -> Vec<usize> {
        if self.view == View::Results {
            return crate::results::visible_tracks(self, extra);
        }
        let range = self.offset..(self.offset + self.rows + extra).min(self.row_count());
        if let Some(pos) = self.indexed() {
            // Une position sans titre reste une ligne en attente.
            let known = self.items().len();
            return range
                .map(|i| {
                    if self.sort == 2 {
                        pos[pos.len() - 1 - i]
                    } else {
                        pos[i]
                    }
                })
                .map(|i| match i {
                    crate::catalog::UNAVAILABLE => i,
                    _ if i < known => i,
                    _ => crate::catalog::MISSING,
                })
                .collect();
        }
        if self.query.is_empty() && self.sort == 0 {
            return range.collect();
        }
        self.filtered()
            .into_iter()
            .skip(self.offset)
            .take(self.rows + extra)
            .collect()
    }
    pub fn filtered(&self) -> Vec<usize> {
        if self.demo
            || self.web.data(self.view).is_none()
            || (self.sort != 1 && self.query.is_empty())
        {
            return self.filter_uncached();
        }
        let count = self.items().len();
        let mut results = self.results.borrow_mut();
        if let Some(cache) = results.as_ref() {
            if cache.view == self.view
                && cache.sort == self.sort
                && cache.query == self.query
                && cache.count == count
            {
                return cache.ids.clone();
            }
        }
        let ids = self.filter_uncached();
        *results = Some(SearchResult {
            view: self.view,
            sort: self.sort,
            query: self.query.clone(),
            count,
            ids: ids.clone(),
        });
        ids
    }
    fn filter_uncached(&self) -> Vec<usize> {
        let query = self.query.trim().to_lowercase();
        let include = |s: &str| query.is_empty() || s.to_lowercase().contains(&query);
        if self.favorites {
            self.pins
                .iter()
                .enumerate()
                .filter(|(_, t)| include(&t.1))
                .map(|(i, _)| i)
                .collect()
        } else {
            let items = self.items();
            let positions = self
                .web
                .data(self.view)
                .map(|d| d.positions.as_slice())
                .filter(|p| !p.is_empty());
            let mut index = self.index_text.borrow_mut();
            let use_index = !self.demo
                && !query.is_empty()
                && matches!(self.view, View::Likes | View::Playlist(_) | View::Lists);
            if use_index && index.len() != items.len() {
                index.clear();
                index.extend(
                    items
                        .iter()
                        .map(|t| format!("{}\0{}\0{}", t.name, t.artist, t.album).to_lowercase()),
                );
            }
            let mut ids: Vec<usize> = (0..positions.map_or(items.len(), <[usize]>::len))
                .filter_map(|row| {
                    let i = positions.map_or(row, |p| p[row]);
                    items.get(i).map(|v| (i, v))
                })
                .filter(|(i, t)| {
                    if use_index {
                        index[*i].contains(&query)
                    } else {
                        include(&t.name) || include(&t.artist) || include(&t.album)
                    }
                })
                .map(|(i, _)| i)
                .collect();
            if self.sort == 1 {
                ids.sort_by_cached_key(|&i| self.items()[i].name.to_lowercase());
            } else if self.sort == 2 {
                ids.reverse();
            }
            ids
        }
    }
    pub(crate) fn send(&mut self, cmd: Value) {
        if self.connect.transferring {
            return;
        }
        if self.connect.selected.is_some() && !self.demo {
            self.remote_command(cmd);
            return;
        }
        if self.demo {
            let p = &mut self.player;
            let event = match cmd["command"].as_str().unwrap_or_default() {
                "play" => json!({"status":"playing"}),
                "pause" => json!({"status":"paused"}),
                "seek" => json!({"position":{"position_ms":cmd["position_ms"],"speed":1}}),
                "set_volume" => json!({"volume":cmd["volume"]}),
                "set_shuffle" => json!({"options":{"shuffle":cmd["enabled"]}}),
                "set_repeat_track" | "set_repeat_context" => {
                    let mode = if cmd["enabled"] == false {
                        "off"
                    } else if cmd["command"] == "set_repeat_track" {
                        "track"
                    } else {
                        "context"
                    };
                    json!({"options":{"repeat":mode}})
                }
                _ => {
                    self.tell(tr("Aperçu sans son. Connecte Soloist pour écouter."));
                    return;
                }
            };
            p.event(&event);
            return;
        }
        if self.local_queue.is_some()
            && ((cmd["command"] == "play" && cmd["uri"].is_string())
                || cmd["command"] == "skip_prev"
                || cmd["command"] == "set_shuffle")
        {
            self.leave_local_queue();
        }
        if cmd["command"] == "get_queue" {
            self.queue_request = Some(Instant::now());
        }
        let seek = if cmd["command"] == "seek" {
            cmd["position_ms"].as_u64()
        } else {
            None
        };
        let volume = cmd["volume"].as_u64();
        if !self.engine.as_ref().is_some_and(|e| e.send(cmd)) {
            self.tell(tr("Connexion à Soloist interrompue."));
        } else if let Some(ms) = seek {
            self.player.begin_seek(ms);
        } else if let Some(value) = volume {
            self.player.begin_volume(value);
        }
    }
    pub(crate) fn save_pins(&mut self) {
        if serde_json::to_vec(&self.pins)
            .ok()
            .and_then(|b| fs::write(saved(), b).ok())
            .is_none()
        {
            self.tell(crate::os!(
                tr("Impossible d’enregistrer les raccourcis sur ce PC."),
                tr("Impossible d’enregistrer les raccourcis sur ce Mac.")
            ));
        }
    }
    pub fn shuffling(&self) -> bool {
        self.mix.enabled(self.player.shuffle)
    }
    pub(crate) fn launch(&mut self, uri: String) {
        self.launch_from(uri, false)
    }
    fn mix_list(&mut self, chosen: Option<&str>) -> bool {
        if self.demo
            || self.connect.selected.is_some()
            || self.connect.transferring
            || !self.shuffling()
            || !self.query.trim().is_empty()
            || !matches!(self.view, View::Likes | View::Playlist(_))
            || self.web.data(self.view).is_none_or(|d| d.items.is_empty())
        {
            return false;
        }
        if let Some(cmd) = self
            .mix
            .begin_list(self.view, &self.web, chosen, &self.player)
        {
            self.send(cmd);
        } else if !self.mix.waiting() {
            self.tell(tr("Aucun titre disponible pour le mélange."));
        }
        true
    }
    fn launch_from(&mut self, uri: String, from_list: bool) {
        if self.demo {
            self.tell(tr("Aperçu sans son. Connecte Soloist pour écouter."));
            return;
        }
        if let Some(uri) = spotify_uri(&uri) {
            if self.connect.selected.is_some() {
                self.send(json!({"command":"play","uri":uri}));
                return;
            }
            if from_list && self.mix_list(Some(&uri)) {
                return;
            }
            let shuffle = self.shuffling();
            let ids = if from_list && shuffle {
                self.filtered()
            } else {
                vec![]
            };
            let items = self.items();
            let sources = ids
                .iter()
                .filter_map(|&i| {
                    if self.favorites {
                        self.pins.get(i).map(|p| p.0.as_str())
                    } else {
                        items.get(i).map(|v| v.uri.as_str())
                    }
                })
                .map(String::from)
                .collect::<Vec<_>>();
            let cmd = self
                .mix
                .start(&uri, shuffle, sources.iter().map(String::as_str));
            self.send(cmd);
        } else {
            self.tell(tr("Copie un lien de partage open.spotify.com valide."));
        }
    }
    pub(crate) fn navigate(&mut self, mut v: View) {
        self.results.get_mut().take();
        self.index_text.get_mut().clear();
        self.select_all = false;
        self.online.detail_next = None;
        self.online.detail_loading = false;
        self.release_indices.clear();
        self.more_tracks = false;
        self.all_releases = false;
        self.release_filter = 0;
        self.jump_shelf = false;
        self.load_all = false;
        let needs_account = match v {
            View::Likes => !self.web.local_likes(),
            View::Lists | View::Playlist(_) => true,
            _ => false,
        };
        if needs_account && !self.demo && !self.web.connected {
            v = View::Login;
        }
        if matches!(v,View::Playlist(i) if i>=self.web.lists.items.len()) {
            v = View::Lists;
        }
        if v != self.view && !self.demo {
            if self.view == View::Login && !self.web.authorizing() {
                self.guide.reset_login();
            }
            self.web.on_view_change(v);
        }
        self.view = v;
        self.history = v == View::History;
        self.favorites = v == View::Pins;
        self.online.focus = false;
        self.prune_reads(true);
        self.prefs = false;
        self.searching = false;
        self.query.clear();
        self.reset_scroll();
        self.sort = 0;
        if matches!(v, View::Artist | View::Album | View::Preferences) {
            return;
        }
        if self.demo {
            if let View::Playlist(i) = v {
                self.web.selected = Some(i);
                self.web.tracks.items = self.player.queue.clone();
                self.web.tracks.total = self.web.tracks.items.len();
            }
        } else if matches!(v, View::Playlist(_))
            || (self.web.data(v).is_none_or(|d| d.fetched == 0)
                && !(v == View::Likes && self.web.likes_ready))
        {
            self.web.load(v, false);
        }
    }
    pub(crate) fn go(&mut self, v: View) {
        if self.view != v {
            self.previous.push(self.location());
            self.forward.clear();
        }
        self.navigate(v);
    }
    fn preview(&mut self) {
        self.connect = Default::default();
        self.local_queue = None;
        self.demo = true;
        self.prefs = false;
        self.favorites = false;
        self.history = false;
        self.reset_scroll();
        // Les vrais titres laisseraient leurs positions aux titres d'essai.
        self.web.forget_collections();
        self.online = Default::default();
        self.player.event(&json!({
            "type":"playback_state","status":"paused","volume":38,"is_active":true,
            "position":{"position_ms":74000,"speed":1.0},
            "item":{"decorations":{
                "identity":{"name":"Lumière oblique"},
                "creators":[{"entity":{"decorations":{"identity":{"name":"Studio Sillage"}}}}],
                "playback":{"duration_ms":228000}
            }}
        }));
        self.player.item.album = "Horizon rose".into();
        let rows: Vec<_> = [
            ("Marée basse", "Maison Bleue", "Courants", 195000),
            ("Verre dépoli", "Éloi Martin", "En clair", 241000),
            ("Au large", "Mira & Lune", "La traversée", 167000),
            ("Équinoxe", "Atlas Nord", "Lignes de fuite", 214000),
            ("Soleil d’hiver", "Club Azur", "Saisons", 201000),
            (
                "Les heures mauves",
                "Studio Sillage",
                "À contre-jour",
                188000,
            ),
            ("Nuit d’été", "Calypso", "Fenêtres ouvertes", 192000),
            ("Bain de minuit", "Léo Marin", "Ici et ailleurs", 202000),
            ("Les îles", "Jonas Pierre", "Plein sud", 187000),
            ("Première neige", "Alice et Rose", "Azur", 239000),
            ("Vent du soir", "Basile", "Fenêtre sud", 177000),
            ("Tout près", "Clair de ville", "Reflets", 213000),
            ("Sur le quai", "Soline", "Les départs", 193000),
            ("Vendredi", "Hector Rivage", "Bel été", 223000),
            ("Le retour", "Nox", "Silences", 206000),
            ("Les nuages", "Olivier Gris", "Altitude", 184000),
            ("Porcelaine", "Marin & Rose", "Fragments", 193000),
            ("Pilotis", "Les voisins", "Au jardin", 225000),
            ("Lentement", "Zia", "Blanc", 233000),
            ("La jetée", "Ouest", "Phare", 216000),
        ]
        .iter()
        .map(|(name, artist, album, duration)| {
            json!({
                "item":{"decorations":{"identity":{"name":name},"playback":{"duration_ms":duration},
                "creators":[{"entity":{"decorations":{"identity":{"name":artist}}}}],
                "parent":{"entity":{"decorations":{"identity":{"name":album}}}}}}
            })
        })
        .collect();
        self.player
            .event(&json!({"type":"queue_changed","upcoming":rows,"previous":&rows[4..8]}));
        self.web.likes.items = self.player.queue.clone();
        for (i, t) in self.web.likes.items.iter_mut().enumerate() {
            t.added = format!("2026-12-{:02}", 28 - i);
        }
        self.web.likes.total = self.web.likes.items.len();
        self.web.likes.fetched = self.web.likes.total;
        self.web.lists.items = self
            .player
            .queue
            .iter()
            .map(|t| Item {
                name: t.album.clone(),
                artist: t.artist.clone(),
                album: "8 titres".into(),
                ..Default::default()
            })
            .collect();
        self.web.lists.total = self.web.lists.items.len();
        self.navigate(View::Likes);
    }

    pub fn act(&mut self, action: Action, percent: u64, clipboard: Option<String>) {
        use crate::panels::Pane;
        use Action::*;
        if matches!(action, Play | Next | Prev | StartList | Launch(_) | Shuffle) {
            self.mix.cancel_start();
        }
        self.profile_menu = action == ProfileMenu && !self.profile_menu;
        self.select_all = false;
        self.online.focus = matches!(action, Global | SuggestLike(_));
        if !self.online.focus {
            self.online.selected = None;
        }
        self.searching = action == Search;
        if matches!(action, Global | Search | SearchLists) {
            self.reset_caret();
        }
        match action {
            Memory => {}
            Mini | ExitMini | Minimize | Maximize | Quit | CopyRedirect | SuggestStep(_) => {}
            Go(v) => self.go(v),
            OpenArtist(i) | OpenAlbum(i) => {
                self.open_track_page(self.items().get(i).cloned(), action == OpenArtist(i))
            }
            SuggestArtist(i) | SuggestAlbum(i) => self.open_track_page(
                self.web.results.items.get(i).cloned(),
                action == SuggestArtist(i),
            ),
            CurrentArtist | CurrentAlbum => {
                self.open_track_page(Some(self.player.item.clone()), action == CurrentArtist)
            }
            EntityArtist => self.open_track_page(Some(self.web.entity.clone()), true),
            OpenRelease(i) => {
                if let Some(album) = self.web.releases.get(i).cloned() {
                    self.open_detail(album);
                }
            }
            ProfileMenu | CloseMenu => {}
            Preferences => self.go(View::Preferences),
            Adjust(s) => self.apply_option(s),
            Update if self.demo => self.tell(tr("Quitte l’aperçu pour mettre à jour Spotilight.")),
            Update if self.updating() => {}
            Update if self.updater.offered() => self.updater.install(),
            Update => self.updater.check(),
            MoreTracks => self.more_tracks = !self.more_tracks,
            AllReleases => {
                self.all_releases = !self.all_releases;
                self.jump_shelf = true;
            }
            FilterReleases(n) => {
                self.release_filter = n;
                self.jump_shelf = true;
            }
            ArtistLikes => {
                let artist = self.web.entity.name.clone();
                self.go(View::Likes);
                self.query = artist;
                self.filter_progress = 1.;
            }
            ViewDiscography => {
                self.open_track_page(Some(self.web.entity.clone()), true);
                self.jump_shelf = true;
                self.all_releases = true;
            }
            RetryDetail => self.load_detail(self.web.entity.clone()),
            NavBack => {
                if let Some(v) = self.previous.pop() {
                    self.forward.push(self.location());
                    self.return_to(v);
                }
            }
            NavNext => {
                if let Some(v) = self.forward.pop() {
                    self.previous.push(self.location());
                    self.return_to(v);
                }
            }
            Portrait => {
                let close =
                    self.panel && self.pane == Pane::Now && self.portrait && !self.large_lyrics();
                self.show_pane(Pane::Now);
                self.portrait = !close;
            }
            ArtMode => {
                self.portrait = false;
                self.immersive = !self.immersive;
                self.now_scroll.jump(0);
            }
            ExpandLibrary => {
                self.left_width = if self.expanded && self.left_width >= crate::layout::MAX {
                    320
                } else {
                    crate::layout::MAX
                };
                self.expanded = true;
            }
            Sidebar => self.expanded = !self.expanded,
            Panel => {
                self.panel = !self.panel;
                self.jam_open = false;
                self.pane = Pane::Now;
                self.now_scroll.jump(0);
            }
            Global => {
                if !self.web.connected && !self.demo {
                    self.go(View::Login);
                }
            }
            ClearGlobal => self.clear_global(),
            RetryPage => self.online.failed_page[self.online.tab.max(1) as usize] = false,
            ResultTab(tab) => {
                self.online.tab = tab;
                self.reset_scroll();
            }
            ResultOpen(k, i) | ResultPlay(k, i) => {
                if let Some(item) = crate::results::group(&self.web.results, k).get(i).cloned() {
                    if action == ResultPlay(k, i) {
                        self.launch(item.uri);
                    } else {
                        self.open_detail(item);
                    }
                }
            }
            ShowResults => {
                if !self.online.text.trim().is_empty() {
                    self.online.tab = 0;
                    if self.online.due.is_some() || !self.online.error.is_empty() {
                        self.submit();
                    }
                    self.go(View::Results);
                }
            }
            SuggestLike(i) => {
                if let Some(item) = self.web.results.items.get(i) {
                    self.like(item.uri.clone());
                }
            }
            SuggestPlay(i) => {
                if let Some(item) = self.web.results.items.get(i).cloned() {
                    if self.demo {
                        self.player.item = item;
                        self.player.event(
                            &json!({"position":{"position_ms":0,"speed":1},"status":"playing"}),
                        );
                    } else {
                        self.launch(item.uri);
                    }
                }
            }
            LikeCurrent => self.like(self.player.item.uri.clone()),
            Like(i) => {
                if let Some(item) = self.items().get(i) {
                    self.like(item.uri.clone())
                }
            }
            PlayRecent(i) => {
                if let Some(item) = self.player.history.get(i) {
                    self.launch(item.uri.clone())
                }
            }
            RefreshDevices => {
                self.connect.cast.reset();
                self.refresh_devices();
            }
            CastHelp => {
                self.tell(tr(
                    "Choisis cette sortie dans Spotify, puis actualise Connect dans Spotilight.",
                ));
                self.refresh_devices();
            }
            Transfer(i) => self.transfer(i),
            Reconnect => {
                if self.web.pending.is_some() {
                    self.tell(tr("Chargement en cours. Réessaie dans un instant."));
                    return;
                }
                if let Some(id) = crate::account::saved_id() {
                    self.guide.login_error = None;
                    self.web.login(id)
                } else {
                    self.tell(tr("Recopie ton Client ID pour renouveler la connexion."));
                }
            }
            SearchLists => {
                self.go(View::Lists);
                self.searching = self.view == View::Lists;
            }
            Density => {
                self.dense = !self.dense;
                self.reset_scroll();
            }
            ToggleGrid => {
                self.list_mode = !self.list_mode;
                self.list_offset = 0;
                self.rail.jump(0);
            }
            RemoveQueued(i) => self.remove_queued(i),
            DropQueued(_, _) => {}
            PlayQueued(i) if self.local_queue.is_some() => self.play_local(i),
            PlayQueued(i) => {
                if let Some(uri) = self.player.queue.get(i).map(|p| p.uri.clone()) {
                    self.launch(uri);
                }
            }
            Sort => {
                self.sort = (self.sort + 1) % 3;
                self.reset_scroll();
            }
            Dashboard => {
                if jam::open("https://developer.spotify.com/dashboard") {
                    self.guide.dashboard_opened = true;
                } else {
                    self.tell(tr("Ouverture du portail Spotify impossible."));
                }
            }
            SignIn => self.paste_client_id(clipboard.as_deref()),
            Authorize => self.authorize_library(),
            CancelLogin => self.web.cancel_login(),
            Later => {
                self.guide.deferred = true;
                self.go(View::Queue);
                if !cfg!(test) {
                    self.save_layout();
                }
            }
            InstallSoloist => self.install_soloist(),
            SignOut => {
                if !self.demo {
                    self.web.logout();
                }
            }
            Refresh if self.view == View::Results => self.submit(),
            Refresh if self.web.blend_view(self.view) => {
                self.web.blends.refresh();
                if matches!(self.view,View::Playlist(i) if self.web.lists.items[i].uri==self.player.context.uri)
                    && self.connect.selected.is_none()
                {
                    self.send(json!({"type":"command","command":"get_queue","limit":0}));
                } else {
                    self.tell(tr("Recherche de mises à jour dans le cache Spotify…"));
                }
            }
            Refresh | More => {
                if !self.demo {
                    if action == More {
                        self.load_all = !self.load_all;
                    } else if self.view == View::Likes {
                        self.load_all = false;
                        self.reset_scroll();
                        self.web.refresh_likes();
                        if self.web.local_likes() && self.web.connected {
                            self.tell(crate::os!(
                                tr("Limite Spotify atteinte. Actualisation depuis ce PC…"),
                                tr("Limite Spotify atteinte. Actualisation depuis ce Mac…")
                            ));
                        }
                    } else if self.web.pending.is_none() {
                        self.load_all = false;
                        self.reset_scroll();
                        self.web.load(self.view, true);
                    }
                }
            }
            StartList => {
                if !self.web.blend_view(self.view) && self.mix_list(None) {
                    return;
                }
                if self.view == View::Album && !self.demo {
                    self.launch(self.web.entity.uri.clone());
                } else if let View::Playlist(i) = self.view {
                    if let Some(t) = self.web.lists.items.get(i) {
                        self.launch(t.uri.clone());
                    }
                } else if let Some(&i) = self.filtered().first() {
                    self.act(Launch(i), 0, None);
                } else {
                    self.tell(tr("Aucun titre à lire."));
                }
            }
            OpenItem => {
                if let Some(uri) = spotify_uri(&self.player.item.uri) {
                    jam::open(&uri);
                } else {
                    self.act(OpenDesktop, 0, None);
                }
            }
            OpenDesktop => {
                if !jam::open("spotify:home") {
                    self.tell(tr("Impossible d’ouvrir Spotify Desktop."));
                }
            }
            PasteLyrics => self.paste_lyrics(clipboard.as_deref()),
            BackToNow => self.show_pane(Pane::Now),
            ExpandLyrics if self.large_lyrics() && self.lyrics_direct => self.show_pane(Pane::Now),
            FullPreview => {
                self.show_pane(Pane::Lyrics);
                self.lyrics_large = true;
                self.lyrics_direct = true;
                self.lyrics.follow();
                self.lyrics_tick();
            }
            ExpandLyrics => {
                self.lyrics_large = !self.lyrics_large;
                self.lyrics.follow();
                self.now_scroll.jump(0);
                self.online.focus = false;
                self.profile_menu = false;
            }
            FollowLyrics => self.lyrics.follow(),
            LyricAt(ms) => {
                self.lyrics.follow();
                if ms <= self.player.item.duration {
                    self.send(json!({"type":"command","command":"seek","position_ms":ms}));
                }
            }
            Queue | History | Jam | Lyrics => {
                let hidden = !self.tracks_visible();
                if self.ready() && hidden {
                    self.prefs = false;
                    if self.view == View::Login {
                        self.go(
                            if self.web.connected || self.web.local_likes() || self.demo {
                                View::Likes
                            } else {
                                View::Queue
                            },
                        );
                    }
                }
                let pane = match action {
                    Queue => Pane::Queue,
                    History => Pane::History,
                    Lyrics => Pane::Lyrics,
                    _ => Pane::Connect,
                };
                if action != History && !hidden && self.panel && self.pane == pane {
                    self.panel = false;
                    self.jam_open = false;
                    self.pane = Pane::Now;
                } else {
                    self.show_pane(pane);
                    if pane == Pane::Lyrics {
                        self.lyrics.follow();
                        self.lyrics_tick();
                    }
                    if matches!(pane, Pane::History | Pane::Queue)
                        && !self.demo
                        && self.player.paired
                    {
                        self.send(json!({"type":"command","command":"get_queue","limit":0}));
                    }
                }
            }
            Back if self.jam_open && self.view != View::Preferences => self.show_pane(Pane::Now),
            Host if self.host_status.is_none() => {
                self.jam_info = crate::os!(
                    tr("Ouverture de Spotify sur ce PC…"),
                    tr("Ouverture de Spotify sur ce Mac…")
                )
                .into();
                self.host_status = Some(jam::host(&self.player.item.uri, &self.player.item.name));
            }
            Host => {}
            Join => {
                self.show_pane(Pane::Connect);
                self.jam_info = match clipboard.as_deref().and_then(jam::invitation) {
                    Some(url) if jam::open(&url) => {
                        tr("Lien ouvert. Confirme ta participation dans Spotify.")
                    }
                    Some(_) => tr("Impossible d’ouvrir le lien avec le navigateur."),
                    None => tr("Copie une invitation Spotify valide, puis réessaie."),
                }
                .into()
            }
            Search => {}
            Clear => {
                self.query.clear();
                self.reset_scroll();
            }
            Home => {
                self.clear_global();
                self.go(View::Likes);
            }
            KeyPage | Download => {} // Traités par la fenêtre.
            Setup | Start if self.demo => self.tell(tr("Quitte l’aperçu pour configurer Soloist.")),
            Setup => self.open_key_entry(),
            PasteKey => self.paste_key(clipboard.as_deref()),
            SaveKey => self.save_key(),
            Start => self.start(),
            Settings if self.ready() && self.view != View::Preferences => {
                self.go(View::Preferences)
            }
            Settings => {
                self.prefs = true;
                self.installed = engine::binary().is_file();
            }
            Back => {
                if self.view == View::Preferences && !self.prefs {
                    if let Some(loc) = self.previous.pop() {
                        self.return_to(loc);
                    } else {
                        self.navigate(View::Likes);
                    }
                    return;
                }
                if self.prefs {
                    self.prefs = false;
                    if self.guide.key.saving.is_none() {
                        self.guide.key = Default::default();
                    }
                    return;
                }
                self.prefs = false;
                self.query.clear();
                if self.demo {
                    self.demo = false;
                    self.player = Player::default();
                    self.mix = Default::default();
                    self.web = Catalog::new();
                    self.previous.clear();
                    self.forward.clear();
                    self.online = Default::default();
                    self.navigate(View::Likes);
                    self.reset_scroll();
                }
            }
            Demo => self.preview(),
            OpenBlend => {
                self.import = Some(Default::default());
                self.reset_caret();
            }
            CloseBlend => self.import = None,
            BlendField => self.reset_caret(),
            PasteBlend => {
                if let Some(d) = self.import.as_mut() {
                    if let Some(value) = clipboard.filter(|s| !s.trim().is_empty()) {
                        d.value = value.split_whitespace().collect::<Vec<_>>().join(" ");
                        d.error = "";
                    } else {
                        d.error = tr("Aucun texte à coller. Copie le lien de la playlist.");
                    }
                    self.reset_caret();
                }
            }
            SaveBlend => {
                if let Some(d) = &self.import {
                    let value = d.value.clone();
                    self.paste_link(&value, true);
                }
            }
            _ if !self.ready() => {}
            Pin | Remove(_) if self.demo => {
                self.tell(tr("Les épingles restent inchangées en mode aperçu."))
            }
            Dj if self.connect.transferring => self.tell(tr("Attends la fin du transfert.")),
            Dj if self.demo || self.connect.selected.is_some() || !self.player.paired => {
                self.tell(tr("Choisis Spotilight dans Connect pour écouter le DJ."));
            }
            Dj if self.player.dj_active() && self.player.active => {
                self.send(command(if self.player.playing() {
                    "pause"
                } else {
                    "play"
                }));
            }
            Dj => {
                // The DJ manages its own sequence, independent of the local shuffle deck.
                let cmd = self
                    .mix
                    .start(crate::player::DJ_URI, false, std::iter::empty());
                self.send(cmd);
            }
            Play => self.send(command(if self.player.playing() {
                "pause"
            } else {
                "play"
            })),
            Activate => {
                self.connect.local();
                self.send(command("activate"));
            }
            Prev => self.send(command("skip_prev")),
            Next if self.local_queue.is_some() => self.play_local(0),
            Next => self.send(command("skip_next")),
            Shuffle => {
                if self.connect.selected.is_some() {
                    self.send(json!({"command":"set_shuffle","enabled":!self.player.shuffle}));
                    return;
                }
                let cmd = self.mix.toggle(!self.shuffling());
                self.send(cmd);
            }
            Repeat => {
                let mode = self.player.repeat.as_str();
                if self.connect.selected.is_some() {
                    self.send(json!({"command":"repeat","state":match mode{"off"=>"context","context"=>"track",_=>"off"}}));
                    return;
                }
                let ops = match mode {
                    "context" => [("set_repeat_context", false), ("set_repeat_track", true)],
                    "track" => [("set_repeat_track", false), ("set_repeat_context", false)],
                    _ => [("set_repeat_track", false), ("set_repeat_context", true)],
                };
                for (cmd, on) in ops {
                    self.send(json!({"type":"command","command":cmd,"enabled":on}));
                }
            }
            PastelHue => self.apply_option(crate::preferences::Setting::Pastel(
                crate::preferences::pastel_at(percent),
            )),
            Opacity => {
                self.options.opacity = 20 + percent.min(100) * 70 / 100;
                self.save_layout();
            }
            Volume => self
                .send(json!({"type":"command","command":"set_volume","volume":percent.min(100)})),
            Mute => {
                let volume = if self.player.display_volume() > 0 {
                    self.volume_before_mute = self.player.display_volume();
                    0
                } else {
                    self.volume_before_mute
                };
                self.send(json!({"type":"command","command":"set_volume","volume":volume}));
            }
            Seek => {
                let scale = crate::player::SEEK_SCALE;
                let ms = self.player.item.duration.saturating_mul(percent.min(scale)) / scale;
                self.send(json!({"type":"command","command":"seek","position_ms":ms}));
            }
            Paste => self.paste_link(&clipboard.unwrap_or_default(), false),
            Pin => {
                let item = &self.player.item;
                if let Some(uri) = spotify_uri(&item.uri) {
                    if let Some(pos) = self.pins.iter().position(|v| v.0 == uri) {
                        self.pins.remove(pos);
                    } else {
                        self.pins.insert(0, (uri, item.name.clone()));
                    }
                    self.save_pins();
                } else {
                    self.tell(tr("Lance d’abord un titre sur Spotilight."));
                }
            }
            Pins => self.go(View::Pins),
            Launch(i) => {
                if self.demo && !self.favorites && self.view != View::Lists {
                    let Some(track) = self.items().get(i).cloned() else {
                        return;
                    };
                    let mut queue = self.items().iter().skip(i + 1).cloned().collect::<Vec<_>>();
                    if self.shuffling() {
                        queue.extend_from_slice(&self.items()[..i]);
                        let mut seed = [0u8; 4];
                        let _ = getrandom::fill(&mut seed);
                        let mut x = u32::from_ne_bytes(seed) | 1;
                        for j in (1..queue.len()).rev() {
                            x ^= x << 13;
                            x ^= x >> 17;
                            x ^= x << 5;
                            queue.swap(j, x as usize % (j + 1));
                        }
                    }
                    self.player.item = track;
                    self.local_queue = None;
                    self.player.queue = queue;
                    self.player.clear_groups();
                    self.player
                        .event(&json!({"position":{"position_ms":0,"speed":1},"status":"playing"}));
                    self.now_scroll.jump(0);
                    return;
                }
                if self.view == View::Lists {
                    self.go(View::Playlist(i));
                    return;
                }
                let uri = if self.favorites {
                    self.pins.get(i).map(|p| p.0.clone())
                } else {
                    self.items().get(i).map(|p| p.uri.clone())
                };
                if let Some(u) = uri {
                    self.launch_from(u, true);
                }
            }
            TrackDots(_) | TrackChoice(_) | DismissTrackMenu | TrackMenuBack | TrackPage(_)
            | SleepMinutes(_) | AddTrackTo(_) | Pick(_) => {}
            Remove(i) => {
                if self.favorites && i < self.pins.len() {
                    self.pins.remove(i);
                    self.save_pins();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sleep_deadline_pauses_only_once() {
        let mut a = App::new(false);
        a.act(Action::Demo, 0, None);
        a.player.status = "playing".into();
        a.sleep_until = Some(Instant::now());
        a.tick();
        assert!(a.sleep_until.is_none() && !a.player.playing());
        a.player.status = "playing".into();
        a.tick();
        assert!(a.player.playing());
    }
    #[test]
    fn volume_changes_while_held_but_seek_waits_for_release() {
        let mut a = App::new(false);
        a.act(Action::Demo, 0, None);
        for value in [32, 21, 10, 0, 9, 65] {
            a.preview_drag(Action::Volume, value);
            assert_eq!(a.player.volume, value);
        }
        let before = a.player.position();
        a.preview_drag(Action::Seek, 5000);
        assert_eq!(a.player.position(), before);
        a.player.begin_volume(21);
        a.player.begin_volume(10);
        a.player
            .event(&json!({"type":"volume_changed","volume":21}));
        assert_eq!(a.player.display_volume(), 10);
        a.player
            .event(&json!({"type":"volume_changed","volume":10}));
        a.player
            .event(&json!({"type":"volume_changed","volume":12}));
        assert_eq!(a.player.display_volume(), 12);
    }
    #[test]
    fn recent_shortcut_always_opens_history() {
        let mut a = App::new(false);
        a.act(Action::Demo, 0, None);
        a.act(Action::Go(View::Login), 0, None);
        a.panel = false;
        for _ in 0..2 {
            a.act(Action::ProfileMenu, 0, None);
            a.act(Action::History, 0, None);
            assert!(!a.profile_menu && a.panel && a.pane == crate::panels::Pane::History);
            assert_eq!(a.view, View::Likes);
            assert!(crate::layout::Panes::at(&a, 1390, 880).right > 0);
        }
        a.act(Action::Panel, 0, None);
        a.act(Action::Pins, 0, None);
        a.act(Action::History, 0, None);
        assert!(a.panel && a.pane == crate::panels::Pane::History);
        assert_eq!(a.view, View::Pins);
    }
    #[test]
    fn preview_without_audio() {
        let mut a = App::new(false);
        a.act(Action::Demo, 0, None);
        assert!(a.ready() && a.engine.is_none());
        a.act(Action::Seek, crate::player::SEEK_SCALE / 2, None);
        assert_eq!(a.player.position(), 114000);
        a.act(Action::Play, 0, None);
        assert!(a.player.playing());
        a.act(Action::Volume, 19, None);
        assert_eq!(a.player.volume, 19);
        a.act(Action::Shuffle, 0, None);
        assert!(a.player.shuffle);
        for expected in ["context", "track", "off"] {
            a.act(Action::Repeat, 0, None);
            assert_eq!(a.player.repeat, expected);
        }
        a.fit(1120, 650);
        a.page.jump(i32::MAX);
        a.fit(1120, 650);
        assert!(a.page.pos > 0);
        a.query = "mIRa".into();
        assert_eq!(a.filtered(), vec![2]);
        a.act(Action::History, 0, None);
        assert_eq!(a.player.history.len(), 4);
        assert_eq!(a.view, View::Likes);
        a.act(Action::Jam, 0, None);
        a.act(Action::Join, 0, Some("non".into()));
        assert!(a.jam_open && a.jam_info.contains("valide"));
        a.act(Action::Back, 0, None);
        assert!(!a.jam_open);
        a.act(Action::Back, 0, None);
        assert!(!a.ready() && a.engine.is_none());
    }
}
