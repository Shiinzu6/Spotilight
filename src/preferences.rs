use crate::langue::{a_traduire, tr};
use crate::platform::sys::Graphics::Gdi::{DT_CENTER, DT_RIGHT};
use crate::{
    app::{Action, App},
    catalog::View,
    icons as g, jam,
    layout::TOP,
    ui::{Canvas, ACCENT, DIM, HOVER, TEXT},
    update::Status,
};
use serde_json::Value;

pub const INITIAL_INTENSITY: u64 = 60;
const INITIAL_OPACITY: u64 = if cfg!(target_os = "macos") { 40 } else { 48 };
/// Liquid Glass quand le système sait le dessiner, sinon Diffus.
fn initial_blur() -> u8 {
    u8::from(glass_styles())
}
const INITIAL_PASTEL: u32 = 0xb9a7ef;

fn pastel_rgb(value: u64) -> Option<u32> {
    let [alpha, r, g, b] = u32::try_from(value).ok()?.to_be_bytes();
    (alpha == 0 && r.min(g).min(b) >= 110 && u32::from(r) + u32::from(g) + u32::from(b) >= 460)
        .then_some(value as u32)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    Glass,
    Classic,
    TogglePastel,
    FollowCover,
    Waves,
    Intensity(u64),
    Blur(u8),
    Tint(u8),
    GlassReset,
    Pastel(u32),
    Zoom(i32),
    ZoomStep(i32),
    Font(i32),
    Language(i32),
    Audio(usize, i32),
    DesktopLikes,
    Memory,
    Updates,
    Notify,
    Now,
    Compact,
    Density,
    Art,
    Account,
    Support,
    Sound,
    Quality,
    Restart,
    Setup,
    Reset,
}
pub struct Options {
    pub waves: u8,
    pub glass: bool,
    pub pastel: Option<u32>,
    pub pastel_color: u32,
    pub pastel_intensity: u64,
    pub follow_cover: bool,
    pub glass_unavailable: bool,
    pub opacity: u64,
    /// Style du verre et part de pastel dans le voile, sur Mac.
    pub blur: u8,
    pub tint: u8,
    pub zoom: i32,
    pub font: u8,
    pub language: crate::langue::Choix,
    pub memory: bool,
    /// Vérifier les mises à jour au démarrage puis toutes les heures.
    pub updates: bool,
    pub notify: bool,
    pub show_now: bool,
    pub quality_request: Option<std::sync::mpsc::Receiver<&'static str>>,
    changed: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            waves: crate::ripple::LIVE,
            glass: true,
            pastel: None,
            pastel_color: INITIAL_PASTEL,
            pastel_intensity: INITIAL_INTENSITY,
            follow_cover: false,
            glass_unavailable: false,
            opacity: INITIAL_OPACITY,
            blur: initial_blur(),
            tint: 0,
            zoom: 100,
            font: 0,
            language: None,
            memory: true,
            updates: true,
            notify: false,
            show_now: false,
            quality_request: None,
            changed: false,
        }
    }
}
impl Options {
    pub fn restore(&mut self, v: &Value) {
        // Versions antérieures : 0 = sans ondes, 1..=7 = style actif.
        self.waves = if v["waves"].as_u64() == Some(0) {
            0
        } else {
            crate::ripple::LIVE
        };
        self.pastel = v["pastel"].as_u64().and_then(pastel_rgb);
        self.pastel_color = self
            .pastel
            .or_else(|| v["pastel_color"].as_u64().and_then(pastel_rgb))
            .unwrap_or(INITIAL_PASTEL);
        self.glass = v["glass"].as_bool().unwrap_or(self.pastel.is_none());
        self.follow_cover = v["follow_cover"].as_bool().unwrap_or(false);
        self.pastel_intensity = v["pastel_intensity"]
            .as_i64()
            .map_or(INITIAL_INTENSITY, |n| {
                nearest_intensity(n.clamp(0, 100) as u64)
            });
        self.opacity = v["opacity"]
            .as_i64()
            .unwrap_or(INITIAL_OPACITY as i64)
            .clamp(20, 90) as u64;
        self.blur = v["blur"]
            .as_u64()
            .filter(|&n| n < 3)
            .map_or_else(initial_blur, |n| n as u8);
        self.tint = v["tint"].as_u64().filter(|&n| n < 3).unwrap_or(0) as u8;
        self.zoom = v["zoom"].as_i64().unwrap_or(100).clamp(70, 130) as i32;
        self.font = crate::fonts::saved(v["font"].as_u64());
        self.language = crate::langue::choix(v["language"].as_str());
        self.memory = v["memory"].as_bool().unwrap_or(true);
        self.updates = v["updates"].as_bool().unwrap_or(true);
        self.notify = v["notify"].as_bool().unwrap_or(false);
        self.show_now = v["show_now"].as_bool().unwrap_or(false);
    }
}
impl Options {
    fn reset_glass(&mut self) {
        (self.opacity, self.blur, self.tint) = (INITIAL_OPACITY, initial_blur(), 0);
    }
    fn glass_is_default(&self) -> bool {
        (self.opacity, self.blur, self.tint) == (INITIAL_OPACITY, initial_blur(), 0)
    }
}
/// Le choix du style demande Liquid Glass, donc macOS 26.
fn glass_styles() -> bool {
    #[cfg(target_os = "macos")]
    return crate::platform::window::liquid();
    #[cfg(not(target_os = "macos"))]
    false
}
impl App {
    /// Applique le choix de langue, y compris aux messages déjà affichés.
    pub(crate) fn apply_language(&mut self) {
        crate::langue::choisir(self.options.language);
        for message in [
            &mut self.notice,
            &mut self.jam_info,
            &mut self.web.message,
            &mut self.connect.error,
            &mut self.online.error,
            &mut self.online.detail_error,
        ]
        .into_iter()
        .chain(&mut self.guide.login_error)
        .chain(match &mut self.updater.status {
            Status::Failed(message) => Some(message),
            _ => None,
        }) {
            if let Some(texte) = crate::langue::relire(message) {
                *message = texte.into();
            }
        }
        if let Some(message) = &mut self.guide.engine_error {
            *message = crate::langue::relire(message).unwrap_or(message);
        }
        crate::platform::langue::relire_menus();
    }
    /// Vérification, téléchargement ou installation en cours : un clic attend.
    pub fn updating(&self) -> bool {
        use Status::*;
        matches!(self.updater.status, Checking | Downloading(_) | Installing)
    }
    /// Texte du bouton de mise à jour, dans l'en-tête et les préférences.
    pub fn update_label(&self) -> String {
        match &self.updater.status {
            _ if !self.updater.offered() => tr("Vérifier").into(),
            Status::Downloading(n) => trf!("{n} %", n = n),
            Status::Installing => tr("Installation…").into(),
            Status::Failed(_) => tr("Réessayer").into(),
            _ => tr("Mettre à jour").into(),
        }
    }
    fn update_state(&self) -> String {
        match &self.updater.status {
            Status::Checking => tr("Vérification…").into(),
            Status::Failed(message) => message.clone(),
            _ if self.updater.offered() => {
                trf!("Version {v} disponible", v = self.updater.version)
            }
            Status::Latest => tr("À jour").into(),
            _ => tr("Pas encore vérifiée").into(),
        }
    }
    pub fn apply_option(&mut self, s: Setting) {
        use Setting::*;
        match s {
            Glass if self.options.glass_unavailable => {
                self.tell(crate::os!(
                    tr("Le flou Windows est indisponible sur cette session."),
                    tr("Le flou de macOS est indisponible sur cette session.")
                ));
                return;
            }
            Glass | Classic => {
                self.options.glass = s == Glass;
            }
            Waves => {
                self.options.waves = if self.options.waves == 0 {
                    crate::ripple::LIVE
                } else {
                    0
                };
                crate::ripple::preview(self.options.waves);
            }
            FollowCover => self.options.follow_cover = !self.options.follow_cover,
            Intensity(n) => self.options.pastel_intensity = nearest_intensity(n),
            Blur(n) => self.options.blur = n.min(2),
            Tint(n) => self.options.tint = n.min(2),
            GlassReset => self.options.reset_glass(),
            TogglePastel => {
                self.options.pastel = self
                    .options
                    .pastel
                    .is_none()
                    .then_some(self.options.pastel_color);
            }
            Pastel(rgb) => {
                let color = pastel_rgb(rgb.into()).unwrap_or(INITIAL_PASTEL);
                self.options.pastel = Some(color);
                self.options.pastel_color = color;
            }
            Zoom(n) => self.options.zoom = n.clamp(70, 130),
            ZoomStep(n) => self.options.zoom = (self.options.zoom + n).clamp(70, 130),
            Font(delta) => self.options.font = crate::fonts::step(self.options.font, delta),
            Language(delta) => {
                self.options.language = crate::langue::voisin(self.options.language, delta);
                self.apply_language();
            }
            DesktopLikes => {
                if self.demo {
                    self.tell(tr(
                        "Quitte l’aperçu pour lire les titres de Spotify Desktop.",
                    ));
                    return;
                }
                if let Err(msg) = self.web.switch_source() {
                    self.tell(&msg);
                    return;
                }
                self.invalidate_like_checks();
                if self.web.connected {
                    self.tell(if self.web.fallback_enabled {
                        tr("Secours local activé en cas de limite Spotify.")
                    } else {
                        tr("Secours local désactivé.")
                    });
                } else if self.web.local_likes() {
                    self.tell(tr("Lecture des titres likés depuis Spotify Desktop…"));
                    if self.view == View::Login {
                        self.go(View::Likes);
                    }
                } else {
                    self.go(View::Login);
                }
            }
            Memory => self.options.memory = !self.options.memory,
            Updates => self.options.updates = !self.options.updates,
            Notify => self.options.notify = !self.options.notify,
            Now => self.options.show_now = !self.options.show_now,
            Compact => {
                self.list_mode = !self.list_mode;
                self.rail.jump(0);
            }
            Density => self.dense = !self.dense,
            Art => self.immersive = !self.immersive,
            Audio(i, d) => {
                self.audio.change(i, d);
                if !self.demo && self.audio.save().is_err() {
                    self.audio = crate::audio::Audio::load();
                    self.tell(tr("Impossible d’enregistrer les réglages audio."));
                } else {
                    self.options.changed = true;
                }
                return;
            }
            Setup => {
                self.prefs = true;
                self.installed = crate::engine::binary().is_file();
                return;
            }
            Restart => {
                if self.demo {
                    self.tell(tr("Le moteur reste arrêté dans l’aperçu."));
                    return;
                }
                self.options.changed = false;
                self.start();
                return;
            }
            Quality => {
                if self.options.quality_request.is_none() {
                    self.options.quality_request = Some(jam::audio_preferences());
                }
                return;
            }
            Account | Support | Sound => {
                if !jam::open(match s {
                    Account => "https://www.spotify.com/account/",
                    Support => tr("https://support.spotify.com/fr/"),
                    _ => "ms-settings:sound",
                }) {
                    self.tell(tr("Impossible d’ouvrir les paramètres."));
                }
                return;
            }
            Reset => {
                self.options.waves = crate::ripple::LIVE;
                self.options.glass = true;
                self.options.pastel = None;
                self.options.pastel_color = INITIAL_PASTEL;
                self.options.pastel_intensity = INITIAL_INTENSITY;
                self.options.follow_cover = false;
                self.options.reset_glass();
                self.options.zoom = 100;
                self.options.font = 0;
                self.options.memory = true;
                self.list_mode = false;
                self.dense = false;
                self.immersive = true;
                self.left_width = 420;
                self.right_width = 420;
                self.expanded = true;
                self.panel = true;
            }
        }
        self.sync_pastel();
        if !cfg!(test) {
            self.save_layout();
        }
    }
}
const BLURS: [(&str, u8); 3] = [
    (a_traduire("Diffus"), 0),
    (a_traduire("Liquid Glass"), 1),
    (a_traduire("Transparent"), 2),
];
const TINTS: [(&str, u8); 3] = [
    (a_traduire("Neutre"), 0),
    (a_traduire("Légère"), 1),
    (a_traduire("Marquée"), 2),
];
const ROW: i32 = 72;
const HEAD: i32 = 62;
const LEVELS: [(&str, u64); 4] = [
    (a_traduire("Léger"), 30),
    (a_traduire("Doux"), 60),
    (a_traduire("Marqué"), 80),
    (a_traduire("Intense"), 100),
];
fn nearest_intensity(n: u64) -> u64 {
    LEVELS
        .iter()
        .map(|&(_, v)| v)
        .min_by_key(|v| v.abs_diff(n))
        .unwrap_or(INITIAL_INTENSITY)
}
fn theme_height(a: &App) -> i32 {
    let glass = a.options.glass && !a.options.glass_unavailable;
    let styles = if glass && glass_styles() { 82 } else { 0 };
    let tint = if glass && cfg!(target_os = "macos") {
        76
    } else {
        0
    };
    let base = 132 + if glass { 52 } else { 0 } + styles;
    if a.options.pastel.is_none() {
        return base;
    }
    base + 46 + if glass { 76 } else { 0 } + tint + if a.options.follow_cover { 0 } else { 144 }
}
pub fn bottom(a: &App) -> i32 {
    TOP + 84 + theme_height(a) + HEAD * 6 + ROW * 25 + 118 + 44
}

fn api_status(burst: u64, quota: u64) -> String {
    let clock = |s: u64| format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60);
    match (burst, quota) {
        (0, 0) => tr("Appels envoyés depuis le démarrage de Spotilight.").into(),
        (0, q) => trf!(
            "Quota atteint · nouvel essai possible dans {delai}",
            delai = clock(q)
        ),
        (b, _) => trf!(
            "Limite générale · nouvel essai possible dans {delai}",
            delai = clock(b)
        ),
    }
}

// Le curseur parcourt 0..100. L'opacité enregistrée est une valeur de 20 à 90.
fn opacity_slider(opacity: u64, preview: Option<(Action, u64)>) -> (u64, u64) {
    if let Some((Action::Opacity, position)) = preview {
        let position = position.min(100);
        return (position, 20 + position * 70 / 100);
    }
    let opacity = opacity.clamp(20, 90);
    (((opacity - 20) * 100).div_ceil(70), opacity)
}

const SWATCHES: [(&str, u32); 8] = [
    (a_traduire("Corail"), 0xff9f9e),
    (a_traduire("Pêche"), 0xffc19b),
    (a_traduire("Vanille"), 0xf6e69e),
    (a_traduire("Pistache"), 0xc3e6a1),
    (a_traduire("Menthe"), 0x98e5cc),
    (a_traduire("Ciel"), 0x9ecffa),
    (a_traduire("Lavande"), INITIAL_PASTEL),
    (a_traduire("Pivoine"), 0xefabd5),
];

pub fn pastel_name(rgb: u32) -> &'static str {
    SWATCHES
        .iter()
        .find(|(_, color)| *color == rgb)
        .map_or_else(|| tr("Pastel personnalisé"), |(name, _)| tr(name))
}

// Each preset is a stop on the same continuous colour ramp as the slider.
pub fn pastel_at(position: u64) -> u32 {
    let p = position.min(360) as usize;
    let i = (p / 45).min(SWATCHES.len() - 1);
    let t = (p - i * 45) as u32;
    let a = SWATCHES[i].1;
    // Keep the rightmost hue distinct so the handle stays put after release.
    let b = SWATCHES.get(i + 1).map_or(0xff9fa6, |&(_, rgb)| rgb);
    let channel =
        |shift: u32| (((a >> shift) & 255) * (45 - t) + ((b >> shift) & 255) * t + 22) / 45;
    (channel(16) << 16) | (channel(8) << 8) | channel(0)
}

pub fn preview_pastel(a: &App) -> Option<u32> {
    match a.preview_slider {
        Some((Action::PastelHue, p)) => Some(pastel_at(p)),
        _ if a.options.follow_cover && a.options.pastel.is_some() => {
            a.cover_color.current.or(a.options.pastel)
        }
        _ => a.options.pastel,
    }
}

impl Canvas {
    fn pastel_picker(&mut self, a: &App, x: i32, y: i32, w: i32, color: u32) {
        let left = x + 20;
        let width = w - 40;
        self.text(
            left,
            y + 4,
            width - 84,
            32,
            pastel_name(color),
            15,
            600,
            TEXT,
            0,
        );
        self.text(
            left + width - 84,
            y + 4,
            84,
            32,
            &format!("#{color:06X}"),
            14,
            500,
            DIM,
            DT_RIGHT,
        );
        for (i, &(_, rgb)) in SWATCHES.iter().enumerate() {
            let action = Action::Adjust(Setting::Pastel(rgb));
            let start = left + i as i32 * width / 8;
            let bw = width / 8 - 6;
            if color == rgb || self.hover == Some(action) {
                self.fill(
                    start - 2,
                    y + 40,
                    bw + 4,
                    36,
                    11,
                    if color == rgb { TEXT } else { DIM },
                );
                self.fill(start, y + 42, bw, 32, 9, 0x202020);
            }
            self.swatch(start + 2, y + 44, bw - 4, 28, 7, rgb);
            self.zone(start - 2, y + 38, bw + 4, 40, action);
        }
        let cy = y + 112;
        let start = left + 10;
        let span = width - 20;
        self.swatch(start - 5, cy - 5, span + 10, 10, 5, SWATCHES[0].1);
        // A single cached DIB avoids hundreds of GDI calls on every scroll frame.
        thread_local! {
            static HUES:Option<crate::render::Surface>=crate::render::Surface::new(361,1,|pixels|{
                for (i,pixel) in pixels.iter_mut().enumerate(){*pixel=0xff000000|pastel_at(i as u64);}
            });
        }
        HUES.with(|ramp| {
            if let Some(strip) = ramp {
                strip.place(self.dc, self.rect(start, cy - 5, span, 10));
            }
        });
        let pos = match a.preview_slider {
            Some((Action::PastelHue, p)) => p.min(360),
            _ => (0..=360).find(|&p| pastel_at(p) == color).unwrap_or(0),
        };
        let cx = start + (span * pos as i32 + 180) / 360;
        self.swatch(cx - 11, cy - 11, 22, 22, 11, 0x151515);
        self.swatch(cx - 9, cy - 9, 18, 18, 9, TEXT);
        self.swatch(cx - 6, cy - 6, 12, 12, 6, color);
        self.zone(start, cy - 18, span + 1, 36, Action::PastelHue);
    }

    /// Titre et rangée de pastilles à choix unique, sur 63 de haut.
    fn choices(&mut self, x: i32, y: i32, w: i32, title: &str, items: &[(&str, Setting, bool)]) {
        self.text(x, y, w, 26, title, 14, 600, DIM, 0);
        let n = items.len() as i32;
        for (i, &(label, setting, active)) in items.iter().enumerate() {
            let i = i as i32;
            let bx = x + (w + 6) * i / n;
            let width = (w + 6) * (i + 1) / n - (w + 6) * i / n - 6;
            let action = Action::Adjust(setting);
            let back = if active {
                ACCENT
            } else if self.hover == Some(action) {
                0x444444
            } else {
                0x282828
            };
            self.fill(bx, y + 31, width, 32, 16, back);
            let ink = if active { 0x151515 } else { TEXT };
            self.text(bx, y + 31, width, 32, label, 13, 600, ink, DT_CENTER);
            self.zone(bx, y + 31, width, 32, action);
        }
    }

    fn theme_preferences(&mut self, a: &App, x: i32, y: i32, w: i32) {
        let right = x + w - 20;
        let on = a.options.glass && !a.options.glass_unavailable;
        let color = preview_pastel(a);
        self.fill(x, y, w, theme_height(a) - 12, 10, 0x202020);
        let bw = ((w - 120) / 2).clamp(84, 116);
        self.text(
            x + 20,
            y + 10,
            w - 2 * bw - 48,
            40,
            tr("Fond"),
            17,
            700,
            TEXT,
            0,
        );
        for (i, (label, setting, selected)) in [
            (tr("Classique"), Setting::Classic, !on),
            (tr("Glass Nuit"), Setting::Glass, on),
        ]
        .into_iter()
        .enumerate()
        {
            let start = right - (2 - i as i32) * bw;
            let action = Action::Adjust(setting);
            if selected {
                self.swatch(
                    start,
                    y + 13,
                    bw - 4,
                    34,
                    17,
                    crate::glass::pastel().unwrap_or(TEXT),
                );
            } else {
                self.fill(
                    start,
                    y + 13,
                    bw - 4,
                    34,
                    17,
                    if self.hover == Some(action) {
                        0x444444
                    } else {
                        0x303030
                    },
                );
                self.zone(start, y + 13, bw - 4, 34, action);
            }
            self.text(
                start,
                y + 13,
                bw - 4,
                34,
                label,
                13,
                600,
                if selected { 0x151515 } else { TEXT },
                DT_CENTER,
            );
        }
        let styles = on && glass_styles();
        let divider = y + 59 + if on { 52 } else { 0 } + if styles { 82 } else { 0 };
        self.fill(x + 20, divider, w - 40, 1, 0, 0x363636);
        self.text(
            x + 20,
            divider + 10,
            w - 104,
            40,
            tr("Pastel"),
            17,
            700,
            TEXT,
            0,
        );
        self.switch(right, divider + 30, color.is_some(), Setting::TogglePastel);
        if let Some(rgb) = color {
            let auto = a.options.follow_cover;
            let cy = divider + 74;
            self.swatch(x + 20, cy - 9, 18, 18, 9, rgb);
            self.text(
                x + 48,
                cy - 15,
                w - 126,
                30,
                tr("Suivre la pochette"),
                15,
                600,
                TEXT,
                0,
            );
            self.switch(right, cy, auto, Setting::FollowCover);
            let mut top = divider + 100;
            if on {
                let items = LEVELS.map(|(title, level)| {
                    let active = a.options.pastel_intensity == level;
                    (tr(title), Setting::Intensity(level), active)
                });
                self.choices(x + 20, top, w - 40, tr("Intensité du pastel"), &items);
                top += 76;
                if cfg!(target_os = "macos") {
                    let items =
                        TINTS.map(|(title, n)| (tr(title), Setting::Tint(n), a.options.tint == n));
                    self.choices(x + 20, top, w - 40, tr("Teinte du verre"), &items);
                    top += 76;
                }
            }
            if !auto {
                self.pastel_picker(a, x, top, w, rgb);
            }
        }
        if !on {
            return;
        }
        if styles {
            let items = BLURS.map(|(title, n)| (tr(title), Setting::Blur(n), a.options.blur == n));
            self.choices(x + 20, y + 113, w - 40, tr("Style du verre"), &items);
        }
        if cfg!(target_os = "macos") && !a.options.glass_is_default() {
            let action = Action::Adjust(Setting::GlassReset);
            let ink = if self.hover == Some(action) {
                TEXT
            } else {
                DIM
            };
            let top = if styles { y + 113 } else { y + 10 };
            let end = if styles { right } else { right - 2 * bw - 12 };
            self.text(
                end - 90,
                top,
                90,
                26,
                tr("Par défaut"),
                13,
                600,
                ink,
                DT_RIGHT,
            );
            self.zone(end - 90, top, 90, 26, action);
        }
        let (position, opacity) = opacity_slider(a.options.opacity, a.preview_slider);
        let width = (w / 2).min(320);
        let start = right - width - 66;
        let label = if w < 520 {
            tr("Opacité")
        } else {
            tr("Opacité des panneaux")
        };
        let action = Action::Opacity;
        let cy = y + 89;
        self.text(x + 20, cy - 14, start - x - 34, 28, label, 15, 600, TEXT, 0);
        self.bar(start, cy, width, position, action);
        if self.hover != Some(action) {
            let dx = ((position * width as u64 + 50) / 100) as i32;
            self.fill(start + dx - 5, cy - 5, 10, 10, 5, TEXT);
        }
        self.text(
            right - 56,
            cy - 14,
            56,
            28,
            &trf!("{n} %", n = opacity),
            14,
            600,
            TEXT,
            DT_RIGHT,
        );
    }
    pub fn profile_dropdown(&mut self, a: &App) {
        use Action::*;
        let x = self.w - 438;
        let y = TOP;
        let w = 288;
        let mut list = vec![
            (tr("Compte Spotify"), g::OPEN, Adjust(Setting::Account)),
            (tr("Bibliothèque et connexion"), g::PERSON, Go(View::Login)),
            (tr("Écoutés récemment"), g::HISTORY, History),
            (tr("Assistance"), g::OPEN, Adjust(Setting::Support)),
            (tr("Préférences"), g::OPTIONS, Preferences),
        ];
        if a.demo {
            list.push((tr("Quitter l’aperçu"), g::CLOSE, Back));
        } else if a.web.connected {
            list.push((tr("Déconnecter la bibliothèque"), g::CLOSE, SignOut));
        }
        let height = 12 + list.len() as i32 * 42;
        self.zone(0, 0, self.w, self.h, CloseMenu);
        self.fill(x, y, w, height, 8, 0x353535);
        self.fill(x + 1, y + 1, w - 2, height - 2, 7, 0x222222);
        for (i, (s, id, action)) in list.into_iter().enumerate() {
            let top = y + 6 + i as i32 * 42;
            if self.hover == Some(action) {
                self.fill(x + 6, top, w - 12, 42, 4, 0x393939);
            }
            self.text(x + 18, top, w - 62, 42, s, 14, 500, TEXT, 0);
            self.glyph(x + w - 28, top + 21, id, 17, DIM);
            self.zone(x + 6, top, w - 12, 42, action);
        }
    }
    pub fn preferences(&mut self, a: &App, left: i32, end: i32) {
        use Action::{Adjust, Go};
        use Setting::*;
        let w = (end - left - 48).min(848);
        let x = (left + end - w) / 2;
        let right = x + w;
        let mut y = TOP + 16 - a.page.pos;
        self.text(x, y, w - 54, 52, tr("Préférences"), 32, 800, TEXT, 0);
        self.icon(right - 18, y + 26, g::CLOSE, 20, Action::Back, false);
        y += 68;
        let bottom = self.h - crate::layout::FOOT;
        let visible = |top: i32, height: i32| top < bottom && top + height > TOP;
        if visible(y, theme_height(a)) {
            self.theme_preferences(a, x, y, w);
        }
        y += theme_height(a);
        let section = |c: &mut Canvas, y: &mut i32, name: &str| {
            if !visible(*y, HEAD) {
                *y += HEAD;
                return;
            }
            c.fill(x, *y + 3, w, 1, 0, 0x303030);
            c.text(x, *y + 14, w, 44, name, 19, 700, TEXT, 0);
            *y += HEAD;
        };
        let narrow = w < 570;
        let v = (w * 36 / 100).clamp(180, 284);
        let right_x = right - v;
        let line = |c: &mut Canvas, y: &mut i32, title: &str, sub: &str| {
            let top = *y;
            if !visible(top, ROW) {
                *y += ROW;
                return top + if narrow { 20 } else { 30 };
            }
            if narrow {
                c.text(x, top, w - v - 6, 40, title, 14, 600, TEXT, 0);
                c.text(x, top + 40, w, 22, sub, 13, 400, DIM, 0);
                *y += ROW;
                return top + 20;
            }
            c.text(x, top + 6, w - v - 14, 24, title, 15, 600, TEXT, 0);
            c.text(x, top + 30, w - v - 14, 22, sub, 13, 400, DIM, 0);
            *y += ROW;
            top + 30
        };
        let button = |c: &mut Canvas, cy: i32, s: &str, action: Action| {
            if !visible(cy - 19, 38) {
                return;
            }
            let bw = (s.chars().count() as i32 * 8 + 32).clamp(104, v);
            c.button(right - bw, cy - 19, bw, s, action, false);
        };
        let choose = |c: &mut Canvas, cy: i32, s: &str, prev: Setting, next: Setting| {
            if !visible(cy - 19, 38) {
                return;
            }
            c.fill(right_x, cy - 19, v, 38, 5, 0x242424);
            c.text(
                right_x + 32,
                cy - 19,
                v - 64,
                38,
                s,
                14,
                500,
                TEXT,
                DT_CENTER,
            );
            for (cx, id, opt) in [
                (right_x + 16, g::BACK, prev),
                (right - 16, g::FORWARD, next),
            ] {
                if c.hover == Some(Adjust(opt)) {
                    c.fill(cx - 15, cy - 18, 30, 36, 5, HOVER);
                }
                c.glyph(cx, cy, id, 15, TEXT);
                c.zone(cx - 16, cy - 19, 32, 38, Adjust(opt));
            }
        };
        section(self, &mut y, tr("Qualité sonore"));
        let quality = if a.player.quality.is_empty() {
            tr("En attente de lecture")
        } else {
            tr(a.player.quality)
        };
        let cy = line(self, &mut y, tr("Flux reçu par Spotilight"), quality);
        button(self, cy, tr("Régler dans Spotify"), Adjust(Quality));
        self.text(
            x,
            y - 6,
            w,
            24,
            if narrow {
                tr("Spotify → Préférences → Qualité sonore")
            } else {
                tr("Dans Spotify, garde Spotilight sélectionné puis ouvre Qualité sonore.")
            },
            14,
            400,
            DIM,
            0,
        );
        self.text(
            x,
            y + 17,
            w,
            24,
            if narrow {
                tr("Sans perte via Connect mobile si compatible.")
            } else {
                tr("Pour le mode sans perte, utilise Connect sur mobile si disponible.")
            },
            14,
            400,
            DIM,
            0,
        );
        y += 48;
        section(self, &mut y, tr("Ondes du lecteur"));
        if visible(y, ROW) {
            let on = a.options.waves == crate::ripple::LIVE;
            let act = Adjust(Waves);
            self.fill(
                x,
                y,
                w,
                60,
                10,
                if self.hover == Some(act) {
                    HOVER
                } else {
                    0x202020
                },
            );
            self.text(x + 16, y, 98, 60, tr("Soie Live"), 16, 700, TEXT, 0);
            self.wave_swatch(x + 116, y + 14, w - 204, on);
            self.switch(right - 16, y + 30, on, Waves);
            self.zone(x, y, w - 68, 60, act);
        }
        y += ROW;
        if y >= bottom {
            return;
        }
        section(self, &mut y, tr("Lecture et sortie audio"));
        for (i, (title, help, value)) in a.audio.rows().into_iter().enumerate() {
            let cy = line(self, &mut y, &title, &help);
            if i == 2 {
                self.switch(right, cy, a.audio.exclusive(), Audio(i, 1));
            } else {
                choose(self, cy, &value, Audio(i, -1), Audio(i, 1));
            }
        }
        let cy = line(
            self,
            &mut y,
            if a.demo {
                tr("Aperçu")
            } else if a.options.changed {
                tr("Modifications enregistrées")
            } else {
                tr("Au redémarrage")
            },
            tr("Relancer Soloist interrompt la lecture."),
        );
        button(self, cy, tr("Relancer Soloist"), Adjust(Restart));
        let cy = line(
            self,
            &mut y,
            crate::os!(tr("Son de Windows"), tr("Son du Mac")),
            tr("Appareils et mixeur de volume."),
        );
        button(self, cy, tr("Ouvrir"), Adjust(Sound));
        if y >= bottom {
            return;
        }
        section(self, &mut y, tr("Affichage"));
        let cy = line(
            self,
            &mut y,
            tr("Langue"),
            tr("Automatique suit la langue du système."),
        );
        let language = crate::langue::nom(a.options.language);
        choose(self, cy, language, Language(-1), Language(1));
        let cy = line(
            self,
            &mut y,
            tr("Niveau de zoom"),
            crate::os!(
                tr("Ctrl + ou Ctrl − pour ajuster. Ctrl 0 réinitialise."),
                tr("⌘ + ou ⌘ − pour ajuster. ⌘ 0 réinitialise.")
            ),
        );
        button(self, cy, tr("Réinitialiser"), Adjust(Zoom(100)));
        if visible(y, 58) {
            self.fill(x, y, w, 58, 8, 0x202020);
            for i in 0..7 {
                let n = 70 + i * 10;
                let l = x + 6 + i * (w - 12) / 7;
                let size = (w - 12) / 7;
                let act = Adjust(Zoom(n));
                let on = a.options.zoom == n;
                if on || self.hover == Some(act) {
                    self.fill(l, y + 9, size, 40, 20, if on { ACCENT } else { 0x444444 });
                }
                self.text(
                    l,
                    y + 9,
                    size,
                    40,
                    &format!("{n}%"),
                    13,
                    600,
                    if on { 0x080808 } else { TEXT },
                    DT_CENTER,
                );
                self.zone(l, y + 9, size, 40, act);
            }
        }
        y += 70;
        let cy = line(
            self,
            &mut y,
            tr("Police des titres"),
            tr("Aperçu immédiat sur le lecteur."),
        );
        choose(
            self,
            cy,
            crate::fonts::label(a.options.font),
            Font(-1),
            Font(1),
        );
        for (title, sub, value, s) in [
            (
                tr("Bibliothèque en liste"),
                tr("Remplace la grille de pochettes."),
                a.list_mode,
                Compact,
            ),
            (
                tr("Titres compacts"),
                tr("Réduit la hauteur des lignes."),
                a.dense,
                Density,
            ),
            (
                tr("Lecture en cours"),
                tr("Ouvre le panneau au changement de titre."),
                a.options.show_now,
                Now,
            ),
            (
                tr("Pochette immersive"),
                tr("Agrandit l’image du panneau de droite."),
                a.immersive,
                Art,
            ),
            (
                tr("Nouveau morceau"),
                tr("Affiche le titre dans Spotilight."),
                a.options.notify,
                Notify,
            ),
            (
                tr("Mémoire utilisée"),
                tr("Affiche la consommation de RAM."),
                a.options.memory,
                Memory,
            ),
        ] {
            let cy = line(self, &mut y, title, sub);
            self.switch(right, cy, value, s);
        }
        let cy = line(
            self,
            &mut y,
            tr("Restaurer l’affichage"),
            tr("Rétablit le thème, l’opacité, les dimensions, le zoom et la police."),
        );
        button(self, cy, tr("Restaurer"), Adjust(Reset));
        if y >= bottom {
            return;
        }
        section(self, &mut y, tr("Compte et connexion"));
        let (label, status, enabled) = if a.web.connected {
            let status = if a.web.desktop_backup {
                tr("Limite atteinte · Dernière copie de Spotilight")
            } else if a.web.local_likes() {
                tr("Limite atteinte · Lecture depuis Spotify Desktop")
            } else {
                tr("Utiliser Spotify Desktop si Spotify limite les requêtes")
            };
            (
                tr("Secours local des titres likés"),
                status,
                a.web.fallback_enabled,
            )
        } else {
            (
                tr("Titres likés en local"),
                crate::os!(
                    tr("Lire les titres de Spotify Desktop sur ce PC"),
                    tr("Lire les titres de Spotify Desktop sur ce Mac")
                ),
                a.web.local_likes(),
            )
        };
        let cy = line(self, &mut y, label, status);
        self.switch(right, cy, enabled, DesktopLikes);
        let cy = line(
            self,
            &mut y,
            tr("Bibliothèque Spotify"),
            if a.web.connected {
                tr("Connectée · Gérer les autorisations Spotify.")
            } else {
                tr("Facultatif · Client ID pour les likes, playlists et recherches.")
            },
        );
        button(self, cy, tr("Gérer"), Go(View::Login));
        let cy = line(
            self,
            &mut y,
            tr("Moteur Soloist"),
            if a.ready() && !a.demo {
                crate::os!(
                    tr("Lecture active sur ce PC · Gérer la clé Soloist."),
                    tr("Lecture active sur ce Mac · Gérer la clé Soloist.")
                )
            } else {
                tr("Clé Soloist et association avec Spotify Connect.")
            },
        );
        button(self, cy, tr("Configuration"), Adjust(Setup));
        let (calls, burst, quota) = crate::account::api_stats();
        let cy = line(self, &mut y, tr("API Spotify"), &api_status(burst, quota));
        let calls = if calls == 1 {
            trf!("{n} appel", n = calls)
        } else {
            trf!("{n} appels", n = calls)
        };
        self.text(right_x, cy - 19, v, 38, &calls, 15, 600, TEXT, DT_RIGHT);
        section(self, &mut y, tr("Mises à jour"));
        let cy = line(
            self,
            &mut y,
            tr("Vérifier les mises à jour"),
            if w < 460 {
                tr("Rien ne s’installe sans ton accord.")
            } else {
                tr("Une fois par heure, sur GitHub. Rien ne s’installe sans ton accord.")
            },
        );
        self.switch(right, cy, a.options.updates, Updates);
        let version = trf!("Version {v}", v = env!("CARGO_PKG_VERSION"));
        let cy = line(self, &mut y, &version, &a.update_state());
        button(self, cy, &a.update_label(), Action::Update);
    }
    fn switch(&mut self, right: i32, cy: i32, on: bool, s: Setting) {
        if cy + 18 <= TOP || cy - 18 >= self.h - crate::layout::FOOT {
            return;
        }
        let a = Action::Adjust(s);
        self.fill(
            right - 44,
            cy - 12,
            44,
            24,
            12,
            if on {
                ACCENT
            } else if self.hover == Some(a) {
                if crate::glass::enabled() {
                    0x444444
                } else {
                    0x777777
                }
            } else {
                if crate::glass::enabled() {
                    0x282828
                } else {
                    0x535353
                }
            },
        );
        self.fill(
            right - if on { 22 } else { 42 },
            cy - 10,
            20,
            20,
            10,
            if on && (crate::glass::enabled() || crate::glass::pastel().is_some()) {
                0x161616
            } else {
                TEXT
            },
        );
        self.zone(right - 52, cy - 18, 52, 36, a);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn live_is_the_only_enabled_wave_style() {
        let mut a = App::new(false);
        a.act(Action::Demo, 0, None);
        for n in 0..=7 {
            a.options.restore(&json!({"waves":n}));
            let expected = if n == 0 { 0 } else { crate::ripple::LIVE };
            assert_eq!(a.options.waves, expected);
            a.apply_option(Setting::Waves);
            assert_ne!(a.options.waves, expected);
            a.apply_option(Setting::Waves);
            assert_eq!(a.options.waves, expected);
        }
        crate::ripple::preview(0);
    }
    #[test]
    fn api_status_distinguishes_global_and_partial_limits() {
        assert!(api_status(0, 0).contains("démarrage"));
        assert!(api_status(12, 3659).contains("0:00:12"));
        assert!(api_status(0, 3659).contains("1:00:59"));
    }

    #[test]
    fn pastel_stops_and_slide_preview() {
        for (i, &(_, rgb)) in SWATCHES.iter().enumerate() {
            assert_eq!(pastel_at(i as u64 * 45), rgb);
        }
        for pos in 0..=360 {
            let rgb = pastel_at(pos);
            assert_eq!(pastel_rgb(rgb.into()), Some(rgb));
        }
        assert_ne!(pastel_at(0), pastel_at(360));
        let mut a = App::new(false);
        a.options.pastel = Some(INITIAL_PASTEL);
        a.preview_slider = Some((Action::PastelHue, 180));
        assert_eq!(preview_pastel(&a), Some(SWATCHES[4].1));
        assert_eq!(a.options.pastel, Some(INITIAL_PASTEL));
    }

    #[test]
    fn glass_style_is_saved_checked_and_reset() {
        let mut a = App::new(false);
        a.demo = true;
        a.options.opacity = 29;
        a.apply_option(Setting::Blur(2));
        a.apply_option(Setting::Tint(1));
        let mut options = Options::default();
        options.restore(&a.layout_value());
        assert_eq!((options.opacity, options.blur, options.tint), (29, 2, 1));
        options.restore(&json!({"blur": 9, "tint": -1}));
        assert_eq!((options.blur, options.tint), (initial_blur(), 0));
        a.apply_option(Setting::GlassReset);
        assert!(a.options.glass_is_default());
    }

    #[test]
    fn glass_preserves_existing_layouts_and_bounds() {
        let mut options = Options::default();
        options.restore(&json!({"zoom": 110}));
        assert!(options.glass);
        assert_eq!((options.opacity, options.zoom), (INITIAL_OPACITY, 110));
        options.restore(&json!({"glass": false, "opacity": 120}));
        assert!(!options.glass);
        assert_eq!(options.opacity, 90);
        options.restore(&json!({"opacity": -2}));
        assert_eq!(options.opacity, 20);
    }

    #[test]
    fn pastel_restore_rejects_invalid_colors_and_supports_glass() {
        let mut options = Options::default();
        for invalid in [json!(-1), json!(0x123456), json!(u64::MAX), json!("ffccdd")] {
            options.restore(&json!({"pastel": invalid, "pastel_color": invalid, "glass": false}));
            assert!(!options.glass && options.pastel.is_none());
            assert_eq!(options.pastel_color, INITIAL_PASTEL);
        }
        options.restore(&json!({"glass": true, "pastel": 0xffccdd}));
        assert_eq!(options.pastel, Some(0xffccdd));
        assert!(options.glass);
    }

    #[test]
    fn opacity_preview_matches_saved_position() {
        for value in 20..=90 {
            let (position, _) = opacity_slider(value, None);
            assert_eq!(
                opacity_slider(48, Some((Action::Opacity, position))),
                (position, value)
            );
        }
        assert_eq!(opacity_slider(48, Some((Action::Volume, 90))), (40, 48));
    }
}

#[test]
#[ignore = "Mesure locale du défilement dans les préférences Glass"]
fn glass_preferences_scroll() {
    use crate::layout::Panes;
    use crate::platform::sys::Graphics::Gdi::{GdiFlush, IntersectClipRect, RestoreDC, SaveDC};
    let (w, h) = (1920, 1020);
    let mut a = App::new(false);
    a.act(Action::Demo, 0, None);
    a.act(Action::Preferences, 0, None);
    a.options.glass = true;
    a.options.pastel = Some(INITIAL_PASTEL);
    a.options.follow_cover = false;
    a.expanded = true;
    a.panel = true;
    a.left_width = 420;
    a.right_width = 420;
    crate::glass::enable(true);
    a.fit(w, h);
    let p = Panes::at(&a, w, h);
    let mut expected = Vec::new();
    for partial in [false, true] {
        let frame = crate::render::Surface::new(w, h, |px| px.fill(0)).unwrap();
        let mut c = Canvas {
            dc: frame.dc,
            w,
            h,
            scale: 1.,
            hits: vec![],
            hover: None,
        };
        a.page.jump(0);
        a.fit(w, h);
        c.draw(&a);
        let mut times = vec![];
        let mut saw_live = false;
        for i in 1..=64 {
            let t = std::time::Instant::now();
            a.page.jump(a.page.max * i / 64);
            a.fit(w, h);
            unsafe {
                if partial {
                    let saved = SaveDC(c.dc);
                    IntersectClipRect(c.dc, p.left, TOP, p.end, p.bottom);
                    c.draw_region(&a, true);
                    RestoreDC(c.dc, saved);
                } else {
                    c.hits.clear();
                    c.draw(&a);
                }
                GdiFlush();
            }
            if i > 4 {
                times.push(t.elapsed().as_micros());
            }
            saw_live |= c
                .hits
                .iter()
                .any(|b| b.action == Action::Adjust(Setting::Waves));
            if partial {
                assert_eq!(c.hits.len(), expected[(i - 1) as usize]);
            } else {
                expected.push(c.hits.len());
            }
        }
        assert!(saw_live);
        times.sort_unstable();
        println!(
            "Glass preferences partial={partial} p50={} us p95={} us",
            times[30], times[56]
        );
    }
    crate::glass::enable(false);
}
