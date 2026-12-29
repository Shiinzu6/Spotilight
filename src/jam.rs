//! Passage explicite au client officiel. Aucun jeton de compte n'est lu par Sillage.
use crate::langue::{a_traduire, tr};
pub use crate::platform::jam::open;
use crate::platform::jam::{find_audio_preferences, launch, start_jam};
use std::{
    sync::mpsc::{channel, Receiver},
    thread,
};

fn code(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

// Conserver le lien HTTPS officiel et ses paramètres de partage. Un texte d'invitation
// peut contenir un message localisé avant le lien. Aucun texte libre n'est exécuté.
pub fn invitation(s: &str) -> Option<String> {
    s.split_whitespace().find_map(|part| {
        let url = part.trim_matches(['<', '>', '(', ')', '«', '»', ',', '.']);
        if url.len() > 2048
            || !url
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b":/_-.?%&=+#~".contains(&b))
        {
            return None;
        }
        let (path, suffix) = url.split_at(url.find(['?', '#']).unwrap_or(url.len()));
        let path = path.trim_end_matches('/');
        if let Some(id) = path.strip_prefix("https://spotify.link/") {
            return (code(id) && (5..=64).contains(&id.len())).then(|| url.to_owned());
        }
        let id = if let Some(id) = path.strip_prefix("spotify:socialsession:") {
            id
        } else {
            let path = path.strip_prefix("https://open.spotify.com/")?;
            let path = if path.starts_with("intl-") {
                path.split_once('/')?.1
            } else {
                path
            };
            let id = path
                .strip_prefix("socialsession/")
                .or_else(|| path.strip_prefix("jam/"))?;
            return (code(id) && (8..=128).contains(&id.len())).then(|| url.to_owned());
        };
        (code(id) && (8..=128).contains(&id.len()))
            .then(|| format!("https://open.spotify.com/socialsession/{id}{suffix}"))
    })
}

pub const MANUAL: &str =
    a_traduire("Dans Spotify, fais un clic droit sur un titre puis choisis « Lancer un Jam ».");
pub(crate) const START: &[&str] = &[
    "Lancer un Jam",
    "Démarrer un Jam",
    "Start a Jam",
    "Start Jam",
    "Lancer un jam",
];
pub(crate) const CONNECT: &[&str] = &["Se connecter à un appareil", "Connect to a device"];
pub(crate) const CREATE: &[&str] = &[
    "Créer une playlist, un dossier ou un Jam",
    "Create a playlist, folder, or Jam",
];
pub(crate) const ACTIVE: &[&str] = &[
    "Terminer le Jam",
    "Quitter le Jam",
    "End Jam",
    "Leave Jam",
    "End the Jam",
    "Leave the Jam",
];

pub fn host(uri: &str, title: &str) -> Receiver<&'static str> {
    let (tx, rx) = channel();
    let target = crate::player::spotify_uri(uri).unwrap_or_else(|| "spotify:home".into());
    let title = if target.starts_with("spotify:track:") {
        title.to_owned()
    } else {
        String::new()
    };
    if !launch(&target) {
        let _ = tx.send(tr(
            "Ouvre Spotify Desktop et choisis « Lancer un Jam » dans le menu du titre.",
        ));
        return rx;
    }
    thread::spawn(move || {
        let _ = tx.send(start_jam(&title));
    });
    rx
}

/// Ouvre uniquement la page des préférences. L'utilisateur garde le choix
/// de l'appareil et de la qualité, même si le menu n'est pas accessible.
pub fn audio_preferences() -> Receiver<&'static str> {
    let (tx, rx) = channel();
    if !open("spotify:home") {
        let _ = tx.send(tr(
            "Spotify Desktop est introuvable. Vérifie son installation.",
        ));
        return rx;
    }
    thread::spawn(move || {
        let _ = tx.send(if find_audio_preferences() {
            tr("Dans les préférences Spotify, cherche « Qualité sonore ».")
        } else {
            tr("Dans Spotify, clique sur ta photo de profil → Préférences → Qualité sonore.")
        });
    });
    rx
}

pub(crate) fn status(sent: bool, detected: bool) -> &'static str {
    match (sent, detected) {
        (true, true) => tr("Jam actif dans Spotify. Clique sur « Inviter » pour partager le lien."),
        (false, true) => tr("Un Jam est déjà en cours dans Spotify."),
        (true, false) => tr("Commande envoyée, Jam non confirmé. Vérifie dans Spotify."),
        (false, false) => tr(MANUAL),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinguish_dispatch_from_confirmation() {
        assert_eq!(status(false, false), MANUAL);
        assert!(status(false, true).contains("déjà"));
        assert!(status(true, false).contains("non confirmé"));
        assert!(status(true, true).contains("Jam actif"));
    }
    #[test]
    fn preserve_invitation_parameters() {
        assert_eq!(
            invitation("spotify:socialsession:testcode?si=q_12&x=3#abc").as_deref(),
            Some("https://open.spotify.com/socialsession/testcode?si=q_12&x=3#abc")
        );
    }
    #[test]
    fn accept_jam_only() {
        let url = "https://open.spotify.com/socialsession/1234567890123456789012?si=ab_C-9";
        assert_eq!(
            invitation(&format!("Rejoins mon Jam ! {url}")).as_deref(),
            Some(url)
        );
        assert!(invitation("https://spotify.link/abcd1234").is_some());
        assert_eq!(
            invitation("spotify:socialsession:testcode").unwrap(),
            "https://open.spotify.com/socialsession/testcode"
        );
        for bad in [
            "https://open.spotify.com/track/1234567890123456789012",
            "https://spotify.link.evil.org/session",
            "file:///path",
            "https://open.spotify.com@site.org/socialsession/1234567890",
            "https://open.spotify.com/socialsession/../../other",
            "https://spotify.link/ok\\bad",
            "spotify:home",
        ] {
            assert_eq!(invitation(bad), None);
        }
    }
}
