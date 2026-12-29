//! Dimensions exprimées en pixels logiques, indépendamment du zoom Windows.
use crate::{app::App, catalog::View, engine, panels, sidebar};
use serde_json::json;
use std::fs;
pub const TOP: i32 = 63;
pub const FOOT: i32 = 111;
pub const MIDDLE: i32 = 416;
pub const MIN: i32 = 280;
pub const MAX: i32 = 420;
pub const LARGE: i32 = 584;
pub const INSET: i32 = 15;
/// Colonne d'icônes seule.
pub const RAIL: i32 = 72;
pub const MINI: i32 = RAIL + INSET;
// LARGE change la disposition des outils, jamais la position du séparateur.
fn library_width(desired: i32, available: i32) -> i32 {
    if available < MIN {
        return 72;
    }
    desired.clamp(MIN, available.min(MAX))
}
#[cfg(test)]
#[test]
fn library_width_follows_the_divider_pixel_by_pixel() {
    for available in [280, 455, 583, 584, 720, 1130] {
        for requested in MIN..=available {
            assert_eq!(library_width(requested, available), requested.min(MAX));
        }
        assert_eq!(library_width(available + 1, available), available.min(MAX));
    }
}
impl App {
    pub fn row_height(&self) -> i32 {
        if self.dense {
            36
        } else {
            56
        }
    }
}
pub fn hero(h: i32) -> i32 {
    (h * 30 / 100).clamp(108, 307).min((h - 452).max(108))
}
pub fn gap(h: i32) -> i32 {
    if h < 735 {
        68
    } else {
        104
    }
}
pub fn first_row(h: i32) -> i32 {
    TOP + hero(h) + gap(h) + 96
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    Left,
    Right,
    Page,
    Rail,
    Now,
}
#[derive(Clone, Copy)]
pub struct Drag {
    pub handle: Handle,
    pub delta: i32,
}
#[derive(Default)]
pub struct Motion {
    pub pos: i32,
    pub target: i32,
    pub max: i32,
    fraction: f64,
    velocity: f64,
    rail_anchor: sidebar::Anchor,
}
impl Motion {
    pub fn limit(&mut self, limit: i32) {
        self.max = limit.max(0);
        self.pos = self.pos.clamp(0, self.max);
        self.target = self.target.clamp(0, self.max);
        if self.pos == self.target {
            self.stop();
        }
    }
    fn stop(&mut self) {
        self.velocity = 0.;
        self.fraction = 0.;
    }
    pub fn jump(&mut self, to: i32) {
        self.rail_anchor = Default::default();
        self.target = to.clamp(0, self.max);
        self.pos = self.target;
        self.stop();
    }
    /// Suit le geste sans lissage, pour un trackpad qui gère déjà son inertie.
    pub fn glide(&mut self, dy: i32) {
        self.jump(self.pos.saturating_add(dy));
    }
    pub fn aim(&mut self, dy: i32) {
        if dy == 0 {
            return;
        }
        if (self.target - self.pos).signum() == -dy.signum() {
            self.target = self.pos;
            self.stop();
        }
        self.target = self.target.saturating_add(dy).clamp(0, self.max);
    }
    pub fn advance(&mut self, ms: f32) -> bool {
        self.spring(ms, 28.)
    }
    pub fn lyric_step(&mut self, ms: f32) -> bool {
        self.spring(ms.min(34.), 68.)
    }
    fn spring(&mut self, ms: f32, response: f64) -> bool {
        let d = self.target - self.pos;
        if d == 0 {
            return false;
        }
        // Exact critically damped spring, keeping subpixel position between frames.
        let dt = f64::from(ms.max(0.));
        let omega = 1. / response;
        let x = self.fraction - f64::from(d);
        let b = self.velocity + omega * x;
        let decay = (-omega * dt).exp();
        let remaining = (x + b * dt) * decay;
        self.velocity = (self.velocity - omega * b * dt) * decay;
        let step = (f64::from(d) + remaining).round() as i32;
        self.pos += step.clamp(d.min(0), d.max(0));
        if self.pos == self.target {
            self.stop();
        } else {
            self.fraction = remaining + f64::from(self.target - self.pos);
        }
        true
    }
}
#[derive(Clone, Copy)]
pub struct Panes {
    pub left: i32,
    pub end: i32,
    pub right: i32,
    pub bottom: i32,
}
impl Panes {
    pub fn at(a: &App, w: i32, h: i32) -> Self {
        Self::build(a, w, h, true)
    }
    /// Place du séparateur une fois tout mouvement terminé.
    pub fn resting(a: &App, w: i32, h: i32) -> Self {
        Self::build(a, w, h, false)
    }
    fn build(a: &App, w: i32, h: i32, live: bool) -> Self {
        let bottom = h - FOOT;
        let tracks = a.tracks_visible();
        let show = a.panel && tracks && w >= MINI + MIDDLE + 16 + MIN;
        let space = if show {
            w - MIDDLE - INSET - 16
        } else if tracks {
            w - MIDDLE - INSET - 8
        } else {
            w - INSET - 664
        };
        let mut left = if a.expanded {
            a.left_width.min(MAX)
        } else {
            72
        };
        let mut right = 0;
        if show {
            if space < 2 * MIN {
                left = 72;
            }
            if left > 72 {
                let need = (left + a.right_width - space).max(0);
                left = (left - need / 2).max(MIN);
                left = library_width(left, space - MIN);
            }
        } else if left > 72 {
            left = library_width(left, space);
        }
        if live {
            let room = if show { space - MIN } else { space };
            left = a.slide.width(left).clamp(RAIL, room.clamp(RAIL, MAX));
        }
        if show {
            right = a.right_width.clamp(MIN, MAX.min(space - left).max(MIN));
        }
        let left = left + INSET;
        let end = if right > 0 { w - 16 - right } else { w - 8 };
        Self {
            left,
            end,
            right,
            bottom,
        }
    }
    pub fn rail_top(&self) -> i32 {
        sidebar::rail_top(self.left)
    }
    pub fn handle(&self, a: &App, x: i32, y: i32) -> Option<Handle> {
        if !a.ready() || a.large_lyrics() || y < TOP || y >= self.bottom {
            return None;
        }
        if (self.left - 8..self.left).contains(&x) {
            return Some(Handle::Left);
        }
        if self.right > 0 && (self.end..self.end + 8).contains(&x) {
            return Some(Handle::Right);
        }
        if a.rail.max > 0 && y >= self.rail_top() && (self.left - 17..self.left - 8).contains(&x) {
            return Some(Handle::Rail);
        }
        if a.tracks_visible() && a.page.max > 0 && (self.end - 11..self.end).contains(&x) {
            return Some(Handle::Page);
        }
        if self.right > 0
            && y >= TOP + 64
            && a.now_scroll.max > 0
            && (self.end + self.right - 3..self.end + self.right + 8).contains(&x)
        {
            return Some(Handle::Now);
        }
        None
    }
}

pub fn scroll_thumb(m: &Motion, start: i32, end: i32) -> (i32, i32) {
    let h = (end - start).max(30);
    let length = ((h as i64 * h as i64) / (h as i64 + m.max as i64).max(1)) as i32;
    let length = length.clamp(30, h);
    (
        start + (((h - length) as i64 * m.pos as i64) / m.max.max(1) as i64) as i32,
        length,
    )
}

impl App {
    pub fn tracks_visible(&self) -> bool {
        self.ready() && !self.prefs && self.view != View::Login
    }
    pub fn reset_scroll(&mut self) {
        self.offset = 0;
        self.page.jump(0);
    }
    /// Bord gauche utilisé pour ranger les cartes. Un bouton les envoie
    /// directement à leur place finale, sans passer par chaque nombre de colonnes.
    pub fn cards_left(&self, left: i32, w: i32, h: i32) -> i32 {
        if self.slide.direct() {
            Panes::resting(self, w, h).left
        } else {
            left
        }
    }
    pub fn fit(&mut self, w: i32, h: i32) {
        self.slide.tick(Panes::resting(self, w, h).left - INSET);
        let panes = Panes::at(self, w, h);
        let cards = self.cards_left(panes.left, w, h);
        self.order.refresh(&self.web.lists.items);
        let total = self.web.lists.items.len() + 1;
        let (max, step, columns) = sidebar::range(cards, h, self.list_mode, total);
        let pos =
            self.rail
                .rail_anchor
                .reflow(cards, self.rail.pos, max, step, columns, total);
        self.rail.target += pos - self.rail.pos;
        self.rail.pos = pos;
        self.rail.limit(max);
        self.list_offset = sidebar::offset(cards, self.rail.pos, step, columns);
        self.slide.settle(
            sidebar::Layout::new(cards, h, self.list_mode),
            self.rail.pos,
            total,
        );
        let row = self.row_height();
        let count = self.row_count();
        let start = if matches!(self.view, View::Artist | View::Album) {
            let width = panes.end - panes.left;
            self.release_indices = crate::discography::release_indices(self, width, h);
            crate::discography::rows_top(self, width, h)
        } else {
            first_row(h)
        };
        let body = if matches!(self.view, View::Artist | View::Album) && count == 0 {
            80
        } else {
            row * count as i32
        };
        let last = match self.view {
            View::Results => crate::results::bottom(self, panes.end - panes.left),
            View::Preferences => crate::preferences::bottom(self),
            View::Artist | View::Album => {
                crate::discography::content_bottom(self, panes.end - panes.left, h)
            }
            _ => start + body + 12,
        };
        self.page.limit(last - panes.bottom);
        if self.jump_shelf && !self.online.detail_loading {
            self.jump_shelf = false;
            self.page
                .jump(crate::discography::shelf_top(self, panes.end - panes.left, h) - TOP - 72);
        }
        let top = start - self.page.pos;
        self.offset = ((TOP - top).max(0) / row) as usize;
        self.rows = ((panes.bottom - top.max(TOP) + row * 2 - 1) / row).max(1) as usize;
        if self.view == View::Results {
            self.offset = (self.page.pos.saturating_sub(32).max(0) / 80) as usize;
            self.rows = ((panes.bottom - TOP) / 80 + 2) as usize;
        }
        let large = self.large_lyrics();
        if panes.right > 0 || large {
            if matches!(self.pane, panels::Pane::Lyrics | panels::Pane::Now) {
                self.lyrics.layout(
                    if large { w } else { panes.right },
                    panes.bottom - TOP,
                    self.options.font,
                    large,
                );
            }
            self.now_scroll.limit(
                panels::content_height(self, panes.right, panes.bottom - TOP)
                    - (panes.bottom - TOP),
            );
            if self.pane == panels::Pane::Lyrics {
                if let Some(y) = self.lyrics.take_target() {
                    let scroll = &mut self.now_scroll;
                    if (y - scroll.pos).abs() > panes.bottom - TOP {
                        scroll.jump(y);
                    } else {
                        scroll.target = y.clamp(0, scroll.max);
                    }
                }
            }
        }
    }
    pub fn slide_rail(&mut self, dy: i32) {
        self.rail.aim(dy);
        self.more_lists(dy);
    }
    pub fn glide_rail(&mut self, dy: i32) {
        self.rail.glide(dy);
        self.more_lists(dy);
    }
    fn more_lists(&mut self, dy: i32) {
        if dy > 0
            && self.rail.target == self.rail.max
            && self.web.lists.more
            && !self.demo
            && self.web.error.is_none()
        {
            self.web.load(View::Lists, false);
        }
    }
    pub fn resize(&mut self, handle: Handle, x: i32, w: i32, h: i32) {
        let p = Panes::at(self, w, h);
        let space = w - 16 - MIDDLE - INSET;
        match handle {
            Handle::Left => {
                let requested = x - INSET;
                self.expanded = requested >= (72 + MIN) / 2;
                if self.expanded {
                    if p.right > 0 && space < 2 * MIN {
                        self.panel = false;
                    }
                    let both = p.right > 0 && self.panel;
                    let available = if !self.tracks_visible() {
                        w - INSET - 664
                    } else if both {
                        space - MIN
                    } else {
                        space + 8
                    };
                    if available >= MIN {
                        self.left_width = library_width(requested, available);
                        if both {
                            self.right_width = p.right.min(space - self.left_width);
                        }
                    }
                }
            }
            Handle::Right => {
                let requested = w - x - 16;
                self.panel = requested >= MIN / 2;
                if self.panel {
                    let left = p.left - INSET;
                    let min_left = if left == 72 || space < 2 * MIN {
                        72
                    } else {
                        MIN
                    };
                    self.right_width = requested.clamp(MIN, MAX.min((space - min_left).max(MIN)));
                    if left > 72 && space >= 2 * MIN {
                        self.left_width = library_width(left, space - self.right_width);
                    }
                }
            }
            _ => {}
        }
        self.fit(w, h);
    }
    pub fn restore_layout(&mut self) {
        if let Ok(bytes) = fs::read(engine::home().join("fenetre.json")) {
            if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                self.left_width = v["left"]
                    .as_i64()
                    .unwrap_or(420)
                    .clamp(MIN as i64, MAX as i64) as i32;
                self.right_width = v["right"].as_i64().unwrap_or(420).clamp(280, 420) as i32;
                self.expanded = v["expanded"].as_bool().unwrap_or(true);
                self.panel = v["panel"].as_bool().unwrap_or(true);
                self.immersive = v["immersive"].as_bool().unwrap_or(true);
                self.dense = v["dense"].as_bool().unwrap_or(false);
                self.list_mode = v["list"].as_bool().unwrap_or(false);
                self.guide.deferred = v["library_later"].as_bool().unwrap_or(false);
                self.options.restore(&v);
                self.apply_language();
                self.web.restore_source(&v);
                return;
            }
        }
        self.web.restore_source(&serde_json::Value::Null);
    }
    pub(crate) fn layout_value(&self) -> serde_json::Value {
        json!({
            "left": self.left_width,
            "right": self.right_width,
            "expanded": self.expanded,
            "panel": self.panel,
            "list": self.list_mode,
            "dense": self.dense,
            "immersive": self.immersive,
            "glass": self.options.glass,
            "pastel": self.options.pastel,
            "pastel_color": self.options.pastel_color,
            "waves":self.options.waves,
            "pastel_intensity": self.options.pastel_intensity,
            "follow_cover":self.options.follow_cover,
            "library_later": self.guide.deferred,
            "desktop_likes":self.web.saved_desktop,
            "offline_likes":!self.web.connected && self.web.local_likes(),
            "likes_fallback":self.web.fallback_enabled,
            "opacity": self.options.opacity,
            "blur": self.options.blur,
            "tint": self.options.tint,
            "zoom": self.options.zoom,
            "font": self.options.font,
            "language": crate::langue::code(self.options.language),
            "memory": self.options.memory,
            "updates": self.options.updates,
            "notify": self.options.notify,
            "show_now": self.options.show_now
        })
    }
    pub fn save_layout(&self) {
        if self.demo {
            return;
        }
        let v = self.layout_value();
        let _ = fs::create_dir_all(engine::home())
            .and_then(|_| fs::write(engine::home().join("fenetre.json"), v.to_string()));
    }
}

#[cfg(test)]
mod theme_tests {
    use super::App;
    use crate::preferences::{Options, Setting};

    #[test]
    fn intensity_is_saved_independently_of_glass_opacity() {
        let mut a = App::new(false);
        a.demo = true;
        a.options.opacity = 71;
        a.options.pastel = Some(0xffc7a6);
        a.options.pastel_intensity = 60;
        a.apply_option(Setting::FollowCover);
        a.apply_option(Setting::Intensity(80));
        let mut restored = Options::default();
        restored.restore(&a.layout_value());
        assert_eq!((restored.pastel_intensity, restored.opacity), (80, 71));
        assert!(restored.follow_cover);
        assert_eq!(restored.pastel, Some(0xffc7a6));
        a.act(crate::app::Action::Opacity, 0, None);
        assert_eq!(a.options.pastel_intensity, 80);
        a.apply_option(Setting::FollowCover);
        assert_eq!(crate::preferences::preview_pastel(&a), Some(0xffc7a6));
        restored.restore(&serde_json::json!({"pastel_intensity":92}));
        assert_eq!(restored.pastel_intensity, 100);
        assert!(!restored.follow_cover);
    }
    #[test]
    fn theme_switch_preserves_the_last_pastel_across_restarts() {
        let mut a = App::new(false);
        a.demo = true;
        a.options.glass_unavailable = false;
        a.options.glass = true;
        let mut restored = Options::default();
        let peach = 0xffc7a6;
        for (setting, glass, pastel) in [
            (Setting::Pastel(peach), true, Some(peach)),
            (Setting::Classic, false, Some(peach)),
            (Setting::Glass, true, Some(peach)),
            (Setting::TogglePastel, true, None),
            (Setting::TogglePastel, true, Some(peach)),
            (Setting::TogglePastel, true, None),
            (Setting::Classic, false, None),
        ] {
            a.apply_option(setting);
            restored.restore(&a.layout_value());
            assert_eq!(restored.glass, glass);
            assert_eq!(restored.pastel, pastel);
            assert_eq!(restored.pastel_color, peach);
        }
        a.apply_option(Setting::Reset);
        restored.restore(&a.layout_value());
        assert!(restored.glass && restored.pastel.is_none());
        assert_eq!(restored.pastel_color, Options::default().pastel_color);
    }
}

#[cfg(test)]
mod scroll_motion_tests {
    use super::Motion;

    fn motion() -> Motion {
        let mut m = Motion::default();
        m.limit(1000);
        m
    }

    #[test]
    fn lyric_transition_is_gradual_and_settles() {
        let mut m = Motion::default();
        m.limit(800);
        m.aim(70);
        m.lyric_step(160.);
        assert!((1..10).contains(&m.pos));
        for _ in 0..60 {
            let last = m.pos;
            m.lyric_step(12.);
            assert!((0..=6).contains(&(m.pos - last)));
        }
        assert_eq!(m.pos, 70);
    }
    #[test]
    fn variable_frame_intervals_preserve_motion() {
        let mut single = motion();
        let mut split = motion();
        single.aim(120);
        split.aim(120);
        single.advance(64.);
        for dt in [4., 13., 27., 12., 8.] {
            split.advance(dt);
        }
        assert_eq!(single.pos, split.pos);
        assert!((single.velocity - split.velocity).abs() < 1e-9);
        assert!((single.fraction - split.fraction).abs() < 1e-9);
    }

    #[test]
    fn reversing_discards_pending_distance_and_momentum() {
        let mut m = motion();
        m.jump(200);
        m.aim(480);
        m.advance(24.);
        let before = m.pos;
        m.aim(-120);
        assert_eq!(m.target, before - 120);
        m.advance(16.);
        assert!(m.pos < before);
        m.advance(1000.);
        assert_eq!(m.pos, before - 120);
        assert!(!m.advance(16.));
    }

    #[test]
    fn small_wheel_inputs_accumulate_without_rounding_up() {
        let mut m = motion();
        m.aim(1);
        assert!(m.advance(2.));
        assert_eq!(m.pos, 0);
        for _ in 1..120 {
            m.aim(1);
            m.advance(2.);
        }
        assert!(m.pos > 0 && m.pos < 120);
        m.advance(500.);
        assert_eq!(m.pos, 120);
    }

    #[test]
    fn resizing_and_large_deltas_respect_both_edges() {
        let mut m = motion();
        m.jump(900);
        m.aim(i32::MAX);
        assert_eq!(m.target, 1000);
        m.advance(16.);
        m.limit(850);
        assert_eq!((m.pos, m.target), (850, 850));
        assert!(!m.advance(16.));
        m.aim(i32::MIN);
        m.advance(2000.);
        assert_eq!((m.pos, m.target), (0, 0));
    }
}
