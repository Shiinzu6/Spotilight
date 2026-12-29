use crate::langue::tr;
use crate::{
    app::{Action::*, App},
    icons as g,
    player::spotify_uri,
    ui::{Canvas, ACCENT, DIM, TEXT},
};
#[derive(Default)]
pub struct Dialog {
    pub value: String,
    pub error: &'static str,
}

fn extract(raw: &str) -> Option<String> {
    raw.split_whitespace().find_map(|token| {
        let token = token.trim_matches([
            '<', '>', '(', ')', '[', ']', '«', '»', ',', '.', '"', '\'', '\u{200b}', '\u{feff}',
        ]);
        let s = token.split(['?', '#']).next()?;
        if let Some(uri) = spotify_uri(s) {
            return Some(uri);
        }
        if s.len() == 22 && s.starts_with("37i9dQZF1EJ") {
            return spotify_uri(&format!("spotify:playlist:{s}"));
        }
        let path = s
            .strip_prefix("open.spotify.com/")
            .or_else(|| s.strip_prefix("http://open.spotify.com/"))
            .or_else(|| s.strip_prefix("https://open.spotify.com/embed/"))?;
        spotify_uri(&format!("https://open.spotify.com/{path}"))
    })
}
fn error(raw: &str) -> &'static str {
    if raw.trim().is_empty() {
        tr("Aucun lien dans le presse-papiers. Copie le lien du Blend.")
    } else if raw.contains("spotify.link/") || raw.contains("/blend/") {
        tr("Utilise Partager → Copier le lien de la playlist du Blend.")
    } else {
        tr("Lien non reconnu. Copie le lien de la playlist dans Spotify.")
    }
}
impl App {
    pub fn paste_link(&mut self, raw: &str, only_blend: bool) {
        let parsed = extract(raw);
        if let Some(uri) = parsed.as_ref().filter(|u| crate::blends::is(u)) {
            if self.demo || !self.web.connected {
                let msg = tr("Connecte ton compte Spotify pour enregistrer un Blend.");
                if let Some(d) = self.import.as_mut() {
                    d.error = msg
                } else {
                    self.tell(msg)
                }
                return;
            }
            let known = self.web.lists.items.iter().any(|i| i.uri == *uri);
            self.web.add_blend(uri.clone());
            self.import = None;
            if let Some(i) = self.web.lists.items.iter().position(|l| l.uri == *uri) {
                self.go(crate::catalog::View::Playlist(i));
            }
            self.tell(if known {
                tr("Ce Blend est déjà dans ta bibliothèque.")
            } else {
                tr("Blend ajouté à la bibliothèque.")
            });
        } else if let Some(uri) = parsed.as_ref().filter(|_| !only_blend) {
            self.launch(uri.clone());
        } else {
            let reason = if parsed.is_some() {
                tr("Ce lien Spotify ne correspond pas à un Blend.")
            } else {
                error(raw)
            };
            if let Some(d) = self.import.as_mut() {
                d.error = reason
            } else {
                self.tell(reason)
            }
        }
    }
    pub fn input_blend(&mut self, c: char) {
        let Some(d) = self.import.as_mut() else {
            return;
        };
        if self.select_all {
            d.value.clear();
            self.select_all = false;
        }
        if c == '\u{8}' {
            d.value.pop();
        } else if !c.is_control() && d.value.len() < 2048 {
            d.value.push(c);
        }
        d.error = "";
        self.reset_caret();
    }
}
impl Canvas {
    pub fn import_box(&mut self, a: &App) {
        let Some(d) = &a.import else { return };
        self.hits.clear();
        let w = 476.min(self.w - 32);
        let x = (self.w - w) / 2;
        let y = (self.h - 224) / 2;
        self.zone(0, 0, self.w, self.h, CloseBlend);
        crate::render::overlay(
            self.dc,
            self.rect(0, 0, self.w, self.h),
            0x74000000,
            0x74000000,
        );
        self.fill(x, y, w, 224, 16, 0x454545);
        self.fill(x + 1, y + 1, w - 2, 222, 15, 0x222222);
        self.zone(x, y, w, 224, BlendField);
        self.text(
            x + 24,
            y + 15,
            w - 82,
            32,
            tr("Ajouter un Blend"),
            22,
            700,
            TEXT,
            0,
        );
        self.icon(x + w - 32, y + 31, g::CLOSE, 16, CloseBlend, false);
        self.label(
            x + 24,
            y + 48,
            w - 48,
            22,
            tr("Dans Spotify, ouvre le Blend puis Partager → Copier le lien."),
        );
        self.fill(
            x + 24,
            y + 82,
            w - 48,
            46,
            9,
            if d.error.is_empty() { ACCENT } else { 0xff9999 },
        );
        self.fill(x + 25, y + 83, w - 50, 44, 8, 0x181818);
        self.glyph(x + 46, y + 105, g::LINK, 16, DIM);
        self.search_text(
            a,
            self.rect(x + 64, y + 83, w - 178, 44),
            &d.value,
            tr("Lien de la playlist"),
            14,
            true,
        );
        self.zone(x + 26, y + 83, w - 136, 44, BlendField);
        self.button(x + w - 108, y + 86, 80, tr("Coller"), PasteBlend, false);
        if !d.error.is_empty() {
            self.text(x + 24, y + 130, w - 48, 26, d.error, 13, 500, 0xffaaaa, 0);
        }
        self.button(x + w - 234, y + 164, 98, tr("Annuler"), CloseBlend, false);
        self.button(x + w - 126, y + 164, 102, tr("Ajouter"), SaveBlend, true);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_links() {
        let id = "37i9dQZF1EJ12345678901";
        for link in [
            id.to_string(),
            format!("Écoute ça ! <https://open.spotify.com/intl-fr/playlist/{id}?si=xyz>"),
            format!("open.spotify.com/playlist/{id}"),
            format!("spotify:playlist:{id}?si=abc"),
        ] {
            assert_eq!(extract(&link), Some(format!("spotify:playlist:{id}")));
        }
        assert!(
            extract("https://open.spotify.com.other/playlist/37i9dQZF1EJ12345678901").is_none()
        );
    }
    #[test]
    fn dialog_preserves_library_on_invalid_input() {
        let mut a = App::new(false);
        a.act(OpenBlend, 0, None);
        a.act(
            PasteBlend,
            0,
            Some("https://open.spotify.com/track/1234567890123456789012".into()),
        );
        a.act(SaveBlend, 0, None);
        assert!(!a.import.as_ref().unwrap().error.is_empty());
        a.select_all = true;
        a.input_blend('a');
        assert_eq!(a.import.as_ref().unwrap().value, "a");
        a.act(CloseBlend, 0, None);
        assert!(a.import.is_none());
    }
}
