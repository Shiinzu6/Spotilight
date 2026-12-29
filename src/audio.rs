//! Préférences locales appliquées à la création du processus Soloist.
use crate::engine;
use crate::langue::{a_traduire, tr};
use crate::platform::audio::outputs;
use serde_json::{json, Value};
use std::{cell::OnceCell, fs, io, process::Command};
const LEVELS: [(&str, &str); 5] = [
    ("auto", a_traduire("Mémorisée")),
    ("off", a_traduire("Désactivée")),
    ("quiet", a_traduire("Faible")),
    ("normal", a_traduire("Normale")),
    ("loud", a_traduire("Forte")),
];
const CACHE_MB: [u32; 6] = [100, 250, 500, 1000, 2000, 0];

#[derive(Clone, Debug)]
pub(crate) struct Output {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug)]
pub struct Audio {
    output: String,
    devices: OnceCell<Vec<Output>>,
    normalization: usize,
    exclusive: bool,
    initial: u8,
    cache: usize,
}

impl Default for Audio {
    fn default() -> Self {
        Self::from_value(&Value::Null)
    }
}

fn cycle(index: usize, delta: i32, count: usize) -> usize {
    (index as i64 + i64::from(delta)).rem_euclid(count as i64) as usize
}

impl Audio {
    fn from_value(v: &Value) -> Self {
        Self {
            output: v["output"].as_str().unwrap_or_default().into(),
            devices: OnceCell::new(),
            normalization: LEVELS
                .iter()
                .position(|(id, _)| v["normalization"] == *id)
                .unwrap_or(0),
            exclusive: v["exclusive"].as_bool().unwrap_or(false),
            initial: v["initial"].as_u64().filter(|n| *n <= 100).unwrap_or(50) as u8,
            cache: CACHE_MB
                .iter()
                .position(|mb| v["cache_mb"] == *mb)
                .unwrap_or(0),
        }
    }

    fn value(&self) -> Value {
        json!({
            "output": self.output, "normalization": LEVELS[self.normalization].0,
            "exclusive": self.exclusive, "initial": self.initial, "cache_mb": CACHE_MB[self.cache],
        })
    }

    pub fn load() -> Self {
        fs::read(engine::home().join("audio.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .map(|v| Self::from_value(&v))
            .unwrap_or_default()
    }

    pub fn save(&self) -> io::Result<()> {
        let dir = engine::home();
        fs::create_dir_all(&dir)?;
        let tmp = dir.join("audio.json.tmp");
        fs::write(&tmp, self.value().to_string())?;
        fs::rename(tmp, dir.join("audio.json"))
    }

    fn selected(&self) -> Option<&Output> {
        self.devices
            .get_or_init(outputs)
            .iter()
            .find(|d| d.id == self.output)
    }

    pub fn exclusive(&self) -> bool {
        self.exclusive
    }
    pub fn rows(&self) -> Vec<(String, String, String)> {
        let (device, description) = match self.selected() {
            Some(output) => (
                // La sortie sans identifiant est celle du système.
                if output.id.is_empty() {
                    tr("Par défaut")
                } else {
                    output.name.as_str()
                },
                crate::os!(
                    tr("Choisis une sortie Windows pour Spotilight."),
                    tr("Choisis une sortie du Mac pour Spotilight.")
                ),
            ),
            None => (
                tr("Par défaut"),
                crate::os!(
                    tr("Sortie indisponible. Windows prend le relais."),
                    tr("Sortie indisponible. macOS prend le relais.")
                ),
            ),
        };
        let mb = CACHE_MB[self.cache];
        vec![
            (tr("Sortie audio").into(), description.into(), device.into()),
            (
                tr("Normalisation").into(),
                tr("Équilibre le volume entre les morceaux.").into(),
                tr(LEVELS[self.normalization].1).into(),
            ),
            (
                tr("Mode exclusif").into(),
                tr("Peut couper le son des autres applications.").into(),
                if self.exclusive {
                    tr("Activé")
                } else {
                    tr("Désactivé")
                }
                .into(),
            ),
            (
                tr("Volume initial").into(),
                tr("Volume demandé au démarrage de Soloist.").into(),
                trf!("{n} %", n = self.initial),
            ),
            (
                tr("Cache audio").into(),
                tr("Espace maximal sur le disque.").into(),
                if mb == 0 {
                    tr("Sans limite").into()
                } else {
                    trf!("{n} Mo", n = mb)
                },
            ),
        ]
    }

    pub fn change(&mut self, index: usize, delta: i32) {
        if delta == 0 {
            return;
        }
        match index {
            0 => {
                self.devices.take();
                let list = self.devices.get_or_init(outputs);
                let current = list.iter().position(|d| d.id == self.output).unwrap_or(0);
                self.output = list[cycle(current, delta, list.len())].id.clone();
            }
            1 => self.normalization = cycle(self.normalization, delta, LEVELS.len()),
            2 => self.exclusive ^= delta % 2 != 0,
            3 => {
                self.initial = (i64::from(self.initial) + 5 * i64::from(delta)).clamp(0, 100) as u8
            }
            4 => self.cache = cycle(self.cache, delta, CACHE_MB.len()),
            _ => {}
        }
    }

    pub(crate) fn configure(&self, cmd: &mut Command) {
        cmd.arg("--cache-size")
            .arg(CACHE_MB[self.cache].to_string());
        // La valeur « auto » est implicite. Ne pas imposer cette option aux
        // versions antérieures à Soloist 2.1 quand l'utilisateur n'a rien changé.
        if self.normalization != 0 {
            cmd.arg("--volume-normalization")
                .arg(LEVELS[self.normalization].0);
        }
        cmd.arg("--initial-volume").arg(self.initial.to_string());
        if self.exclusive {
            cmd.arg("--exclusive");
        }
        // Si un casque a été débranché depuis l'enregistrement, suivre la sortie par défaut.
        if !self.output.is_empty() {
            if let Some(output) = self.selected() {
                cmd.arg("--audio-device").arg(&output.id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn args(audio: &Audio) -> Vec<String> {
        // Vérifier la commande sans lancer Soloist ni ouvrir de périphérique audio.
        let mut cmd = Command::new("soloist.exe");
        audio.configure(&mut cmd);
        cmd.get_args()
            .map(|arg| arg.to_string_lossy().to_string())
            .collect()
    }

    #[test]
    fn defaults_and_invalid_values_are_safe() {
        let invalid = Audio::from_value(&json!({
            "normalization": "--single-track", "exclusive": "true", "initial": 255, "cache_mb": 10
        }));
        assert_eq!(
            args(&invalid),
            ["--cache-size", "100", "--initial-volume", "50"]
        );
        assert_eq!(args(&invalid), args(&Audio::default()));
    }

    #[test]
    fn audio_settings_survive_a_round_trip() {
        let mut p = Audio::default();
        p.change(1, -1);
        p.change(2, 1);
        p.change(3, 2);
        p.change(4, 1);
        let saved = p.value().to_string();
        let restored = Audio::from_value(&serde_json::from_str(&saved).unwrap());
        assert_eq!(
            args(&restored),
            [
                "--cache-size",
                "250",
                "--volume-normalization",
                "loud",
                "--initial-volume",
                "60",
                "--exclusive"
            ]
        );
        p.change(3, -100);
        assert_eq!(p.initial, 0);
        p.change(3, 100);
        assert_eq!(p.initial, 100);
    }

    #[test]
    fn only_a_current_windows_output_can_be_selected() {
        let mut p = Audio::from_value(&json!({"output":"unplugged"}));
        p.devices
            .set(vec![
                Output {
                    id: String::new(),
                    name: "Windows".into(),
                },
                Output {
                    id: "test-id".into(),
                    name: "Écouteurs".into(),
                },
            ])
            .unwrap();
        assert!(!args(&p).contains(&"--audio-device".to_owned()));
        p.output = "test-id".into();
        assert!(args(&p).ends_with(&["--audio-device".into(), "test-id".into()]));
        assert_eq!(p.rows()[0].2, "Écouteurs");
    }
}
