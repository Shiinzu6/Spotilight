//! First run and account settings.
use crate::langue::tr;
use crate::platform::sys::Graphics::Gdi::DT_CENTER;
use crate::{
    app::{Action, Action::*, App},
    catalog::View,
    icons as g,
    layout::{FOOT, TOP},
    ui::{Canvas, ACCENT, BG, DIM, LINE, TEXT},
};
use std::sync::mpsc::{self, Receiver, TryRecvError};

#[derive(Default)]
pub(crate) struct Guide {
    /// La dernière clé collée n'a pas remplacé l'ancienne.
    pub key_unsaved: bool,
    pub installing: Option<Receiver<bool>>,
    pub engine_error: Option<&'static str>,
    pub login_error: Option<String>,
    pub key_opened: bool,
    pub key: crate::soloist_key::Entry,
    pub dashboard_opened: bool,
    pub copied: bool,
    pub deferred: bool,
    client: Option<String>,
}

impl Guide {
    pub fn reset_login(&mut self) {
        self.client = None;
        self.login_error = None;
        self.copied = false;
        self.dashboard_opened = false;
    }

    fn paste(&mut self, value: Option<&str>) {
        self.client = None;
        let id = value.unwrap_or_default().trim();
        if id.is_empty() {
            self.login_error =
                Some(tr("Presse-papiers vide. Copie le Client ID dans ton appli Web API.").into());
        } else if !crate::account::valid_id(id) {
            self.login_error = Some(
                tr("Client ID attendu · Copie les 32 caractères dans le tableau de bord.").into(),
            );
        } else {
            self.login_error = None;
            self.client = Some(id.to_owned());
        }
    }
}

impl App {
    pub(crate) fn paste_client_id(&mut self, value: Option<&str>) {
        if self.demo {
            self.tell(tr("Quitte l’aperçu pour connecter ton compte."));
        } else if self.web.pending != Some(View::Login) && self.ready() && self.view == View::Login
        {
            self.guide.paste(value);
        }
    }
    pub(crate) fn authorize_library(&mut self) {
        if self.demo || !self.ready() || self.view != View::Login {
            return;
        }
        if self.web.pending.is_some() {
            self.tell(tr("Chargement en cours. Réessaie dans un instant."));
        } else if let Some(id) = self.guide.client.clone() {
            self.guide.login_error = None;
            self.web.login(id);
        }
    }

    pub(crate) fn install_soloist(&mut self) {
        if self.demo || self.engine.is_some() || self.guide.installing.is_some() {
            return;
        }
        self.guide.engine_error = None;
        let (tx, rx) = mpsc::channel();
        self.guide.installing = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(crate::platform::process::install_soloist());
        });
    }

    pub(crate) fn poll_installation(&mut self) -> bool {
        let Some(rx) = &self.guide.installing else {
            return false;
        };
        let success = match rx.try_recv() {
            Err(TryRecvError::Empty) => return false,
            result => result.unwrap_or(false),
        };
        self.guide.installing = None;
        self.installed = crate::engine::binary().is_file();
        if !success || !self.installed {
            self.guide.engine_error = Some(tr(
                "Installation impossible. Vérifie le réseau ou ouvre le guide officiel.",
            ));
        } else if self.configured {
            self.start();
        }
        true
    }
}

struct Sheet {
    x: i32,
    w: i32,
    y: i32,
    row: i32,
}

impl Sheet {
    fn new(c: &mut Canvas, left: i32, step: usize, title: &str, help: &str) -> Self {
        let available = c.h - FOOT - TOP;
        let w = (c.w - left - 48).min(756);
        let x = left + (c.w - 8 - left - w) / 2;
        let compact = available < 490;
        let row = ((available - if compact { 196 } else { 244 }) / 3).clamp(62, 94);
        let header = if compact { 118 } else { 158 };
        let top = TOP + ((available - header - row * 3 - 60) / 2).max(5);
        let y = top + header;
        let pins = [x, x + (w - 144) / 2, x + w - 133];
        for (i, label) in [tr("Lecture"), "Spotify Connect", tr("Bibliothèque")]
            .iter()
            .enumerate()
        {
            let at = pins[i];
            let line = at + [110, 164, 0][i];
            if i < 2 {
                c.fill(
                    line,
                    top + 13,
                    pins[i + 1] - line - 18,
                    1,
                    0,
                    if step > i { ACCENT } else { LINE },
                );
            }
            if step > i {
                c.glyph(at + 13, top + 13, g::TICK, 24, ACCENT);
            } else {
                c.fill(
                    at,
                    top,
                    26,
                    26,
                    13,
                    if step == i { ACCENT } else { 0x292929 },
                );
                c.text(
                    at,
                    top,
                    26,
                    26,
                    &(i + 1).to_string(),
                    13,
                    700,
                    if step == i { BG } else { DIM },
                    DT_CENTER,
                );
            }
            c.text(
                at + 35,
                top - 1,
                if i == 1 { 126 } else { 102 },
                28,
                label,
                14,
                700,
                if step == i { TEXT } else { DIM },
                0,
            );
        }
        let base = top + if compact { 36 } else { 56 };
        let h = if compact { 42 } else { 57 };
        c.text(
            x - 1,
            base,
            w,
            h,
            title,
            if compact { 29 } else { 38 },
            900,
            TEXT,
            0,
        );
        c.text(
            x,
            base + h,
            w,
            24,
            help,
            if w < 670 { 14 } else { 15 },
            400,
            DIM,
            0,
        );
        c.fill(x, y, w, row * 3, 14, 0x1f1f1f);
        Self { x, w, y, row }
    }
    fn line(
        &self,
        c: &mut Canvas,
        i: i32,
        icon: usize,
        title: &str,
        desc: &str,
        button: Option<(&str, Action, bool)>,
    ) {
        let y = self.y + self.row * i;
        let cy = y + self.row / 2;
        if i > 0 {
            c.fill(self.x + 18, y, self.w - 36, 1, 0, LINE);
        }
        let x = self.x + 57;
        let width = self.w - if button.is_some() { 268 } else { 75 };
        c.glyph(
            self.x + 28,
            cy,
            icon,
            21,
            if icon == g::TICK { ACCENT } else { DIM },
        );
        c.text(x, cy - 24, width, 25, title, 16, 700, TEXT, 0);
        c.text(
            x,
            cy + 1,
            width,
            22,
            desc,
            if width < 400 { 13 } else { 14 },
            400,
            DIM,
            0,
        );
        if let Some((s, a, primary)) = button {
            c.button(self.x + self.w - 195, cy - 19, 178, s, a, primary);
        }
    }
    fn foot(&self, c: &mut Canvas, msg: &str, error: bool, action: Option<(&str, Action)>) {
        let y = self.y + 3 * self.row + 12;
        let w = if let Some((s, a)) = action {
            c.button(self.x + self.w - 152, y, 152, s, a, false);
            self.w - 160
        } else {
            self.w
        };
        c.text(
            self.x,
            y,
            w,
            38,
            msg,
            if w < 500 { 13 } else { 14 },
            500,
            if error { 0xffbe9c } else { DIM },
            0,
        );
    }
}

impl Canvas {
    // Hide unrelated navigation until the playback device can actually be used.
    pub(crate) fn welcome(&mut self, a: &App) {
        self.fill(
            0,
            0,
            self.w,
            self.h,
            0,
            if crate::glass::enabled() {
                0x010101
            } else {
                BG
            },
        );
        self.fill(8, TOP, self.w - 16, self.h - TOP - 8, 14, crate::ui::CARD);
        crate::platform::icon::draw(
            self.dc,
            self.px(crate::ui::LEAD + 24),
            self.px(16),
            self.px(30),
        );
        self.text(
            crate::ui::LEAD + 64,
            10,
            200,
            42,
            "Spotilight",
            21,
            800,
            TEXT,
            0,
        );
        if a.engine.is_none() && a.guide.installing.is_none() {
            self.button(
                self.w - crate::ui::TRAIL - 186,
                12,
                152,
                tr("Aperçu sans son"),
                Demo,
                false,
            );
        }
        self.setup(a, 8);
        if a.notice.is_empty() {
            self.text(
                28,
                self.h - 80,
                self.w - 56,
                42,
                tr("Spotify Premium requis   ·   Utilise le même compte à chaque étape"),
                14,
                400,
                DIM,
                DT_CENTER,
            );
        }
    }

    pub(crate) fn setup(&mut self, a: &App, left: i32) {
        let guide = &a.guide;
        let err = guide.engine_error;
        if !a.prefs {
            if let Some(e) = &a.engine {
                {
                    let s = Sheet::new(
                        self,
                        left,
                        1,
                        if e.connected {
                            tr("Choisis Spotilight dans Spotify")
                        } else {
                            tr("Démarrage de Soloist…")
                        },
                        tr("Cette association se fait une seule fois avec Spotify Connect."),
                    );
                    s.line(
                        self,
                        0,
                        g::SPOTIFY,
                        tr("Ouvre Spotify"),
                        tr("De préférence sur ton téléphone, même Wi-Fi et même compte."),
                        Some((
                            tr("Ouvrir Spotify"),
                            OpenDesktop,
                            e.connected && e.advice.is_none(),
                        )),
                    );
                    s.line(
                        self,
                        1,
                        g::DEVICES,
                        tr("Ouvre la liste des appareils"),
                        tr("Lance un titre, puis clique sur l’icône des appareils dans le lecteur."),
                        None,
                    );
                    s.line(
                        self,
                        2,
                        g::PC,
                        tr("Sélectionne « Spotilight »"),
                        crate::os!(
                            tr("L’écran suivant apparaîtra dès que Spotify aura associé ce PC."),
                            tr("L’écran suivant apparaîtra dès que Spotify aura associé ce Mac.")
                        ),
                        None,
                    );
                    s.foot(
                        self,
                        if let Some(advice) = e.advice {
                            advice.text
                        } else if e.connected {
                            tr("En attente de l’association dans Spotify…")
                        } else {
                            crate::os!(
                                tr("Connexion au moteur audio de ce PC…"),
                                tr("Connexion au moteur audio de ce Mac…")
                            )
                        },
                        e.advice.is_some(),
                        Some(if e.advice.is_some_and(|a| a.key) {
                            (tr("Changer la clé"), Setup)
                        } else {
                            (tr("Configuration"), Settings)
                        }),
                    );
                }
                return;
            }
        }
        let back = a.prefs.then_some((tr("Retour"), Back));
        if !a.installed || guide.installing.is_some() {
            let busy = guide.installing.is_some();
            let s = Sheet::new(
                self,
                left,
                0,
                tr("Bienvenue dans Spotilight"),
                crate::os!(
                    tr("Avec Spotify Premium, écoute ta musique sur ce PC en trois étapes."),
                    tr("Avec Spotify Premium, écoute ta musique sur ce Mac en trois étapes.")
                ),
            );
            s.line(
                self,
                0,
                g::DOWNLOAD,
                if busy {
                    tr("Installation de Soloist…")
                } else {
                    tr("Installer Spotify Soloist")
                },
                tr("Moteur audio officiel · Signature vérifiée."),
                (!busy).then_some((tr("Installer Soloist"), InstallSoloist, true)),
            );
            s.line(
                self,
                1,
                g::LINK,
                tr("Activer la lecture avec ta clé Soloist"),
                tr("Tu généreras ta clé personnelle avec ton compte Spotify Premium."),
                None,
            );
            s.line(
                self,
                2,
                g::LIBRARY,
                tr("Ajouter ta bibliothèque si tu le souhaites"),
                tr("Tes likes et playlists utilisent un autre identifiant, le Client ID."),
                None,
            );
            s.foot(
                self,
                err.unwrap_or(crate::os!(
                    tr("Le moteur sera installé dans ton profil Windows."),
                    tr("Le moteur sera installé dans ton dossier personnel.")
                )),
                err.is_some(),
                Some((tr("Guide officiel"), Download)),
            );
            return;
        }
        let saved = a.configured;
        let s = Sheet::new(
            self,
            left,
            0,
            if saved {
                crate::os!(tr("Lecture sur ce PC"), tr("Lecture sur ce Mac"))
            } else {
                crate::os!(
                    tr("Active la lecture sur ce PC"),
                    tr("Active la lecture sur ce Mac")
                )
            },
            if saved {
                tr("La clé Soloist permet à Spotilight de lire ta musique sur cet ordinateur.")
            } else {
                tr("La clé Soloist active le son. Tu pourras connecter tes playlists ensuite.")
            },
        );
        s.line(
            self,
            0,
            g::SPOTIFY,
            if saved {
                tr("Clé personnelle Soloist")
            } else {
                tr("Génère ta clé Soloist")
            },
            tr("Connecte-toi avec ton compte Spotify Premium."),
            Some((
                tr("Obtenir ma clé"),
                KeyPage,
                !saved && !guide.key_opened && guide.key.key.is_none(),
            )),
        );
        let entry = &guide.key;
        if entry.saving.is_some() {
            s.line(
                self,
                1,
                g::LINK,
                tr("Enregistrement de ta clé…"),
                tr("Soloist la garde sur cet ordinateur."),
                None,
            );
        } else if let Some((key, shape)) = entry.key.as_ref().filter(|_| a.key_entry()) {
            let good = shape.warning().is_none();
            s.line(
                self,
                1,
                g::LINK,
                key,
                crate::os!(
                    tr("Vérifie ta clé avant de l’enregistrer. Ctrl + V pour la remplacer."),
                    tr("Vérifie ta clé avant de l’enregistrer. ⌘ V pour la remplacer.")
                ),
                Some((
                    if good {
                        tr("Enregistrer ma clé")
                    } else {
                        tr("Garder quand même")
                    },
                    SaveKey,
                    good,
                )),
            );
        } else if a.key_entry() {
            s.line(
                self,
                1,
                g::LINK,
                tr("Colle ta clé Soloist"),
                tr("Elle commence par spak_. Ce n’est pas le Client ID."),
                Some((
                    tr("Coller ma clé"),
                    PasteKey,
                    guide.key_opened || entry.error.is_some(),
                )),
            );
        } else if guide.key_unsaved {
            s.line(
                self,
                1,
                g::LINK,
                tr("Ta dernière clé n’a pas été enregistrée"),
                tr("Soloist garde l’ancienne. Colle la nouvelle encore une fois."),
                Some((tr("Changer la clé"), Setup, true)),
            );
        } else {
            s.line(
                self,
                1,
                g::TICK,
                tr("Clé Soloist enregistrée"),
                tr("Changer de clé interrompt la lecture."),
                Some((tr("Changer la clé"), Setup, false)),
            );
        }
        s.line(
            self,
            2,
            g::DEVICES,
            if a.ready() {
                tr("Appareil associé")
            } else {
                crate::os!(
                    tr("Associe ce PC dans Spotify Connect"),
                    tr("Associe ce Mac dans Spotify Connect")
                )
            },
            if saved {
                tr("La session est réutilisée au démarrage.")
            } else {
                tr("Après la saisie, choisis Spotilight dans Spotify.")
            },
            if saved {
                Some((tr("Relancer Soloist"), Start, !a.ready() && !a.key_entry()))
            } else {
                None
            },
        );
        let warning = entry
            .error
            .or(entry.key.as_ref().and_then(|(_, shape)| shape.warning()));
        if let Some(warning) = warning {
            let again = entry
                .key
                .is_some()
                .then_some((tr("Coller ma clé"), PasteKey));
            s.foot(self, warning, true, again.or(back));
        } else if saved && err.is_some() && a.engine.is_none() && !a.key_entry() {
            s.foot(
                self,
                err.unwrap_or_default(),
                true,
                Some((tr("Mettre à jour"), InstallSoloist)),
            );
        } else if !saved && back.is_none() {
            s.foot(
                self,
                err.unwrap_or(tr("Spotilight donne ta clé à Soloist et ne la garde pas.")),
                err.is_some(),
                Some((tr("Clé déjà saisie"), Start)),
            );
        } else {
            s.foot(
                self,
                err.unwrap_or(tr("Garde ta clé personnelle privée.")),
                err.is_some(),
                back,
            );
        }
    }

    pub(crate) fn login(&mut self, a: &App, left: i32) {
        let guide = &a.guide;
        let pending = a.web.pending == Some(View::Login);
        let error = guide.login_error.as_deref();
        if pending {
            let waiting = a.web.authorizing();
            let s = Sheet::new(
                self,
                left,
                2,
                if waiting {
                    tr("Autorise l’accès dans ton navigateur")
                } else {
                    tr("Mise à jour de la connexion…")
                },
                crate::os!(
                    tr("La lecture sur ce PC reste disponible."),
                    tr("La lecture sur ce Mac reste disponible.")
                ),
            );
            s.line(
                self,
                0,
                g::TICK,
                tr("Soloist est prêt"),
                tr("Ton appareil est associé à Spotify."),
                None,
            );
            s.line(
                self,
                1,
                g::PERSON,
                tr("Vérifie ton compte Spotify"),
                tr("Autorise l’accès à tes likes, à tes playlists et au contrôle de la lecture."),
                None,
            );
            s.line(
                self,
                2,
                g::LIBRARY,
                tr("Reviens dans Spotilight"),
                tr("Ta bibliothèque s’ouvrira automatiquement après confirmation."),
                None,
            );
            s.foot(
                self,
                tr("Tu peux fermer l’onglet après autorisation."),
                false,
                waiting.then_some((tr("Annuler"), CancelLogin)),
            );
            return;
        }
        if a.web.connected && !a.demo {
            let s = Sheet::new(
                self,
                left,
                3,
                tr("Bibliothèque connectée"),
                crate::os!(
                    tr("La lecture et la bibliothèque sont configurées sur ce PC."),
                    tr("La lecture et la bibliothèque sont configurées sur ce Mac.")
                ),
            );
            s.line(
                self,
                0,
                g::TICK,
                tr("Lecture avec Soloist"),
                tr("Ton appareil est associé à Spotify."),
                Some((
                    tr("Gérer la clé"),
                    Adjust(crate::preferences::Setting::Setup),
                    false,
                )),
            );
            s.line(
                self,
                1,
                g::TICK,
                tr("Bibliothèque Spotify"),
                tr("Recherche, titres likés et playlists."),
                Some((tr("Voir mes likes"), Go(View::Likes), true)),
            );
            s.line(
                self,
                2,
                g::PERSON,
                tr("Renouveler les autorisations"),
                crate::os!(
                    tr("Réutilise le Client ID enregistré sur ce PC."),
                    tr("Réutilise le Client ID enregistré sur ce Mac.")
                ),
                Some((tr("Reconnecter"), Reconnect, false)),
            );
            s.foot(
                self,
                error.unwrap_or(tr("La déconnexion conserve la clé Soloist.")),
                error.is_some(),
                Some((tr("Déconnecter"), SignOut)),
            );
            return;
        }
        let s = Sheet::new(
            self,
            left,
            2,
            tr("Connecte ta bibliothèque"),
            tr("Lecture prête · Ajoute tes likes, tes playlists et la recherche avec le Client ID."),
        );
        s.line(
            self,
            0,
            g::OPEN,
            tr("Crée une appli Web API"),
            tr("Choisis Create app ou ouvre une appli existante."),
            Some((
                tr("Tableau de bord"),
                Dashboard,
                !guide.dashboard_opened
                    && !guide.copied
                    && guide.client.is_none()
                    && error.is_none(),
            )),
        );
        s.line(
            self,
            1,
            if guide.copied { g::TICK } else { g::DUPE },
            tr("Ajoute ce lien à Redirect URIs et enregistre"),
            crate::account::REDIRECT,
            Some((
                if guide.copied {
                    tr("Copier à nouveau")
                } else {
                    tr("Copier l’URI")
                },
                CopyRedirect,
                guide.dashboard_opened
                    && !guide.copied
                    && guide.client.is_none()
                    && error.is_none(),
            )),
        );
        if let Some(id) = &guide.client {
            let title = format!("Client ID  ••••  {}", &id[28..]);
            s.line(
                self,
                2,
                g::LINK,
                &title,
                crate::os!(
                    tr("Ctrl + V pour remplacer cet identifiant."),
                    tr("⌘ V pour remplacer cet identifiant.")
                ),
                Some((tr("Autoriser Spotify"), Authorize, true)),
            );
        } else {
            s.line(
                self,
                2,
                g::LINK,
                tr("Dans ton appli, copie le Client ID"),
                tr("Garde le Client Secret et ta clé Soloist privés."),
                Some((
                    tr("Coller le Client ID"),
                    SignIn,
                    guide.copied || error.is_some(),
                )),
            );
        }
        let local = if a.web.local_likes() {
            Go(View::Likes)
        } else {
            Adjust(crate::preferences::Setting::DesktopLikes)
        };
        let y = s.y + 3 * s.row + 12;
        if let Some(msg) = error {
            s.foot(self, msg, true, Some((tr("Plus tard"), Later)));
        } else {
            self.button(s.x, y, 180, tr("Titres likés en local"), local, false);
            self.button(s.x + s.w - 128, y, 128, tr("Plus tard"), Later, false);
            if s.w >= 660 {
                self.text(
                    s.x + 191,
                    y,
                    s.w - 330,
                    38,
                    tr("Tu peux reprendre depuis ton profil"),
                    13,
                    400,
                    DIM,
                    DT_CENTER,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn client_id_requires_confirmation_without_opening_a_browser() {
        let mut guide = Guide::default();
        for bad in [
            None,
            Some("  "),
            Some("http://127.0.0.1:8898/callback"),
            Some("not-a-client-id"),
        ] {
            guide.paste(bad);
            assert!(guide.client.is_none() && guide.login_error.is_some());
            assert!(!guide
                .login_error
                .as_ref()
                .unwrap()
                .contains("not-a-client-id"));
        }
        let id = "0123456789abcdef0123456789abcdef";
        guide.paste(Some(&format!(" {id}\n")));
        assert_eq!(guide.client.as_deref(), Some(id));
        assert!(guide.login_error.is_none());
        guide.reset_login();
        assert!(guide.client.is_none());
    }
    #[test]
    fn postponing_the_library_keeps_playback_available() {
        let mut a = App::new(false);
        a.web.connected = false;
        a.guide.paste(Some("0123456789abcdef0123456789abcdef"));
        a.act(Later, 0, None);
        assert!(a.guide.deferred);
        assert_eq!(a.view, View::Queue);
        assert!(a.guide.client.is_none());
        assert!(a.web.pending.is_none());
        a.act(Go(View::Login), 0, None);
        assert_eq!(a.view, View::Login);
    }
    #[test]
    fn first_run_and_library_actions_fit() {
        let mut a = App::new(false);
        a.web.connected = false;
        a.web.lists = Default::default();
        a.web.desktop_owner = None;
        a.configured = false;
        a.expanded = true;
        let dir = std::env::var_os("SILLAGE_GUIDE_SNAPSHOTS").map(std::path::PathBuf::from);
        for (w, h) in [(850, 570), (1280, 800)] {
            let frame = crate::render::Surface::new(w, h, |pixels| pixels.fill(0)).unwrap();
            let mut c = Canvas {
                dc: frame.dc,
                w,
                h,
                scale: 1.,
                hits: vec![],
                hover: None,
            };
            for (name, expected) in [
                ("install", InstallSoloist),
                ("setup", PasteKey),
                ("unsaved", Setup),
                ("login", SignIn),
                ("ready", Authorize),
                ("error", SignIn),
                ("connected", Reconnect),
            ] {
                a.installed = name != "install";
                a.configured = name == "unsaved";
                a.guide.key_unsaved = a.configured;
                a.prefs = a.configured;
                a.guide.reset_login();
                a.web.connected = name == "connected";
                a.web.pending = None;
                if name == "ready" {
                    a.guide.paste(Some("0123456789abcdef0123456789abcdef"));
                }
                if name == "error" {
                    a.guide.paste(None);
                }
                c.hits.clear();
                a.fit(w, h);
                if matches!(name, "setup" | "unsaved" | "install") {
                    c.draw(&a);
                    assert!(!c
                        .hits
                        .iter()
                        .any(|b| b.action == SignIn || b.action == Dashboard));
                } else {
                    let p = crate::layout::Panes::at(&a, w, h);
                    c.shell(&a, p.left);
                    c.fill(
                        p.left,
                        TOP,
                        p.end - p.left,
                        p.bottom - TOP,
                        8,
                        crate::ui::CARD,
                    );
                    c.login(&a, p.left);
                    c.footer(&a);
                }
                assert!(c.hits.iter().any(|b| b.action == expected), "{name}");
                for hit in c.hits.iter().filter(|hit| {
                    matches!(
                        hit.action,
                        InstallSoloist
                            | Download
                            | KeyPage
                            | Setup
                            | PasteKey
                            | SaveKey
                            | Start
                            | Dashboard
                            | CopyRedirect
                            | SignIn
                            | Authorize
                            | Reconnect
                            | SignOut
                            | Later
                    )
                }) {
                    assert!(
                        hit.rect.top >= TOP
                            && hit.rect.bottom <= h - FOOT
                            && hit.rect.right <= w - 8,
                        "{name} {:?}",
                        hit.action
                    );
                }
                if let Some(ref dir) = dir {
                    let bytes = unsafe {
                        std::slice::from_raw_parts(frame.bits.cast::<u8>(), (w * h * 4) as usize)
                    };
                    let mut data = vec![0u8; 54];
                    data[..2].copy_from_slice(b"BM");
                    for (at, value) in [
                        (2, bytes.len() as i32 + 54),
                        (10, 54),
                        (14, 40),
                        (18, w),
                        (22, -h),
                        (26, 1 + 32 * 65536),
                    ] {
                        data[at..at + 4].copy_from_slice(&value.to_le_bytes());
                    }
                    data.extend_from_slice(bytes);
                    std::fs::write(dir.join(format!("{name}-{w}.bmp")), data).unwrap();
                }
            }
        }
    }
}
