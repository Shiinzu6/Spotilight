use crate::langue::tr;
use crate::platform::process;
pub use crate::platform::process::{app_ram, home};
use serde_json::Value;
use std::{
    fs,
    io::{self, BufRead, BufReader, Read},
    net::{Ipv4Addr, TcpStream},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
    time::{Duration, Instant},
};
use tungstenite::{client, Error, Message};

pub fn binary() -> PathBuf {
    home().join("engine").join(process::SOLOIST)
}

/// Arrête le Soloist qu'un Spotilight fermé brutalement a pu laisser : il garde
/// le dossier et empêche d'enregistrer une clé comme de redémarrer.
pub fn clear_leftover() {
    if let Some(pid) = fs::read_to_string(home().join("data/soloist.pid"))
        .ok()
        .and_then(|v| v.trim().parse().ok())
    {
        process::stop_leftover(pid);
    }
}

/// Soloist refuse le dossier parce qu'un autre Soloist l'utilise.
pub fn locked(line: &str) -> bool {
    line.contains("another session is running") || line.contains("cannot lock data directory")
}
pub fn locked_text() -> &'static str {
    tr("Un autre Soloist est déjà ouvert. Redémarre ton ordinateur.")
}

pub struct Engine {
    child: Child,
    /// Lâché après l'arrêt du moteur.
    _guard: Option<process::Guard>,
    pub connected: bool,
    started: Instant,
    pipe: Option<(SyncSender<Value>, Receiver<Value>)>,
    journal: Option<Receiver<Sign>>,
    /// Premier essai refusé parce que le dossier était encore pris.
    busy: Option<Instant>,
    pairing: Pairing,
    /// Ce qui bloque l'association, à afficher tant que Spotify n'est pas relié.
    pub advice: Option<Advice>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Advice {
    pub text: &'static str,
    /// La clé peut être en cause : proposer de la changer.
    pub key: bool,
}

/// Lignes du journal de Soloist utiles pendant l'association. Le reste est
/// jeté aussitôt : rien n'est gardé ni écrit.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Sign {
    Asked,
    Denied,
    Refused,
    NoDiscovery,
    Locked,
}

impl Sign {
    fn read(line: &str) -> Option<Self> {
        if locked(line) {
            return Some(Self::Locked);
        }
        [
            ("received addUser", Self::Asked),
            ("session_access_denied", Self::Denied),
            ("Access denied from backend", Self::Denied),
            ("login failed", Self::Refused),
            ("Discovery is unavailable", Self::NoDiscovery),
        ]
        .into_iter()
        .find_map(|(text, sign)| line.contains(text).then_some(sign))
    }
}

/// Avancée de l'association : Spotify peut rester sur « Connexion » sans fin.
struct Pairing {
    since: Instant,
    asked: Option<Instant>,
    problem: Option<Sign>,
    done: bool,
}

impl Pairing {
    fn new(now: Instant) -> Self {
        Self {
            since: now,
            asked: None,
            problem: None,
            done: false,
        }
    }
    fn sign(&mut self, sign: Sign, now: Instant) {
        match sign {
            // Nouvel essai. Spotify répète sa demande toutes les 30 s : garder la première.
            Sign::Asked => {
                self.asked = self.asked.filter(|_| self.problem.is_none()).or(Some(now));
                self.problem = None;
            }
            // Un refus de Spotify est suivi d'un échec général, moins précis.
            Sign::Refused if self.problem == Some(Sign::Denied) => {}
            _ => self.problem = Some(sign),
        }
    }
    fn event(&mut self, event: &Value, now: Instant) {
        if event["type"] == "auth_state" {
            let done = event["logged_in"] == true;
            if self.done && !done {
                *self = Self::new(now);
            }
            self.done = done;
        }
    }
    fn advice(&self, now: Instant) -> Option<Advice> {
        if self.done {
            return None;
        }
        let text = match self.problem {
            Some(Sign::Denied) => Some(tr(
                "Spotify refuse l’accès. Utilise le compte Premium qui a créé la clé.",
            )),
            Some(Sign::Refused) => Some(tr(
                "Soloist n’a pas pu se connecter et demande de vérifier ta clé.",
            )),
            Some(Sign::NoDiscovery) => Some(tr(
                "Spotify ne peut pas trouver Spotilight. Redémarre l’ordinateur et réessaie.",
            )),
            _ => match self.asked {
                Some(t) if now.duration_since(t) > Duration::from_secs(20) => Some(tr(
                    "Spotify n’arrive pas à terminer. Vérifie ta clé ou essaie sur ton téléphone.",
                )),
                None if now.duration_since(self.since) > Duration::from_secs(90) => Some(tr(
                    "Rien reçu de Spotify. Vérifie le Wi-Fi, le VPN et l’accès au réseau local.",
                )),
                _ => None,
            },
        };
        text.map(|text| Advice {
            text,
            key: self.asked.is_some() && self.problem != Some(Sign::NoDiscovery)
                || matches!(self.problem, Some(Sign::Denied | Sign::Refused)),
        })
    }
}

/// Lit le journal jusqu'au bout, sinon Soloist se bloquerait en écrivant.
fn listen(source: impl Read + Send + 'static) -> Receiver<Sign> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(source).split(b'\n') {
            let Ok(line) = line else { break };
            if let Some(sign) = Sign::read(&String::from_utf8_lossy(&line)) {
                let _ = tx.send(sign);
            }
        }
    });
    rx
}

/// Nom affiché dans Spotify Connect. Les dossiers et identifiants gardent « Sillage »
/// pour retrouver la session, les réglages et les autorisations.
pub const NAME: &str = "Spotilight";

pub enum Update {
    Wait,
    Failed(&'static str),
}

impl Engine {
    pub fn pid(&self) -> u32 {
        self.child.id()
    }
    pub fn spawn() -> io::Result<Self> {
        clear_leftover();
        let data = home().join("data");
        fs::create_dir_all(&data)?;
        let (journal, output) = io::pipe()?;
        let mut cmd = Command::new(binary());
        cmd.current_dir(home());
        cmd.args([
            "--device-name",
            NAME,
            "--integrator-name",
            NAME,
            "--ws",
            "127.0.0.1:0",
            "--cache-dir",
        ])
        .arg(home().join("cache"))
        .stdin(Stdio::null())
        .stdout(output.try_clone()?)
        .stderr(output);
        // Le journal complet ne sert qu'avant la première association.
        if !data.join("credentials").is_dir() {
            cmd.arg("--verbose");
        }
        crate::audio::Audio::load().configure(&mut cmd);
        process::hide_console(&mut cmd);
        let child = cmd.arg("--data-dir").arg(data).spawn()?;
        let mut engine = Self::started(child);
        engine.journal = Some(listen(journal));
        Ok(engine)
    }
    fn started(child: Child) -> Self {
        Self {
            _guard: process::Guard::new(&child),
            child,
            connected: false,
            started: Instant::now(),
            pipe: None,
            journal: None,
            busy: None,
            pairing: Pairing::new(Instant::now()),
            advice: None,
        }
    }
    pub fn update(&mut self, events: &mut Vec<Value>) -> Update {
        match self.child.try_wait() {
            Ok(Some(exit)) if exit.code() == Some(10) => {
                return Update::Failed(tr("Soloist a expiré. Mets-le à jour pour continuer."))
            }
            Ok(Some(_)) if self.refused_by_lock() => {
                // L'ancien Spotilight peut finir de se fermer après une mise à jour.
                let since = *self.busy.get_or_insert_with(Instant::now);
                if since.elapsed() > Duration::from_secs(8) {
                    return Update::Failed(locked_text());
                }
                if self.started.elapsed() > Duration::from_millis(500) {
                    if let Ok(mut next) = Self::spawn() {
                        next.busy = self.busy;
                        *self = next;
                    }
                }
                return Update::Wait;
            }
            Ok(Some(_)) | Err(_) => {
                return Update::Failed(tr(
                    "Soloist s’est arrêté. Vérifie la clé et la version du moteur.",
                ))
            }
            _ => {}
        }
        if self.pipe.is_none() {
            if self.started.elapsed() > Duration::from_secs(20) {
                return Update::Failed(tr("Soloist ne répond pas. Vérifie le réseau et réessaie."));
            }
            let port = fs::read_to_string(home().join("data/ws.port"))
                .ok()
                .and_then(|v| v.trim().parse::<u16>().ok());
            if let Some(port) = port {
                let (to_worker, commands) = mpsc::sync_channel(64);
                let (to_ui, from_worker) = mpsc::sync_channel(128);
                thread::spawn(move || {
                    let _ = bridge(port, commands, to_ui);
                });
                self.pipe = Some((to_worker, from_worker));
            }
        }
        if let Some((_, rx)) = &self.pipe {
            for _ in 0..128 {
                match rx.try_recv() {
                    Ok(e) => {
                        self.connected = true;
                        self.pairing.event(&e, Instant::now());
                        events.push(e);
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.pipe = None;
                        if self.connected {
                            self.connected = false;
                            self.started = Instant::now();
                        }
                        break;
                    }
                }
            }
            if !self.connected && self.started.elapsed() > Duration::from_secs(20) {
                return Update::Failed(tr("Connexion locale impossible. Relance le moteur."));
            }
        }
        let now = Instant::now();
        if let Some(journal) = &self.journal {
            for sign in journal.try_iter() {
                self.pairing.sign(sign, now);
            }
        }
        self.advice = self.pairing.advice(now);
        Update::Wait
    }
    /// Soloist vient de s'arrêter : lire la fin de son journal.
    fn refused_by_lock(&mut self) -> bool {
        if self.pairing.problem == Some(Sign::Locked) {
            return true;
        }
        let Some(journal) = &self.journal else {
            return false;
        };
        while let Ok(sign) = journal.recv_timeout(Duration::from_millis(200)) {
            if sign == Sign::Locked {
                self.pairing.problem = Some(sign);
                return true;
            }
        }
        false
    }
    pub fn send(&self, v: Value) -> bool {
        self.pipe
            .as_ref()
            .is_some_and(|(tx, _)| tx.try_send(v).is_ok())
    }
    pub fn memory(&self) -> usize {
        process::child_ram(&self.child)
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        self.pipe = None;
        // Seul le processus enfant que cette instance a lancé est concerné.
        if self.child.kill().is_ok() {
            let _ = self.child.wait();
        }
    }
}
fn bridge(
    port: u16,
    commands: Receiver<Value>,
    to_ui: SyncSender<Value>,
) -> Result<(), Box<dyn std::error::Error>> {
    let tcp = TcpStream::connect_timeout(
        &(Ipv4Addr::LOCALHOST, port).into(),
        Duration::from_millis(600),
    )?;
    tcp.set_read_timeout(Some(Duration::from_secs(2)))?;
    tcp.set_write_timeout(Some(Duration::from_secs(2)))?;
    tcp.set_nodelay(true)?;
    let (mut ws, _) = client(format!("ws://127.0.0.1:{port}/"), tcp)?;
    ws.get_ref()
        .set_read_timeout(Some(Duration::from_millis(20)))?;
    // Soloist envoie auth_state dès l'ouverture.
    loop {
        loop {
            match commands.try_recv() {
                Ok(cmd) => ws.send(Message::text(cmd.to_string()))?,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
            }
        }
        match ws.read() {
            Ok(Message::Text(t)) => {
                if let Ok(event) = serde_json::from_str::<Value>(&t) {
                    to_ui.send(event)?;
                }
            }
            Ok(Message::Close(_)) => return Ok(()),
            Ok(_) => {}
            Err(Error::Io(e))
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) => {}
            Err(e) => return Err(e.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    #[ignore = "Démarrage explicite de Soloist uniquement quand Spotilight est fermé."]
    fn startup_probe() {
        let mut engine = Engine::spawn().expect("Soloist installé");
        let mut state = crate::player::Player::default();
        let mut snapshot = false;
        let mut queue = false;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(18) {
            let mut events = vec![];
            if let Update::Failed(msg) = engine.update(&mut events) {
                panic!("{msg}");
            }
            for event in events {
                snapshot |= event["type"] == "playback_state";
                queue |= event["type"] == "queue_changed";
                for query in state.event(&event) {
                    if matches!(query["command"].as_str(), Some("get_state" | "get_queue")) {
                        engine.send(query);
                    }
                }
            }
            if state.paired && snapshot && queue {
                break;
            }
            thread::sleep(Duration::from_millis(150));
        }
        println!(
            "Connexion locale {}, appairage {}, état {}, file {}",
            engine.connected, state.paired, snapshot, queue
        );
        assert!(engine.connected && state.paired);
    }
    #[test]
    #[ignore = "Nécessite Soloist déjà appairé et ouvert. Lecture seule."]
    fn live_metadata() {
        let port = fs::read_to_string(home().join("data/ws.port"))
            .expect("Aucun moteur actif")
            .trim()
            .parse::<u16>()
            .unwrap();
        let (tx, cmd) = mpsc::sync_channel(4);
        let (events, rx) = mpsc::sync_channel(16);
        let worker = thread::spawn(move || {
            let _ = bridge(port, cmd, events);
        });
        let mut player = crate::player::Player::default();
        let mut snapshot = false;
        let mut queue = false;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) && !(snapshot && queue) {
            let Ok(event) = rx.recv_timeout(Duration::from_secs(3)) else {
                break;
            };
            snapshot |= event["type"] == "playback_state";
            queue |= event["type"] == "queue_changed";
            for query in player.event(&event) {
                if matches!(query["command"].as_str(), Some("get_state" | "get_queue")) {
                    let _ = tx.send(query);
                }
            }
        }
        drop(tx);
        drop(rx);
        worker.join().unwrap();
        println!(
            "Appairage {}, état {}, file {}, titre {}, pochette {}, artiste {}, durée {}",
            player.paired,
            snapshot,
            queue,
            !player.item.name.is_empty(),
            !player.item.cover.is_empty(),
            !player.item.artist.is_empty(),
            player.item.duration > 0
        );
        assert!(player.paired && snapshot && queue);
    }
    #[test]
    fn pairing_explains_what_blocks() {
        let t = Instant::now();
        let at = |s| t + Duration::from_secs(s);
        let read = |line: &str| Sign::read(line).unwrap();
        let asked = read("21:20:49.669 I [f:296 ] zeroconf: received addUser");
        let denied = read("E Auth code grant failed, error: session_access_denied");
        let refused = read("2026-10-19 08:18:40.695: login failed: make sure the API key is valid");
        assert_eq!(Sign::read("I zeroconf: received getInfo"), None);
        for busy in [
            "Error: another session is running for data directory /x",
            "Error: cannot lock data directory for API key setup: Resource temporarily unavailable",
        ] {
            assert_eq!(read(busy), Sign::Locked);
        }
        let mut p = Pairing::new(t);
        assert!(p.advice(at(60)).is_none());
        let silent = p.advice(at(91)).unwrap();
        // Spotify répète sa demande sans que l'attente reparte de zéro.
        p.sign(asked, at(100));
        assert!(p.advice(at(110)).is_none());
        p.sign(asked, at(115));
        let stuck = p.advice(at(121)).unwrap();
        // Le refus précis l'emporte sur l'échec général qui le suit.
        p.sign(denied, at(122));
        p.sign(refused, at(122));
        let no_access = p.advice(at(122)).unwrap();
        assert!(!silent.key && stuck.key && no_access.key);
        // Un nouvel essai efface l'ancien problème.
        p.sign(asked, at(130));
        assert!(p.advice(at(131)).is_none());
        p.sign(refused, at(132));
        let bad_key = p.advice(at(132)).unwrap();
        assert_eq!(
            std::collections::HashSet::from([silent, stuck, no_access, bad_key].map(|a| a.text))
                .len(),
            4
        );
        p.event(&json!({"type":"auth_state","logged_in":true}), at(133));
        assert!(p.advice(at(900)).is_none());
        p.event(&json!({"type":"auth_state","logged_in":false}), at(901));
        assert!(p.advice(at(902)).is_none() && p.advice(at(1000)).is_some());
    }
    #[test]
    fn journal_is_read_to_the_end() {
        let text = b"rien\n\xff\xfe\nI zeroconf: received addUser\nlogin failed: make sure";
        let signs: Vec<_> = listen(&text[..]).iter().collect();
        assert_eq!(signs, [Sign::Asked, Sign::Refused]);
    }
    #[test]
    fn loopback() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let (tx, cmd) = mpsc::sync_channel(4);
        let (events, rx) = mpsc::sync_channel(4);
        let worker = thread::spawn(move || {
            let _ = bridge(port, cmd, events);
        });
        let (tcp, _) = server.accept().unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let mut ws = tungstenite::accept(tcp).unwrap();
        ws.send(Message::text(r#"{"type":"auth_state","logged_in":true}"#))
            .unwrap();
        let event = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(event["logged_in"], true);
        let msg = json!({"type":"command","command":"pause"});
        tx.send(msg.clone()).unwrap();
        let res = ws.read().unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(res.to_text().unwrap()).unwrap(),
            msg
        );
        drop(tx);
        worker.join().unwrap();
    }
}
