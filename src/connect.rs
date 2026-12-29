//! Spotify Connect. All HTTP work shares the catalog's OAuth worker.
use crate::langue::{a_traduire, est, tr};
use crate::{
    account::{Method, Result, Session},
    app::App,
    catalog,
    panels::Pane,
    player::spotify_uri,
};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    sync::mpsc::{Receiver, TryRecvError},
    time::{Duration, Instant},
};
pub const GRANT: &str =
    a_traduire("Autorise Spotify Connect pour afficher et contrôler tes appareils.");
#[derive(Clone, Debug)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub active: bool,
    pub blocked: bool,
    pub volume: bool,
}
impl Device {
    fn parse(d: &Value) -> Option<Self> {
        let id = d["id"].as_str().unwrap_or_default().to_owned();
        let name = d["name"].as_str()?.trim();
        if name.is_empty() {
            return None;
        }
        Some(Self {
            blocked: id.is_empty() || d["is_restricted"] == true,
            id,
            name: name.into(),
            kind: d["type"].as_str().unwrap_or_default().to_ascii_lowercase(),
            active: d["is_active"] == true,
            volume: d["supports_volume"] != false,
        })
    }
    pub fn label(&self) -> &'static str {
        if self.blocked {
            return tr("Contrôle indisponible");
        }
        match self.kind.as_str() {
            "computer" => tr("Ordinateur"),
            "smartphone" => tr("Téléphone"),
            "tablet" => tr("Tablette"),
            "tv" => tr("Téléviseur"),
            "gameconsole" => tr("Console"),
            "speaker" => tr("Enceinte"),
            "castvideo" | "castaudio" | "cast" => "Google Cast",
            "avr" => tr("Amplificateur"),
            _ => "Spotify Connect",
        }
    }
}
fn devices(data: &Value) -> Result<Vec<Device>> {
    let mut list = Vec::<Device>::new();
    for d in data["devices"]
        .as_array()
        .ok_or(tr("Liste Spotify indisponible."))?
        .iter()
        .filter_map(Device::parse)
    {
        if !d.id.is_empty() && list.iter().any(|e| e.id == d.id) {
            continue;
        }
        list.push(d);
    }
    list.sort_by_key(|d| !d.active);
    Ok(list)
}

pub enum Task {
    List,
    Queue,
    Transfer(Device),
    State,
    Control(String, Value),
}
pub enum Reply {
    List(Vec<Device>),
    Queue(Vec<crate::player::Item>),
    Transferred(Device),
    State(Value),
    Sent,
    Queued,
}
impl Task {
    fn request(&self) -> Result<(Method, String, String)> {
        use Method::*;
        let base = "/v1/me/player";
        match self {
            Self::List => Ok((Get, format!("{base}/devices"), String::new())),
            Self::Queue => Ok((Get, format!("{base}/queue"), String::new())),
            Self::State => Ok((Get, base.into(), String::new())),
            Self::Transfer(d) if !d.blocked && !d.id.is_empty() => Ok((
                Put,
                base.into(),
                json!({"device_ids":[d.id],"play":false}).to_string(),
            )),
            Self::Transfer(_) => Err(tr("Appareil indisponible.").into()),
            Self::Control(id, c) => {
                let mut method = Put;
                let mut body = String::new();
                let mut args = form_urlencoded::Serializer::new(String::new());
                args.append_pair("device_id", id);
                let path = match c["command"].as_str().unwrap_or_default() {
                    "play" => {
                        if let Some(raw) = c["uri"].as_str() {
                            let uri = spotify_uri(raw).ok_or(tr("Lien Spotify invalide."))?;
                            body = if uri.starts_with("spotify:track:")
                                || uri.starts_with("spotify:episode:")
                            {
                                json!({"uris":[uri]})
                            } else {
                                json!({"context_uri":uri})
                            }
                            .to_string();
                        }
                        "play"
                    }
                    "pause" => "pause",
                    "add_to_queue" => {
                        let uri = c["uri"]
                            .as_str()
                            .and_then(spotify_uri)
                            .filter(|s| s.starts_with("spotify:track:"))
                            .ok_or(tr("Titre Spotify invalide."))?;
                        method = Post;
                        args.append_pair("uri", &uri);
                        "queue"
                    }
                    "skip_next" => {
                        method = Post;
                        "next"
                    }
                    "skip_prev" => {
                        method = Post;
                        "previous"
                    }
                    "set_volume" => {
                        args.append_pair(
                            "volume_percent",
                            &c["volume"].as_u64().unwrap_or(0).min(100).to_string(),
                        );
                        "volume"
                    }
                    "seek" => {
                        args.append_pair(
                            "position_ms",
                            &c["position_ms"].as_u64().unwrap_or(0).to_string(),
                        );
                        "seek"
                    }
                    "set_shuffle" => {
                        args.append_pair(
                            "state",
                            if c["enabled"] == true {
                                "true"
                            } else {
                                "false"
                            },
                        );
                        "shuffle"
                    }
                    "repeat" => {
                        args.append_pair("state", c["state"].as_str().unwrap_or("off"));
                        "repeat"
                    }
                    _ => return Err(tr("Commande distante indisponible.").into()),
                };
                Ok((method, format!("{base}/{path}?{}", args.finish()), body))
            }
        }
    }
    pub fn run(self, session: &mut Session) -> Result<Reply> {
        let (method, path, body) = self.request()?;
        let data = session.playback(method, &path, &body)?;
        Ok(match self {
            Self::List => Reply::List(devices(&data)?),
            Self::Queue => Reply::Queue(
                data["queue"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(catalog::entity)
                    .collect(),
            ),
            Self::Transfer(d) => Reply::Transferred(d),
            Self::State => Reply::State(data),
            Self::Control(_, c) if c["command"] == "add_to_queue" => Reply::Queued,
            Self::Control(..) => Reply::Sent,
        })
    }
}
#[derive(Default)]
pub struct Connect {
    pub cast: crate::cast::Discovery,
    pub list: Vec<Device>,
    pub selected: Option<Device>,
    pub error: String,
    pub busy: bool,
    pending: Option<Receiver<Result<Reply>>>,
    commands: VecDeque<Value>,
    refresh: Option<Instant>,
    sync: Option<Instant>,
    queue: bool,
    misses: u8,
    pub transferring: bool,
}
impl Connect {
    pub fn message(&self) -> &str {
        if self.busy {
            tr("Connexion en cours…")
        } else if !self.error.is_empty() {
            &self.error
        } else if self.list.is_empty() && self.cast.local.is_empty() && !self.cast.searching {
            tr("Aucun autre appareil disponible.")
        } else {
            ""
        }
    }
    pub fn needs_login(&self) -> bool {
        use crate::account::{AUTH, EDIT_LIST, READ_ONLY};
        [GRANT, AUTH, EDIT_LIST, READ_ONLY]
            .into_iter()
            .any(|m| est(&self.error, m))
    }
    fn later(&mut self, ms: u64) {
        self.sync = Some(Instant::now() + Duration::from_millis(ms));
    }
    pub fn local(&mut self) {
        self.selected = None;
        self.transferring = false;
        self.queue = false;
        self.misses = 0;
        self.commands.clear();
        self.sync = None;
        self.pending = None;
        self.busy = false;
        for d in &mut self.list {
            d.active = false;
        }
        self.refresh = Some(Instant::now() + Duration::from_secs(1));
    }
}
impl App {
    pub fn refresh_devices(&mut self) {
        if self.demo || self.connect.busy {
            return;
        }
        if !self.web.connected {
            self.connect.error = tr(GRANT).into();
            return;
        }
        self.connect.refresh = None;
        self.connect.error.clear();
        self.connect.busy = true;
        self.connect.pending = Some(self.web.connect(Task::List));
    }
    pub fn transfer(&mut self, index: usize) {
        if self.demo || self.connect.busy {
            return;
        }
        let Some(device) = self.connect.list.get(index).filter(|d| !d.blocked).cloned() else {
            return;
        };
        if device.active && self.connect.selected.is_some() {
            return;
        }
        self.connect.busy = true;
        self.connect.error.clear();
        self.connect.commands.clear();
        self.connect.transferring = true;
        self.connect.pending = Some(self.web.connect(Task::Transfer(device)));
    }
    pub fn remote_command(&mut self, c: Value) {
        let kind = c["command"].as_str().unwrap_or("");
        match kind {
            "get_state" => {
                self.connect.later(0);
                return;
            }
            "get_queue" => {
                self.connect.queue = true;
                return;
            }
            "set_volume" => {
                if self.connect.selected.as_ref().is_some_and(|d| !d.volume) {
                    self.tell(tr("Volume à régler sur l’appareil."));
                    return;
                }
                self.player.begin_volume(c["volume"].as_u64().unwrap_or(0));
            }
            "seek" => self
                .player
                .begin_seek(c["position_ms"].as_u64().unwrap_or(0)),
            _ => {}
        }
        let q = &mut self.connect.commands;
        if matches!(kind, "set_volume" | "seek" | "set_shuffle" | "repeat") {
            q.retain(|v| v["command"] != kind);
        }
        if q.len() < 16 {
            q.push_back(c);
        } else if kind == "add_to_queue" {
            self.tell(tr(
                "Trop de commandes en attente. Réessaie dans un instant.",
            ));
        }
    }
    pub fn connect_tick(&mut self) -> bool {
        let open = self.panel && self.pane == Pane::Connect;
        let mut dirty = self
            .connect
            .cast
            .poll(open && !self.demo, &self.connect.list);
        if self.demo || !self.web.connected || self.web.pending == Some(catalog::View::Login) {
            return dirty;
        }
        if let Some(rx) = &self.connect.pending {
            let reply = match rx.try_recv() {
                Ok(r) => r,
                Err(TryRecvError::Empty) => return dirty,
                Err(_) => Err(tr("Spotify Connect indisponible.").into()),
            };
            self.connect.pending = None;
            self.connect.busy = false;
            self.connect.transferring = false;
            dirty = true;
            match reply {
                Ok(Reply::List(mut list)) => {
                    if let Some(i) = list.iter().position(|d| d.name == crate::engine::NAME) {
                        list.remove(i);
                    }
                    self.connect.cast.reconcile(&list);
                    self.connect.list = list;
                    self.connect.refresh = Some(Instant::now() + Duration::from_secs(15));
                }
                Ok(Reply::Transferred(d)) => {
                    self.connect.misses = 0;
                    self.player.queue.clear();
                    self.player.clear_groups();
                    self.connect.queue = true;
                    for dev in &mut self.connect.list {
                        dev.active = dev.id == d.id;
                    }
                    self.player.active = false;
                    self.player.quality = "";
                    self.mix = Default::default();
                    self.connect.selected = Some(d);
                    self.connect.later(700);
                    self.connect.refresh = Some(Instant::now() + Duration::from_secs(2));
                }
                Ok(Reply::Sent) => self.connect.later(400),
                Ok(Reply::Queued) => {
                    self.connect.queue = true;
                    self.tell(tr("Titre ajouté à la file d’attente."));
                }
                Ok(Reply::Queue(items)) => {
                    self.player.clear_groups();
                    self.player.queue = items;
                }
                Ok(Reply::State(data)) => {
                    if let Some(d) = &self.connect.selected {
                        if data["device"]["id"] == d.id {
                            self.connect.misses = 0;
                            if data["item"]["uri"] != self.player.item.uri {
                                self.connect.queue = true;
                            }
                            self.player.remote_state(&data);
                            // Keep remote controls responsive and resync near the next track.
                            let remaining = self
                                .player
                                .item
                                .duration
                                .saturating_sub(self.player.position());
                            let interval = if open {
                                5000
                            } else if self.player.playing() {
                                20000
                            } else {
                                30000
                            };
                            self.connect
                                .later(if self.player.playing() && remaining > 0 {
                                    interval.min(remaining.saturating_add(600).max(2000))
                                } else {
                                    interval
                                });
                        } else if self.connect.misses < 2 {
                            self.connect.misses += 1;
                            self.connect.later(1200);
                        } else {
                            self.connect.local();
                            self.send(crate::player::command("get_state"));
                        }
                    }
                }
                Err(e) => {
                    self.connect.error = e.clone();
                    if !self.connect.needs_login() && self.connect.selected.is_some() {
                        self.connect.later(30000);
                    } else {
                        self.connect.sync = None;
                    }
                    self.connect.refresh = None;
                    self.connect.commands.clear();
                    if !open {
                        self.tell(&e);
                    }
                }
            }
        }
        if let Some(d) = &self.connect.selected {
            if let Some(c) = self.connect.commands.pop_front() {
                self.connect.pending = Some(self.web.connect(Task::Control(d.id.clone(), c)));
                return dirty;
            }
            if self.connect.sync.is_some_and(|t| Instant::now() >= t) {
                self.connect.sync = None;
                self.connect.pending = Some(self.web.connect(Task::State));
                return dirty;
            }
            if self.connect.queue
                && self.panel
                && matches!(self.pane, Pane::Queue | Pane::Now)
                && self.connect.misses == 0
                && self.connect.sync.is_some_and(|t| {
                    t.saturating_duration_since(Instant::now()) > Duration::from_secs(1)
                })
            {
                self.connect.queue = false;
                self.connect.pending = Some(self.web.connect(Task::Queue));
                return dirty;
            }
        }
        if open && self.connect.refresh.is_some_and(|t| Instant::now() >= t) {
            self.refresh_devices();
        }
        dirty
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn speaker() -> Device {
        Device::parse(&json!({"id":"abc&def","name":"Salon","type":"Speaker"})).unwrap()
    }
    #[test]
    fn filters_and_blocks_unavailable_devices() {
        let list = devices(&json!({"devices":[
            {"id":"a","name":"Salon","is_restricted":true},
            {"id":"a","name":"Doublon"},
            {"id":null,"name":"En veille"},
            {"id":"b","name":"Téléphone","is_active":true}
        ]}))
        .unwrap();
        assert_eq!(list.len(), 3);
        assert!(list[0].active);
        for d in list.into_iter().skip(1) {
            assert!(Task::Transfer(d).request().is_err());
        }
        assert!(devices(&json!({"devices":[]})).unwrap().is_empty());
    }
    #[test]
    fn narrow_panel_routes_clicks_and_respects_restrictions() {
        use crate::{app::Action, render::Surface, ui::Canvas};
        let mut a = App::new(false);
        a.pane = Pane::Connect;
        a.web.connected = true;
        let surface = Surface::new(1100, 800, |pixels| pixels.fill(0)).unwrap();
        let mut c = Canvas {
            dc: surface.dc,
            w: 1100,
            h: 800,
            scale: 1.,
            hover: None,
            hits: vec![],
        };
        a.connect.error = GRANT.into();
        c.right_panel(&a, 812, 0);
        assert!(c.hits.iter().any(|h| h.action == Action::Reconnect));
        c.hits.clear();
        a.connect.error.clear();
        let mut restricted = speaker();
        restricted.blocked = true;
        a.connect.list = vec![speaker(), restricted];
        c.right_panel(&a, 812, 0);
        for action in [
            Action::RefreshDevices,
            Action::Activate,
            Action::Transfer(0),
            Action::Join,
            Action::Host,
        ] {
            assert!(c.hits.iter().any(|h| h.action == action), "{action:?}");
        }
        assert!(!c.hits.iter().any(|h| h.action == Action::Transfer(1)));
    }
    #[test]
    fn transfer_preserves_pause_and_targets_one_device() {
        let (m, p, b) = Task::Transfer(speaker()).request().unwrap();
        assert_eq!((m, p.as_str()), (Method::Put, "/v1/me/player"));
        assert_eq!(
            serde_json::from_str::<Value>(&b).unwrap(),
            json!({"device_ids":["abc&def"],"play":false})
        );
    }
    #[test]
    fn controls_only_target_the_chosen_output() {
        let uri = "spotify:track:0123456789012345678901";
        let (m, path, b) = Task::Control(speaker().id, json!({"command":"play","uri":uri}))
            .request()
            .unwrap();
        assert_eq!(m, Method::Put);
        assert_eq!(path, "/v1/me/player/play?device_id=abc%26def");
        assert_eq!(
            serde_json::from_str::<Value>(&b).unwrap(),
            json!({"uris":[uri]})
        );
        let (method, path, _) = Task::Control(speaker().id, json!({"command":"skip_next"}))
            .request()
            .unwrap();
        assert_eq!(method, Method::Post);
        assert_eq!(path, "/v1/me/player/next?device_id=abc%26def");
    }
    #[test]
    fn queue_posts_the_chosen_track_without_replacing_playback() {
        let uri = "spotify:track:0123456789012345678901";
        let mut a = App::new(false);
        a.connect.selected = Some(speaker());
        a.player.item.uri = "spotify:track:AAAAAAAAAAAAAAAAAAAAAA".into();
        a.track_action(
            crate::track_menu::Choice::Queue,
            crate::player::Item {
                uri: uri.into(),
                ..Default::default()
            },
            std::ptr::null_mut(),
        );
        assert_eq!(a.player.item.uri, "spotify:track:AAAAAAAAAAAAAAAAAAAAAA");
        let cmd = a.connect.commands.pop_front().unwrap();
        let (method, path, body) = Task::Control(speaker().id, cmd).request().unwrap();
        assert_eq!(method, Method::Post);
        assert_eq!(
            path,
            "/v1/me/player/queue?device_id=abc%26def&uri=spotify%3Atrack%3A0123456789012345678901"
        );
        assert!(body.is_empty());
        assert!(a.connect.commands.is_empty());
    }
    #[test]
    fn activation_confirmation_and_volume_coalescing() {
        let mut a = App::new(false);
        a.web.connected = true;
        let (tx, rx) = std::sync::mpsc::channel();
        a.connect.pending = Some(rx);
        a.connect.list = vec![speaker()];
        tx.send(Ok(Reply::Transferred(speaker()))).unwrap();
        assert!(a.connect_tick());
        assert!(a.connect.list[0].active);
        for volume in [2, 20, 45] {
            a.send(json!({"command":"set_volume","volume":volume}));
        }
        assert_eq!(a.connect.commands.len(), 1);
        assert_eq!(a.connect.commands[0]["volume"], 45);
        a.connect.local();
        assert!(a.connect.selected.is_none() && a.connect.commands.is_empty());
    }
}
