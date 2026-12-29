//! Local Google Cast declarations. A Cast UUID is never a Spotify device ID.
use crate::connect::Device;
use crate::langue::tr;
use mdns_sd::{Receiver, ServiceDaemon, ServiceEvent};
use std::time::{Duration, Instant};

const SERVICE: &str = "_googlecast._tcp.local.";

struct Browser {
    daemon: ServiceDaemon,
    events: Receiver<ServiceEvent>,
}
impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self.daemon.shutdown();
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceiverInfo {
    instance: String,
    id: String,
    pub name: String,
    pub group: bool,
}
impl ReceiverInfo {
    fn new(instance: &str, id: &str, friendly: &str, model: &str) -> Self {
        let clean = |s: &str| {
            s.chars()
                .filter(|c| !c.is_control())
                .take(100)
                .collect::<String>()
                .trim()
                .to_owned()
        };
        let fallback = mdns_sd::instance_name_unescaped(instance);
        let name = [friendly, model, &fallback]
            .into_iter()
            .map(clean)
            .find(|s| !s.is_empty())
            .unwrap_or_else(|| "Google Cast".into());
        let instance = instance.to_ascii_lowercase();
        let group = model.to_ascii_lowercase().contains("cast group")
            || instance.starts_with("google-cast-group-");
        Self {
            instance,
            id: id.trim().to_ascii_lowercase(),
            name,
            group,
        }
    }
    pub fn label(&self) -> &'static str {
        if self.group {
            tr("Groupe Google Cast")
        } else {
            "Google Cast"
        }
    }
}

#[derive(Default)]
pub struct Discovery {
    browser: Option<Browser>,
    started: Option<Instant>,
    found: Vec<ReceiverInfo>,
    pub local: Vec<ReceiverInfo>,
    pub paired: Vec<Option<ReceiverInfo>>,
    pub failed: bool,
    pub searching: bool,
}
impl Discovery {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    fn start(&mut self) -> mdns_sd::Result<()> {
        let daemon = ServiceDaemon::new()?;
        let events = match daemon.browse(SERVICE) {
            Ok(rx) => rx,
            Err(e) => {
                let _ = daemon.shutdown();
                return Err(e);
            }
        };
        self.browser = Some(Browser { daemon, events });
        Ok(())
    }
    fn update(&mut self, d: ReceiverInfo) -> bool {
        if let Some(old) = self
            .found
            .iter_mut()
            .find(|r| r.instance == d.instance || !d.id.is_empty() && r.id == d.id)
        {
            if *old == d {
                return false;
            }
            *old = d;
        } else {
            if self.found.len() >= 256 {
                return false;
            }
            self.found.push(d);
        }
        true
    }
    fn remove(&mut self, instance: &str) -> bool {
        let n = self.found.len();
        self.found
            .retain(|d| !d.instance.eq_ignore_ascii_case(instance));
        self.found.len() != n
    }
    pub fn reconcile(&mut self, spotify: &[Device]) {
        // Pair names one to one so two distinct rooms with the same name survive.
        let key = |s: &str| {
            s.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        };
        self.local.clone_from(&self.found);
        self.local.sort_by_cached_key(|d| key(&d.name));
        self.paired = spotify
            .iter()
            .map(|device| {
                if matches!(device.kind.as_str(), "smartphone" | "computer" | "tablet") {
                    return None;
                }
                let name = key(&device.name);
                let index = self.local.iter().position(|d| key(&d.name) == name)?;
                Some(self.local.remove(index))
            })
            .collect();
    }
    pub fn poll(&mut self, open: bool, spotify: &[Device]) -> bool {
        if !open {
            if self.started.is_some() {
                self.reset();
            }
            return false;
        }
        let mut dirty = false;
        if self.started.is_none() {
            self.started = Some(Instant::now());
            self.failed = self.start().is_err();
            self.searching = !self.failed;
            dirty = true;
        }
        let mut changed = false;
        for _ in 0..32 {
            let Some(b) = self.browser.as_ref() else {
                break;
            };
            let Ok(event) = b.events.try_recv() else {
                if b.events.is_disconnected() {
                    self.failed = true;
                    self.browser = None;
                    dirty = true;
                }
                break;
            };
            match event {
                ServiceEvent::ServiceResolved(info) => {
                    let prop = |k| info.get_property_val_str(k).unwrap_or_default();
                    changed |= self.update(ReceiverInfo::new(
                        info.get_fullname(),
                        prop("id"),
                        prop("fn"),
                        prop("md"),
                    ));
                }
                ServiceEvent::ServiceRemoved(_, name) => changed |= self.remove(&name),
                _ => {}
            }
        }
        if changed {
            self.reconcile(spotify);
        }
        if self.searching
            && (self.failed
                || !self.found.is_empty()
                || self
                    .started
                    .is_some_and(|t| t.elapsed() >= Duration::from_secs(5)))
        {
            self.searching = false;
            dirty = true;
        }
        dirty || changed
    }
    pub fn note(&self) -> &'static str {
        if self.failed {
            tr("Détection Cast indisponible. Actualise pour réessayer.")
        } else if self.searching {
            tr("Recherche Google Cast…")
        } else if self.started.is_some() && self.found.is_empty() {
            tr("Aucun appareil Cast détecté sur ce réseau.")
        } else {
            ""
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn room(id: &str, name: &str) -> ReceiverInfo {
        ReceiverInfo::new(&format!("Nest-{id}.{SERVICE}"), id, name, "Nest Audio")
    }
    #[test]
    fn narrow_panel_keeps_spotify_targets_and_local_groups_separate() {
        use crate::{
            app::{Action, App},
            panels::Pane,
            render::Surface,
            ui::Canvas,
        };
        let mut a = App::new(false);
        a.pane = Pane::Connect;
        a.connect.cast.update(room("1", "Cuisine"));
        a.connect.cast.update(ReceiverInfo::new(
            "Google-Cast-Group-7._googlecast._tcp.local.",
            "7",
            "Maison",
            "Google Cast Group",
        ));
        a.connect.list.push(Device {
            id: "spotify-id".into(),
            kind: "speaker".into(),
            name: "Cuisine".into(),
            active: false,
            blocked: false,
            volume: true,
        });
        a.connect.cast.reconcile(&a.connect.list);
        let frame = Surface::new(1100, 800, |pixels| pixels.fill(0)).unwrap();
        let mut c = Canvas {
            dc: frame.dc,
            w: 1100,
            h: 800,
            scale: 1.,
            hover: None,
            hits: vec![],
        };
        c.right_panel(&a, 812, 0);
        let action_count = |action| c.hits.iter().filter(|h| h.action == action).count();
        assert_eq!(action_count(Action::Transfer(0)), 1);
        assert_eq!(action_count(Action::CastHelp), 1);
        assert_eq!(action_count(Action::Transfer(1)), 0);
    }
    #[test]
    fn groups_and_speakers_follow_announcements() {
        let mut d = Discovery::default();
        assert!(d.update(room("1", "Cuisine")));
        assert!(!d.update(room("1", "Cuisine")));
        assert!(d.update(room("1", "Bureau")));
        let group = ReceiverInfo::new(
            "Google-Cast-Group-7._googlecast._tcp.local.",
            "7",
            "Maison",
            "Google Cast Group",
        );
        assert!(group.group);
        d.update(group);
        d.reconcile(&[]);
        assert_eq!(d.local.len(), 2);
        assert!(d.remove("NEST-1._googlecast._tcp.local."));
        d.reconcile(&[]);
        assert_eq!(d.local[0].name, "Maison");
        assert_eq!(d.local.len(), 1);
    }
    #[test]
    fn matching_does_not_invent_device_ids_or_collapse_namesakes() {
        let mut d = Discovery::default();
        d.update(room("1", "Séjour"));
        d.update(room("2", "Séjour"));
        let spotify = Device {
            id: "opaque".into(),
            kind: "speaker".into(),
            name: "  SÉJOUR ".into(),
            active: false,
            blocked: false,
            volume: true,
        };
        d.reconcile(&[spotify]);
        assert_eq!(d.local.len(), 1);
        assert!(d.paired[0].is_some());
        d.reconcile(&[]);
        assert_eq!(d.local.len(), 2);
    }
    #[test]
    #[ignore = "Vérification locale du service Google Cast"]
    fn live_cast_discovery() {
        let mut d = Discovery::default();
        for _ in 0..100 {
            d.poll(true, &[]);
            assert!(!d.failed);
            std::thread::sleep(Duration::from_millis(100));
        }
        println!(
            "Cast receivers: {}, groups: {}",
            d.found.iter().filter(|r| !r.group).count(),
            d.found.iter().filter(|r| r.group).count()
        );
        d.poll(false, &[]);
        assert!(d.browser.is_none() && d.local.is_empty());
    }
}
