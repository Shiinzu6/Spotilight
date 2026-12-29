//! Saisie de la clé Soloist. Elle reste en mémoire le temps de la montrer, puis
//! passe à Soloist par son entrée standard : jamais en argument, dans un
//! fichier ou dans un journal de Spotilight.
use crate::{app::App, engine, langue::tr, platform::process};
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Good,
    /// 32 caractères hexadécimaux, comme un Client ID ou un Client Secret.
    Client,
    Unknown,
}

impl Shape {
    /// Le début « spak_ » n'est pas garanti par Spotify : prévenir sans bloquer.
    fn of(key: &str) -> Self {
        if key.strip_prefix("spak_").is_some_and(|k| !k.is_empty()) {
            Self::Good
        } else if key.len() == 32 && key.bytes().all(|c| c.is_ascii_hexdigit()) {
            Self::Client
        } else {
            Self::Unknown
        }
    }
    pub fn warning(self) -> Option<&'static str> {
        match self {
            Self::Good => None,
            Self::Client => Some(tr(
                "Ça ressemble à un Client ID ou à un Client Secret, pas à une clé Soloist.",
            )),
            Self::Unknown => Some(tr(
                "Ça ne ressemble pas à une clé Soloist, qui commence par spak_.",
            )),
        }
    }
}

#[derive(Default)]
pub struct Entry {
    /// Ouvre la saisie alors qu'une clé est déjà enregistrée.
    pub open: bool,
    pub key: Option<(String, Shape)>,
    pub error: Option<&'static str>,
    pub saving: Option<Receiver<Result<(), Failure>>>,
}

impl Entry {
    fn paste(&mut self, value: Option<&str>) {
        self.key = None;
        self.error = None;
        let key = value.unwrap_or_default().trim();
        if key.is_empty() {
            self.error = Some(tr("Presse-papiers vide. Copie ta clé sur la page Soloist."));
        } else if key.len() > 4096 || !key.bytes().all(|c| c.is_ascii_graphic()) {
            // Règle de Soloist. Ne pas montrer un texte copié pour autre chose.
            self.error = Some(tr(
                "Ce texte n’est pas une clé. Copie ta clé sur la page Soloist.",
            ));
        } else {
            self.key = Some((key.to_owned(), Shape::of(key)));
        }
    }
}

/// Fin de la clé seulement, pour la reconnaître une fois enregistrée.
fn masked(key: &str) -> String {
    let start = if key.starts_with("spak_") {
        "spak_"
    } else {
        ""
    };
    let end = if key.len() >= 16 {
        &key[key.len() - 4..]
    } else {
        ""
    };
    format!("{start}••••{end}")
}

/// Pourquoi la clé n'a pas été enregistrée.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Failure {
    /// Un autre Soloist garde le dossier.
    Locked,
    Other,
}

/// Le dossier peut rester pris un instant, le temps qu'un ancien Soloist se ferme.
fn save(key: &str) -> Result<(), Failure> {
    let start = Instant::now();
    loop {
        engine::clear_leftover();
        match save_once(key).unwrap_or(Err(Failure::Other)) {
            Err(Failure::Locked) if start.elapsed() < Duration::from_secs(8) => {
                thread::sleep(Duration::from_millis(500))
            }
            result => return result,
        }
    }
}

/// Commande officielle « setup-api-key », qui lit la clé sur son entrée standard.
fn save_once(key: &str) -> std::io::Result<Result<(), Failure>> {
    let data = engine::home().join("data");
    std::fs::create_dir_all(&data)?;
    let mut cmd = Command::new(engine::binary());
    cmd.current_dir(engine::home())
        .arg("setup-api-key")
        .arg("--data-dir")
        .arg(data)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    process::hide_console(&mut cmd);
    let mut child = cmd.spawn()?;
    let sent = child
        .stdin
        .take()
        .map(|mut input| input.write_all(format!("{key}\n").as_bytes()));
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(15) {
        if let Some(exit) = child.try_wait()? {
            if exit.success() && matches!(sent, Some(Ok(()))) {
                return Ok(Ok(()));
            }
            // Seule la cause est cherchée : ce texte n'est ni affiché ni gardé.
            let mut text = vec![];
            if let Some(output) = child.stderr.take() {
                let _ = output.take(4096).read_to_end(&mut text);
            }
            return Ok(Err(if engine::locked(&String::from_utf8_lossy(&text)) {
                Failure::Locked
            } else {
                Failure::Other
            }));
        }
        thread::sleep(Duration::from_millis(30));
    }
    child.kill()?;
    child.wait()?;
    Ok(Err(Failure::Other))
}

impl App {
    /// L'écran de saisie est affiché et attend une clé.
    pub(crate) fn key_entry(&self) -> bool {
        let k = &self.guide.key;
        !self.demo
            && self.installed
            && self.guide.installing.is_none()
            && k.saving.is_none()
            && (self.prefs || self.engine.is_none())
            && (!self.configured || k.open)
    }
    pub(crate) fn open_key_entry(&mut self) {
        self.guide.key = Entry {
            open: true,
            ..Default::default()
        };
        self.guide.engine_error = None;
        self.prefs = true;
        self.installed = engine::binary().is_file();
    }
    pub(crate) fn paste_key(&mut self, value: Option<&str>) {
        if self.key_entry() {
            self.guide.engine_error = None;
            self.guide.key.paste(value);
        }
    }
    pub(crate) fn save_key(&mut self) {
        if !self.key_entry() {
            return;
        }
        let Some((key, _)) = self.guide.key.key.clone() else {
            return;
        };
        // Soloist refuse une nouvelle clé tant qu'il tourne.
        self.stop_engine();
        self.doubt_key();
        let (tx, rx) = mpsc::channel();
        self.guide.key.error = None;
        self.guide.key.saving = Some(rx);
        thread::spawn(move || {
            let _ = tx.send(save(&key));
        });
    }
    pub(crate) fn poll_key(&mut self) -> bool {
        let Some(rx) = &self.guide.key.saving else {
            return false;
        };
        let saved = match rx.try_recv() {
            Err(TryRecvError::Empty) => return false,
            result => result.unwrap_or(Err(Failure::Other)),
        };
        self.guide.key.saving = None;
        if let Err(failure) = saved {
            self.guide.key.open = true;
            self.guide.key.error = Some(match failure {
                Failure::Locked => engine::locked_text(),
                Failure::Other => tr("Clé non enregistrée. Réessaie."),
            });
        } else {
            let key = self.guide.key.key.take();
            self.remember_key();
            self.start();
            if let Some((key, _)) = key {
                self.tell(&trf!("Clé enregistrée : {cle}", cle = masked(&key)));
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Action;
    const GOOD: &str = "spak_aB3xaB3xaB3xaB3xaB3xaB3xaB3xaB3x";

    #[test]
    fn shapes_and_mask() {
        assert_eq!(Shape::of(GOOD), Shape::Good);
        assert_eq!(Shape::of("spak_"), Shape::Unknown);
        assert_eq!(Shape::of("https://example.com"), Shape::Unknown);
        assert_eq!(Shape::of(&"0123456789abcdef".repeat(2)), Shape::Client);
        assert_eq!(masked(GOOD), "spak_••••aB3x");
        assert_eq!(masked("spak_abc"), "spak_••••");
    }
    #[test]
    fn paste_shows_the_key_and_refuses_other_texts() {
        let mut e = Entry::default();
        e.paste(Some(&format!("  {GOOD}\r\n")));
        assert_eq!(e.key, Some((GOOD.to_owned(), Shape::Good)));
        for bad in [None, Some(" \n"), Some("deux mots"), Some("clé")] {
            e.paste(bad);
            assert!(e.key.is_none() && e.error.is_some());
        }
    }
    #[test]
    fn entry_opens_and_closes_without_touching_playback() {
        let mut a = App::new(false);
        (a.installed, a.configured) = (true, true);
        assert!(!a.key_entry());
        a.open_key_entry();
        a.installed = true;
        assert!(a.key_entry());
        a.act(Action::PasteKey, 0, Some(GOOD.into()));
        assert!(a.guide.key.key.is_some());
        a.act(Action::Back, 0, None);
        assert!(!a.key_entry() && a.guide.key.key.is_none());
    }
}
