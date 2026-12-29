use crate::langue::tr;
use crate::platform::process;
pub use crate::platform::process::{app_ram, home};
use serde_json::Value;
use std::{
    fs, io,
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

pub struct Engine {
    child: Child,
    pub setup: bool,
    pub connected: bool,
    started: Instant,
    pipe: Option<(SyncSender<Value>, Receiver<Value>)>,
}

/// Nom affiché dans Spotify Connect. Les dossiers et identifiants gardent « Sillage »
/// pour retrouver la session, les réglages et les autorisations.
pub const NAME: &str = "Spotilight";

pub enum Update {
    Wait,
    Configured,
    Failed(&'static str),
}

impl Engine {
    pub fn pid(&self) -> u32 {
        self.child.id()
    }
    pub fn spawn(setup: bool) -> io::Result<Self> {
        let data = home().join("data");
        fs::create_dir_all(&data)?;
        if setup {
            // Le terminal du processus officiel reçoit la clé directement.
            return Ok(Self::started(process::setup_key(&data)?, true));
        }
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
        .stdout(Stdio::null())
        .stderr(Stdio::null());
        crate::audio::Audio::load().configure(&mut cmd);
        process::hide_console(&mut cmd);
        let child = cmd.arg("--data-dir").arg(data).spawn()?;
        Ok(Self::started(child, false))
    }
    fn started(child: Child, setup: bool) -> Self {
        Self {
            child,
            setup,
            connected: false,
            started: Instant::now(),
            pipe: None,
        }
    }
    pub fn update(&mut self, events: &mut Vec<Value>) -> Update {
        match self.child.try_wait() {
            Ok(Some(exit)) if self.setup && exit.success() => return Update::Configured,
            Ok(Some(_)) if self.setup => {
                return Update::Failed(tr("Clé non enregistrée. Relance la saisie dans Soloist."))
            }
            Ok(Some(_)) | Err(_) => {
                return Update::Failed(tr(
                    "Soloist s’est arrêté. Vérifie la clé et la version du moteur.",
                ))
            }
            _ => {}
        }
        if self.setup {
            return Update::Wait;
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
        Update::Wait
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
        let mut engine = Engine::spawn(false).expect("Soloist installé");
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
