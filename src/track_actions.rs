//! Actions sur le titre capturé à l'ouverture du menu, même si la liste a changé.
use crate::langue::tr;
use crate::platform::sys::Foundation::HWND;
use crate::{
    app::App,
    player::{spotify_uri, Item},
    track_menu::Choice,
};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

fn track_uri(item: &Item) -> Option<String> {
    spotify_uri(&item.uri).filter(|uri| uri.starts_with("spotify:track:"))
}

// Soloist's command_result confirms dispatch, not insertion. Track only
// explicit queue entries: a context occurrence of the song is not a receipt.
#[derive(Default)]
pub(crate) struct QueueEdits {
    explicit: Vec<String>,
    pub(crate) confirmed: Vec<String>,
    pending: Vec<(String, usize)>,
    sent: Option<Instant>,
    reads: usize,
}

impl QueueEdits {
    pub(crate) fn waiting(&self) -> bool {
        self.sent.is_some()
    }
    pub(crate) fn begin(&mut self, uri: String) {
        let count = self.explicit.iter().filter(|s| **s == uri).count();
        let previous = self
            .pending
            .iter()
            .rev()
            .find(|(s, _)| *s == uri)
            .map_or(0, |p| p.1);
        self.pending.push((uri, count.max(previous) + 1));
        self.sent = Some(Instant::now());
        self.reads = 0;
    }

    pub fn observe(&mut self, event: &Value) -> Option<usize> {
        let rows = event["upcoming"].as_array()?;
        self.explicit.clear();
        let mut confirmed = None;
        for (index, row) in rows.iter().enumerate() {
            if row["source"] != "queue" {
                continue;
            }
            let Some(uri) = row["item"]["uri"].as_str() else {
                continue;
            };
            self.explicit.push(uri.to_owned());
            if self.pending.iter().any(|(s, _)| s == uri) {
                let count = self.explicit.iter().filter(|s| *s == uri).count();
                if let Some(i) = self
                    .pending
                    .iter()
                    .position(|(s, n)| s == uri && count >= *n)
                {
                    self.confirmed.push(self.pending.remove(i).0);
                    confirmed = Some(index + 1);
                }
            }
        }
        // The default ten-row event can omit later additions.
        if rows.len() != 10 {
            let mut available = self.explicit.iter().collect::<Vec<_>>();
            self.confirmed.retain(|uri| {
                if let Some(i) = available.iter().position(|v| *v == uri) {
                    available.swap_remove(i);
                    true
                } else {
                    false
                }
            });
        }
        if self.pending.is_empty() {
            self.sent = None;
        }
        confirmed
    }
}

impl App {
    pub(crate) fn check_queue_edits(&mut self) -> bool {
        if self.connect.selected.is_some() || !self.player.paired || self.demo {
            if self.queue_edits.sent.is_some()
                || !self.queue_edits.explicit.is_empty()
                || !self.queue_edits.confirmed.is_empty()
            {
                self.queue_edits = Default::default();
            }
            return false;
        }
        let Some(sent) = self.queue_edits.sent else {
            return false;
        };
        if sent.elapsed() >= Duration::from_secs(5) {
            for (uri, _) in self.queue_edits.pending.drain(..) {
                self.mix.forget_manual(&uri);
            }
            self.queue_edits.sent = None;
            self.tell(tr(
                "Ajout non confirmé. Vérifie la file sur l’appareil actif.",
            ));
            return true;
        }
        // A broadcast can be truncated or absent. Retry only the local read,
        // never the insertion, which would add duplicates.
        if [250, 1200, 3000]
            .get(self.queue_edits.reads)
            .is_some_and(|&ms| sent.elapsed() >= Duration::from_millis(ms))
        {
            self.queue_edits.reads += 1;
            self.send(json!({"type":"command","command":"get_queue","limit":0}));
        }
        false
    }

    pub(crate) fn track_action(&mut self, choice: Choice, item: Item, hwnd: HWND) {
        use Choice::*;
        match choice {
            Artist | Album => self.open_track_page(Some(item), matches!(choice, Artist)),
            Jam => self.show_pane(crate::panels::Pane::Connect),
            Playlist | Sleep => {} // Sous-menus gérés par la fenêtre.
            Queue | Like | Pin | Copy | Spotify => {
                let Some(uri) = track_uri(&item) else {
                    self.tell(tr("Ce titre n’a pas de lien Spotify valide."));
                    return;
                };
                match choice {
                    Queue => {
                        if self.connect.transferring {
                            self.tell(tr("Attends la fin du changement d’appareil."));
                            return;
                        }
                        if self.local_queue.is_some() {
                            self.local_add(item);
                            return;
                        }
                        let cmd = json!({"type":"command","command":"add_to_queue","uri":uri});
                        if self.demo || self.connect.selected.is_some() {
                            self.send(cmd);
                            return;
                        }
                        if self.mix.waiting() {
                            self.tell(tr("Attends le démarrage de la lecture aléatoire."));
                            return;
                        }
                        if !self.player.active {
                            self.tell(tr("Sélectionne l’appareil de lecture dans Connect."));
                            return;
                        }
                        if !self.engine.as_ref().is_some_and(|e| e.send(cmd)) {
                            self.tell(tr("Connexion à Soloist interrompue."));
                            return;
                        }
                        self.mix.manual_queue(&uri);
                        self.queue_edits.begin(uri);
                        self.tell(tr("Ajout à la file d’attente…"));
                    }
                    Like => self.like(uri),
                    Pin => {
                        if let Some(i) = self.pins.iter().position(|v| v.0 == uri) {
                            self.pins.remove(i);
                        } else {
                            self.pins.insert(0, (uri, item.name));
                        }
                        self.save_pins();
                    }
                    Copy => {
                        let id = uri.trim_start_matches("spotify:track:");
                        let link = format!("https://open.spotify.com/track/{id}");
                        self.tell(if unsafe { crate::platform::app::copy_text(hwnd, &link) } {
                            tr("Lien du titre copié.")
                        } else {
                            tr("Presse-papiers indisponible.")
                        });
                    }
                    Spotify => {
                        if !crate::jam::open(&uri) {
                            self.tell(crate::os!(
                                tr("Impossible d’ouvrir Spotify sur ce PC."),
                                tr("Impossible d’ouvrir Spotify sur ce Mac.")
                            ));
                        }
                    }
                    _ => unreachable!(),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirms_only_new_explicit_rows_and_reports_the_position() {
        let id = "spotify:track:0123456789012345678901";
        let mut edits = QueueEdits::default();
        let row = |src: &str| json!({"source":src,"item":{"uri":id}});
        let initial = json!({"upcoming":[row("queue"),row("context")]});
        assert_eq!(edits.observe(&initial), None);
        edits.begin(id.into());
        edits.begin(id.into());
        assert_eq!(edits.observe(&initial), None);
        let one = json!({"upcoming":[row("queue"),row("queue"),row("context")]});
        assert_eq!(edits.observe(&one), Some(2));
        assert_eq!(edits.observe(&one), None);
        assert!(edits.sent.is_some());
        assert_eq!(
            edits.observe(&json!({"upcoming":[row("queue"),row("queue"),row("queue")]})),
            Some(3)
        );
        assert!(edits.sent.is_none());
    }

    #[test]
    fn only_valid_tracks_can_be_queued_or_shared() {
        let id = "0123456789012345678901";
        let mut item = Item {
            uri: format!("https://open.spotify.com/track/{id}?si=whatever"),
            ..Default::default()
        };
        assert_eq!(track_uri(&item), Some(format!("spotify:track:{id}")));
        item.uri = format!("spotify:album:{id}");
        assert!(track_uri(&item).is_none());
        item.uri = "spotify:track:bad".into();
        assert!(track_uri(&item).is_none());
    }
}
