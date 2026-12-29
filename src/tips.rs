//! Infobulles sans fenêtre flottante. Une seule surface est conservée pendant le survol.
use crate::langue::{tr, trc};
use crate::platform::sys::{
    Foundation::RECT,
    Graphics::Gdi::{BitBlt, DT_CENTER, SRCCOPY},
};
use crate::{
    app::{Action, App},
    catalog::View,
    glass, lettering,
    player::{clock, SEEK_SCALE},
    render::Surface,
    ui::{Canvas, Hit, TEXT},
};
use std::{cell::RefCell, time::Instant};

const WAIT_MS: u128 = 290;
const RISE_MS: f32 = 165.;
const HEIGHT: i32 = 30;
const SHADOW: i32 = 8;

#[derive(Default)]
struct Hover {
    point: Option<(i32, i32)>,
    action: Option<Action>,
    started: Option<Instant>,
    progress: f32,
    moved: bool,
    image: Option<Bubble>,
    patch: Option<(Surface, RECT)>,
    anchor: (i32, i32, i32),
    rise: Option<Instant>,
}

thread_local! { static STATE: RefCell<Hover> = RefCell::new(Hover::default()); }

pub fn pointer(px: i32, py: i32) {
    STATE.with_borrow_mut(|s| {
        s.moved |= s.point != Some((px, py));
        s.point = Some((px, py));
    });
}

pub fn reset() {
    STATE.with_borrow_mut(|s| *s = Hover::default());
}

fn slider(action: Action) -> bool {
    matches!(
        action,
        Action::Seek | Action::Volume | Action::Opacity | Action::PastelHue
    )
}

pub fn tick(hover: Option<Action>) -> bool {
    STATE.with_borrow_mut(|s| {
        if s.point.is_none() {
            return false;
        }
        if s.action != hover {
            let visible = s.progress > 0.;
            s.action = hover;
            s.started = hover.map(|_| Instant::now());
            s.progress = 0.;
            s.image = None;
            s.patch = None;
            s.rise = None;
            return visible;
        }
        let Some(start) = s.started else {
            return false;
        };
        let slider = hover.is_some_and(slider);
        let delay = if slider { 90 } else { WAIT_MS };
        let age = start.elapsed().as_millis();
        if age < delay {
            return false;
        }
        let moved = std::mem::take(&mut s.moved);
        if s.progress == 1. {
            return slider && moved;
        }
        if s.rise.is_some() {
            return false;
        }
        if slider {
            s.progress = 1.;
        } else {
            s.progress = 0.001;
            s.rise = Some(Instant::now());
        }
        true
    })
}

pub fn animating() -> bool {
    STATE.with_borrow(|s| s.rise.is_some() && s.progress < 1.)
}
pub fn advance() -> bool {
    STATE.with_borrow_mut(|s| {
        let Some(start) = s.rise else {
            return false;
        };
        if s.progress >= 1. {
            return false;
        }
        s.progress = (start.elapsed().as_secs_f32() * 1000. / RISE_MS).clamp(0.001, 1.);
        true
    })
}
pub fn region() -> Option<RECT> {
    STATE.with_borrow(|s| s.patch.as_ref().map(|(_, r)| *r))
}
pub fn repaint(c: &Canvas) {
    STATE.with_borrow(|s| {
        if let (Some((bg, r)), Some(b)) = (&s.patch, &s.image) {
            unsafe {
                BitBlt(c.dc, r.left, r.top, bg.w, bg.h, bg.dc, 0, 0, SRCCOPY);
            }
            b.draw(c, s.anchor, s.progress);
        }
    })
}

fn caption(a: &App, hit: Hit, x: i32, compact: bool, mini: bool) -> Option<(String, &'static str)> {
    use Action::*;
    let p = &a.player;
    let mut key = "";
    let like = |uri: &str| {
        if a.liked(uri) && !mini {
            // Le clic ouvre la popup, qui sert aussi à retirer le like.
            tr("Ajouter à la playlist")
        } else if a.liked(uri) {
            tr("Retirer des titres likés")
        } else {
            tr("Ajouter aux titres likés")
        }
    };
    let label = match hit.action {
        Play if p.playing() => {
            key = tr("Espace");
            tr("Pause")
        }
        Play => {
            key = tr("Espace");
            trc("action|Lecture")
        }
        StartList => tr("Lancer la lecture"),
        Prev => {
            key = "←";
            tr("Titre précédent")
        }
        Next => {
            key = "→";
            tr("Titre suivant")
        }
        Shuffle if a.shuffling() => tr("Désactiver la lecture aléatoire"),
        Shuffle => tr("Activer la lecture aléatoire"),
        Repeat if p.repeat == "context" => tr("Répéter ce titre"),
        Repeat if p.repeat == "track" => tr("Désactiver la répétition"),
        Repeat => tr("Activer la répétition"),
        Mute if p.display_volume() == 0 => tr("Rétablir le son"),
        Mute => tr("Couper le son"),
        Seek if p.item.duration > 0 => {
            return Some((
                clock(p.item.duration.saturating_mul(hit.pct(x)) / SEEK_SCALE),
                "",
            ))
        }
        Volume => return Some((trf!("{n} %", n = hit.pct(x)), "")),
        Memory => {
            let app = crate::ui::megabytes(a.ram);
            let detail = if a.audio_ram > 0 {
                let audio = crate::ui::megabytes(a.audio_ram);
                trf!(
                    "Spotilight : {app} · Soloist : {son}",
                    app = app,
                    son = audio
                )
            } else {
                trf!("Spotilight : {app}", app = app)
            };
            return Some((detail, ""));
        }
        Opacity => return Some((trf!("{n} %", n = 20 + hit.pct(x) * 70 / 100), "")),
        PastelHue => {
            return Some((
                format!("#{:06X}", crate::preferences::pastel_at(hit.pct(x))),
                "",
            ))
        }
        Adjust(crate::preferences::Setting::FollowCover) => {
            tr("Adapter la couleur à la pochette en cours")
        }
        Adjust(crate::preferences::Setting::Pastel(rgb)) => crate::preferences::pastel_name(rgb),
        LikeCurrent => like(&p.item.uri),
        Like(i) => like(&a.items().get(i)?.uri),
        SuggestLike(i) => like(&a.web.results.items.get(i)?.uri),
        Pin if a.pins.iter().any(|e| e.0 == p.item.uri) => tr("Désépingler ce titre"),
        Pin => tr("Épingler ce titre"),
        RemoveQueued(_) => tr("Supprimer de la file d’attente"),
        PlayQueued(_) if a.can_edit_queue() => tr("Glisser pour déplacer · Cliquer pour écouter"),
        Remove(_) => tr("Désépingler"),
        Queue => tr("File d’attente"),
        Lyrics => tr("Paroles"),
        FullPreview => tr("Agrandir les paroles"),
        BackToNow => tr("Revenir à la lecture"),
        ExpandLyrics => tr("Agrandir ou réduire les paroles"),
        PasteLyrics => tr("Coller des paroles au format LRC"),
        FollowLyrics => tr("Reprendre le défilement automatique"),
        LyricAt(_) => tr("Écouter à partir de cette ligne"),
        Jam => {
            key = crate::os!("Ctrl+J", "⌘J");
            tr("Appareils et Jam")
        }
        Dj if a.connect.selected.is_none() && p.active && p.dj_active() => {
            if p.playing() {
                tr("Mettre le DJ en pause")
            } else {
                tr("Reprendre le DJ")
            }
        }
        Dj => tr("Écouter le DJ sur Spotilight"),
        Host => tr("Ouvrir Spotify Desktop pour lancer un Jam"),
        Join => tr("Ouvrir le lien d’invitation dans le navigateur"),
        History => tr("Écoutés récemment"),
        Panel if a.panel => tr("Fermer le panneau"),
        Panel => tr("En cours de lecture"),
        Portrait
            if a.portrait && a.panel && a.pane == crate::panels::Pane::Now && !a.large_lyrics() =>
        {
            tr("Réduire la pochette")
        }
        Portrait => tr("Agrandir la pochette"),
        TrackDots(_) => tr("Plus d’options"),
        ArtMode if a.immersive => tr("Afficher la pochette"),
        ArtMode => tr("Vue immersive"),
        Update => {
            let u = &a.updater;
            return match &u.status {
                crate::update::Status::Failed(message) => Some((message.clone(), "")),
                _ if !u.offered() => None,
                _ => Some((
                    trf!(
                        "Spotilight {v} est disponible. L’app se rouvrira toute seule.",
                        v = u.version
                    ),
                    "",
                )),
            };
        }
        ProfileMenu => tr("Profil"),
        Home => tr("Accueil"),
        NavBack => tr("Retour"),
        NavNext => trc("page|Suivant"),
        Go(View::Likes) if compact => tr("Titres likés"),
        Go(View::Lists) if compact => tr("Mes playlists"),
        Go(View::Playlist(i)) => {
            let item = a.web.lists.items.get(i)?;
            key = tr("Clic droit");
            let action = if a.order.pinned(&item.uri) {
                tr("Désépingler")
            } else {
                tr("Épingler")
            };
            if compact {
                return Some((format!("{} · {action}", item.name), key));
            }
            return Some((
                trf!("Glisser pour déplacer · {action}", action = action),
                key,
            ));
        }
        Sidebar if !a.expanded => tr("Ouvrir la bibliothèque"),
        Sidebar => tr("Réduire la bibliothèque"),
        ExpandLibrary if a.left_width >= crate::layout::MAX => tr("Réduire la bibliothèque"),
        ExpandLibrary => tr("Élargir la bibliothèque"),
        SearchLists => tr("Rechercher une playlist"),
        ToggleGrid if a.list_mode => tr("Afficher en grille"),
        ToggleGrid => tr("Afficher en liste"),
        Density if a.dense => tr("Afficher les pochettes"),
        Density => tr("Liste compacte"),
        Search if !a.searching => {
            key = crate::os!("Ctrl+F", "⌘F");
            tr("Filtrer la liste")
        }
        Clear | ClearGlobal => tr("Effacer la recherche"),
        OpenBlend => tr("Ajouter un Blend"),
        Paste => {
            key = crate::os!("Ctrl+V", "⌘V");
            tr("Coller un lien Spotify ou ajouter un Blend")
        }
        Refresh if a.view == crate::catalog::View::Likes && a.web.local_likes() => {
            crate::os!(
                tr("Relire les titres likés sur ce PC"),
                tr("Relire les titres likés sur ce Mac")
            )
        }
        Refresh => tr("Actualiser"),
        Settings => tr("Réglages"),
        OpenDesktop | OpenItem => tr("Ouvrir dans Spotify"),
        CurrentAlbum => tr("Voir l’album"),
        SuggestStep(true) => tr("Suggestion suivante"),
        SuggestStep(false) => tr("Suggestion précédente"),
        Mini => {
            key = crate::os!("Ctrl+M", "⇧⌘M");
            tr("Mini-lecteur")
        }
        ExitMini => {
            key = tr("Échap");
            tr("Revenir à Spotilight")
        }
        Minimize => trc("fenêtre|Réduire"),
        Maximize if a.maximized => trc("fenêtre|Restaurer"),
        Maximize => trc("fenêtre|Agrandir"),
        Quit => tr("Fermer"),
        _ => return None,
    };
    if a.online.focus || a.searching {
        key = "";
    }
    (!label.is_empty() && !label.starts_with("spotify:")).then(|| (label.to_owned(), key))
}

struct Bubble {
    label: String,
    key: &'static str,
    width: i32,
    surface: Surface,
    scale: f32,
    font: u8,
    glass: bool,
}

impl Bubble {
    fn new(c: &Canvas, label: String, key: &'static str, font: u8, glass: bool) -> Option<Self> {
        // Réutiliser la mesure exacte de la police active et son cache de glyphes.
        let probe = Surface::new(1, 1, |p| p.fill(0))?;
        let measure = |s: &str, size, weight| {
            let px = lettering::paint(
                probe.dc,
                c.rect(0, 0, 800, HEIGHT),
                s,
                c.px(size),
                (size, weight),
                TEXT,
                0,
            );
            (px as f32 / c.scale).ceil() as i32
        };
        let badge = if key.is_empty() {
            0
        } else {
            measure(key, 11, 600) + 12
        };
        let width = measure(&label, 13, 600) + 22 + if badge > 0 { badge + 8 } else { 0 };
        let w = c.px(width + 2 * SHADOW);
        let h = c.px(HEIGHT + 2 * SHADOW);
        // Une seule couche alpha prémultipliée pour l’ombre, le liseré et le verre.
        let surface = Surface::new(w, h, |pixels| {
            let radius = 8.;
            for (i, pixel) in pixels.iter_mut().enumerate() {
                let x = ((i as i32 % w) as f32 + 0.5) / c.scale - SHADOW as f32;
                let y = ((i as i32 / w) as f32 + 0.5) / c.scale - SHADOW as f32;
                let dx = (radius - x.min(width as f32 - x)).max(0.);
                let dy = (radius - y.min(HEIGHT as f32 - y)).max(0.);
                let d = (dx * dx + dy * dy).sqrt() - radius;
                let coverage = (0.5 - d * c.scale).clamp(0., 1.);
                let shadow = 58. * (1. - (d - 1.2) / SHADOW as f32).clamp(0., 1.).powi(2);
                let alpha = if glass { 244. } else { 255. };
                let a = coverage * alpha + shadow * (1. - coverage);
                let rim = 0.10 * (d * c.scale + 1.35).clamp(0., 1.);
                let gray = ((38. + 217. * rim) * coverage * alpha / 255.).round() as u32;
                *pixel = ((a.round() as u32) << 24) | (gray << 16) | (gray << 8) | gray;
            }
        })?;
        // Composite the label and key into the same premultiplied layer.
        let layer = Canvas {
            dc: surface.dc,
            scale: c.scale,
            w: width + 2 * SHADOW,
            h: HEIGHT + 2 * SHADOW,
            hover: None,
            hits: vec![],
        };
        let extra = if badge > 0 { badge + 8 } else { 0 };
        layer.text(
            SHADOW + 10,
            SHADOW,
            width - 20 - extra,
            HEIGHT,
            &label,
            13,
            600,
            TEXT,
            DT_CENTER,
        );
        if badge > 0 {
            let bx = SHADOW + width - badge - 9;
            crate::render::fill(
                layer.dc,
                layer.rect(bx, SHADOW + 6, badge, 18),
                layer.px(5),
                0xff454545,
            );
            layer.text(bx, SHADOW + 6, badge, 18, key, 11, 600, 0xeeeeee, DT_CENTER);
        }
        Some(Self {
            label,
            key,
            width,
            surface,
            scale: c.scale,
            font,
            glass,
        })
    }
}

impl Bubble {
    fn bounds(&self, c: &Canvas, anchor: (i32, i32, i32), t: f32) -> RECT {
        let (x, y) = placement((c.w, c.h), anchor, self.width, t);
        let left = c.px(x - SHADOW);
        let top = c.px(y - SHADOW);
        RECT {
            left,
            top,
            right: left + self.surface.w,
            bottom: top + self.surface.h,
        }
    }
    fn draw(&self, c: &Canvas, anchor: (i32, i32, i32), t: f32) {
        let alpha = t * t * (3. - 2. * t);
        self.surface.place_faded(
            c.dc,
            self.bounds(c, anchor, t),
            (alpha * 255.).round() as u8,
        );
    }
}

fn placement(screen: (i32, i32), anchor: (i32, i32, i32), width: i32, t: f32) -> (i32, i32) {
    let (w, h) = screen;
    let (center, top, bottom) = anchor;
    let x = (center - width / 2).clamp(8, (w - width - 8).max(8));
    let u = 1. - t;
    let gap = 7 - (4. * u * u).round() as i32;
    let y = if top >= HEIGHT + 24 {
        top - HEIGHT - gap
    } else {
        bottom + gap
    };
    (x, y.clamp(8, (h - HEIGHT - 8).max(8)))
}

/// Infobulle entièrement ouverte, pour les images de contrôle.
#[cfg(test)]
pub fn show(c: &mut Canvas, a: &App, action: Action) {
    reset();
    let r = c.hits.iter().find(|h| h.action == action).unwrap().rect;
    pointer((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    c.hover = Some(action);
    STATE.with_borrow_mut(|s| (s.action, s.progress) = (c.hover, 1.));
    paint(c, a);
    reset();
}
pub fn paint(c: &mut Canvas, a: &App) {
    paint_in(c, a, None);
}
/// Après un dessin limité à `fresh`. Le reste du tampon contient déjà
/// l'infobulle : le reprendre comme fond accumulerait son ombre.
pub fn paint_region(c: &mut Canvas, a: &App, fresh: RECT) {
    paint_in(c, a, Some(fresh));
}
fn paint_in(c: &mut Canvas, a: &App, fresh: Option<RECT>) {
    // Sur une ligne, une infobulle cacherait tout le lecteur.
    if a.drag.is_some() || a.preview_slider.is_some() || c.h < crate::formats::ROW {
        return;
    }
    STATE.with_borrow_mut(|s| {
        if s.progress <= 0. || s.action != c.hover {
            return;
        }
        let Some((px, py)) = s.point else {
            return;
        };
        let Some(&hit) = c.hits.iter().rev().find(|h| h.hit(px, py)) else {
            return;
        };
        if Some(hit.action) != c.hover {
            return;
        }
        let r = hit.rect;
        // Le mini-lecteur peut être très large : son bouton de retour le désigne.
        let mini = c.hits.iter().any(|h| h.action == Action::ExitMini);
        let Some((label, key)) = caption(a, hit, px, r.right - r.left <= c.px(72), mini) else {
            s.started = None;
            s.rise = None;
            s.patch = None;
            s.progress = 0.;
            return;
        };
        let glass = glass::enabled();
        if s.image.as_ref().is_none_or(|b| {
            b.label != label
                || b.key != key
                || b.scale != c.scale
                || b.font != a.options.font
                || b.glass != glass
        }) {
            s.image = Bubble::new(c, label, key, a.options.font, glass);
        }
        let Some(bubble) = &s.image else {
            return;
        };
        let center = if slider(hit.action) {
            px
        } else {
            (r.left + r.right) / 2
        };
        let logical = |n: i32| (n as f32 / c.scale).round() as i32;
        let anchor = (logical(center), logical(r.top), logical(r.bottom));
        s.anchor = anchor;
        if s.progress < 1. {
            let from = bubble.bounds(c, anchor, 0.);
            let to = bubble.bounds(c, anchor, 1.);
            let rect = RECT {
                top: from.top.min(to.top),
                bottom: from.bottom.max(to.bottom),
                ..to
            };
            let w = rect.right - rect.left;
            let h = rect.bottom - rect.top;
            let same = |r: &RECT| {
                (r.left, r.top, r.right, r.bottom) == (rect.left, rect.top, rect.right, rect.bottom)
            };
            match (&s.patch, fresh) {
                (Some((bg, old)), Some(f)) if same(old) => {
                    let (x, y) = (f.left.max(rect.left), f.top.max(rect.top));
                    let (w, h) = (f.right.min(rect.right) - x, f.bottom.min(rect.bottom) - y);
                    if w > 0 && h > 0 {
                        let (to_x, to_y) = (x - rect.left, y - rect.top);
                        unsafe { BitBlt(bg.dc, to_x, to_y, w, h, c.dc, x, y, SRCCOPY) };
                    }
                }
                _ => {
                    s.patch = Surface::new(w, h, |pixels| pixels.fill(0)).and_then(|bg| {
                        let ok = unsafe {
                            BitBlt(bg.dc, 0, 0, w, h, c.dc, rect.left, rect.top, SRCCOPY)
                        };
                        (ok != 0).then_some((bg, rect))
                    });
                }
            }
        }
        bubble.draw(c, anchor, s.progress);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hover_only_repaints_on_transitions_and_slider_motion() {
        reset();
        let action = Some(Action::Volume);
        assert!(!tick(action));
        pointer(110, 125);
        assert!(!tick(action));
        STATE.with_borrow_mut(|s| {
            s.started = Instant::now().checked_sub(std::time::Duration::from_secs(1));
        });
        assert!(tick(action));
        assert!(!tick(action));
        pointer(110, 125);
        assert!(!tick(action));
        pointer(112, 125);
        assert!(tick(action));
        assert!(tick(None));
        assert!(!tick(None));
        reset();
    }

    #[test]
    fn tooltips_fit_near_the_edges_and_settle() {
        for center in [0, 20, 425, 830, 850] {
            for y in [0, 31, 170, 545] {
                for t in [0., 0.4, 0.6, 1.] {
                    let (x, top) = placement((850, 570), (center, y, y + 24), 218, t);
                    assert!(x >= 8 && x + 218 <= 842 && top >= 8 && top + HEIGHT <= 562);
                    assert!(top + HEIGHT <= y || top >= y + 24);
                }
            }
        }
        assert!(
            placement((850, 570), (100, 220, 260), 120, 0.4).1
                > placement((850, 570), (100, 220, 260), 120, 1.).1
        );
    }
    #[test]
    fn live_waves_do_not_accumulate_the_shadow() {
        use crate::platform::sys::Graphics::Gdi::{GdiFlush, IntersectClipRect, RestoreDC, SaveDC};
        let mut a = App::new(false);
        a.act(Action::Demo, 0, None);
        crate::glass::enable(true);
        const BACK: u32 = 0x40101010;
        let frame = Surface::new(480, 240, |p| p.fill(BACK)).unwrap();
        let mut c = Canvas {
            dc: frame.dc,
            w: 240,
            h: 120,
            scale: 2.,
            hover: Some(Action::Repeat),
            hits: vec![],
        };
        c.zone(104, 77, 32, 32, Action::Repeat);
        let pixels = || unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(frame.bits, 480 * 240)
        };
        reset();
        pointer(c.px(120), c.px(90));
        tick(c.hover);
        STATE.with_borrow_mut(|s| {
            s.started = Instant::now().checked_sub(std::time::Duration::from_secs(1))
        });
        assert!(tick(c.hover));
        paint(&mut c, &a);
        // La zone des ondes coupe l'infobulle en deux.
        let split = 110;
        let wave = RECT {
            left: 0,
            top: split,
            right: 480,
            bottom: 240,
        };
        for t in [0.1, 0.2, 0.3, 0.45, 0.6, 0.75, 0.9, 0.99] {
            STATE.with_borrow_mut(|s| s.progress = t);
            repaint(&c);
            unsafe {
                let saved = SaveDC(c.dc);
                IntersectClipRect(c.dc, wave.left, wave.top, wave.right, wave.bottom);
                pixels()[480 * split as usize..].fill(BACK);
                paint_region(&mut c, &a, wave);
                RestoreDC(c.dc, saved);
            }
            let live = pixels().to_vec();
            let clean = Surface::new(480, 240, |p| p.fill(BACK)).unwrap();
            let still = Canvas {
                dc: clean.dc,
                hits: vec![],
                ..c
            };
            STATE.with_borrow(|s| s.image.as_ref().unwrap().draw(&still, s.anchor, t));
            unsafe { GdiFlush() };
            let clean = unsafe { std::slice::from_raw_parts(clean.bits, 480 * 240) };
            let worst = live
                .iter()
                .zip(clean)
                .map(|(a, b)| (a >> 24).abs_diff(b >> 24))
                .max();
            assert_eq!(worst, Some(0), "ombre accumulée à {t}");
        }
        crate::glass::enable(false);
        reset();
    }
    #[test]
    fn animation_restores_background_and_fades_label_with_body() {
        use crate::platform::sys::Graphics::Gdi::GdiFlush;
        let mut a = App::new(false);
        a.act(Action::Demo, 0, None);
        for glass in [false, true] {
            crate::glass::enable(glass);
            for scale in [1., 1.25, 1.5, 2.] {
                reset();
                let frame = Surface::new(480, 240, |p| p.fill(0xff141316)).unwrap();
                let mut c = Canvas {
                    dc: frame.dc,
                    w: 240,
                    h: 120,
                    scale,
                    hover: Some(Action::Repeat),
                    hits: vec![],
                };
                c.zone(104, 77, 32, 32, Action::Repeat);
                pointer(c.px(120), c.px(90));
                tick(c.hover);
                STATE.with_borrow_mut(|s| {
                    s.started = Instant::now().checked_sub(std::time::Duration::from_secs(1))
                });
                assert!(tick(c.hover));
                paint(&mut c, &a);
                assert!(region().is_some());
                let capture = || unsafe {
                    GdiFlush();
                    std::slice::from_raw_parts(frame.bits, 480 * 240).to_vec()
                };
                let mut prev = 0;
                for t in [0.2, 0.5, 0.8, 1.] {
                    STATE.with_borrow_mut(|s| s.progress = t);
                    repaint(&c);
                    let pixels = capture();
                    let brightest = pixels.iter().map(|p| p & 255).max().unwrap();
                    assert!(brightest > prev);
                    prev = brightest;
                }
                let final_frame = capture();
                unsafe {
                    GdiFlush();
                    std::slice::from_raw_parts_mut(frame.bits, 480 * 240).fill(0xff141316);
                }
                paint(&mut c, &a);
                assert!(final_frame == capture());
                assert!(tick(Some(Action::Play)));
                assert!(!animating() && region().is_none());
            }
        }
        crate::glass::enable(false);
        reset();
    }
}
