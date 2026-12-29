//! Mouvement du panneau gauche : le séparateur suit la souris, puis rejoint
//! sa place, et les cartes glissent quand le nombre de colonnes change.
use crate::sidebar::{Card, Layout};
use std::time::{Duration, Instant};

const TIME: Duration = Duration::from_millis(220);

#[derive(Clone, Copy)]
enum Width {
    Held(i32),
    /// Largeur de départ, début, avancement, et cartes déjà à l'arrivée.
    Glide(i32, Instant, f32, bool),
}
#[derive(Default)]
pub struct Slide {
    width: Option<Width>,
    cards: Option<(Vec<Card>, Instant, f32)>,
    /// Dernière disposition affichée, avec son défilement et son total.
    shown: Option<(Layout, i32, usize)>,
    restart: bool,
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn progress(since: Instant) -> f32 {
    since.elapsed().as_secs_f32() / TIME.as_secs_f32()
}
pub fn lerp(a: i32, b: i32, t: f32) -> i32 {
    (a as f32 + (b - a) as f32 * t).round() as i32
}

impl Slide {
    pub fn active(&self) -> bool {
        self.cards.is_some() || matches!(self.width, Some(Width::Glide(..)))
    }
    /// Largeur affichée, d'après celle du repos.
    pub fn width(&self, rest: i32) -> i32 {
        match self.width {
            None => rest,
            Some(Width::Held(w)) => w,
            Some(Width::Glide(from, _, t, _)) => lerp(from, rest, ease(t)),
        }
    }
    /// Les cartes visent tout de suite la largeur d'arrivée.
    pub fn direct(&self) -> bool {
        matches!(self.width, Some(Width::Glide(_, _, _, true)))
    }
    pub fn hold(&mut self, width: i32) {
        self.restart |= self.direct();
        self.width = Some(Width::Held(width));
    }
    pub fn release(&mut self) {
        if let Some(Width::Held(w)) = self.width {
            self.width = Some(Width::Glide(w, Instant::now(), 0., false));
        }
    }
    /// Ouverture ou fermeture par un bouton, depuis la largeur affichée.
    pub fn glide(&mut self, from: i32) {
        self.width = Some(Width::Glide(from, Instant::now(), 0., true));
        self.restart = true;
    }
    pub fn tick(&mut self, rest: i32) {
        if let Some(Width::Glide(from, since, t, _)) = &mut self.width {
            *t = progress(*since);
            if *t >= 1. || *from == rest {
                self.width = None;
            }
        }
        if let Some((_, since, t)) = &mut self.cards {
            *t = progress(*since);
            if *t >= 1. {
                self.cards = None;
            }
        }
    }
    /// À appeler une fois la nouvelle disposition connue, avant de la dessiner.
    pub fn settle(&mut self, layout: Layout, pos: i32, total: usize) {
        if let Some((old, old_pos, count)) = self.shown.take() {
            if self.restart || !old.same_flow(&layout) {
                let cards = (0..count)
                    .map(|i| self.card(i, old.place(i, old_pos)))
                    .collect();
                self.cards = Some((cards, Instant::now(), 0.));
            }
        }
        self.restart = false;
        self.shown = Some((layout, pos, total));
    }
    pub fn moving_cards(&self) -> bool {
        self.cards.is_some()
    }
    pub fn card(&self, i: usize, to: Card) -> Card {
        match &self.cards {
            Some((from, _, t)) => from.get(i).map_or(to, |from| from.toward(to, ease(*t))),
            None => to,
        }
    }
    #[cfg(test)]
    pub fn elapse(&mut self, ms: u64) {
        let d = Duration::from_millis(ms);
        if let Some(Width::Glide(_, since, _, _)) = &mut self.width {
            *since -= d;
        }
        if let Some((_, since, _)) = &mut self.cards {
            *since -= d;
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        app::{Action, App},
        layout::{Drag, Handle, Panes, INSET, MAX, MIN, RAIL},
        ui::Canvas,
    };

    const W: i32 = 1300;
    const H: i32 = 800;
    fn demo() -> App {
        let mut a = App::new(false);
        a.act(Action::Demo, 0, None);
        a.notice.clear();
        a.expanded = false;
        a.fit(W, H);
        a
    }
    fn left(a: &App) -> i32 {
        Panes::at(a, W, H).left - INSET
    }
    fn drag(a: &mut App, to: i32) {
        a.drag = Some(Drag {
            handle: Handle::Left,
            delta: 0,
        });
        a.resize(Handle::Left, to + INSET, W, H);
        a.slide.hold(to);
        a.fit(W, H);
    }

    #[test]
    fn divider_follows_the_pointer_then_settles() {
        for list in [false, true] {
            let mut a = demo();
            a.list_mode = list;
            for to in (RAIL..=MAX).chain((RAIL..=MAX).rev()) {
                drag(&mut a, to);
                assert_eq!(left(&a), to);
            }
            for (at, rest) in [(150, RAIL), (175, RAIL), (176, MIN), (230, MIN), (350, 350)] {
                drag(&mut a, at);
                a.drag = None;
                a.slide.release();
                let mut last = at;
                for _ in 0..60 {
                    a.slide.elapse(8);
                    a.fit(W, H);
                    let now = left(&a);
                    assert!((now - rest).abs() <= (last - rest).abs());
                    last = now;
                }
                assert_eq!(left(&a), rest);
                assert!(!a.slide.active());
            }
        }
    }

    #[test]
    fn every_window_width_keeps_its_panels_in_order() {
        for w in (790..1700).step_by(7) {
            for (panel, prefs) in [(false, false), (true, false), (true, true)] {
                let mut a = demo();
                a.panel = panel;
                if prefs {
                    a.view = crate::catalog::View::Preferences;
                }
                for to in [-40, 72, 120, 175, 176, 260, 300, 420, 900, 200, 100] {
                    a.resize(Handle::Left, to + INSET, w, H);
                    a.slide.hold(to);
                    a.fit(w, H);
                    let p = Panes::at(&a, w, H);
                    assert!((RAIL..=MAX).contains(&(p.left - INSET)));
                    assert!(p.end - p.left >= 300, "{w} {to}");
                    if !prefs && p.right > 0 {
                        assert!(p.right >= MIN && p.end - p.left >= crate::layout::MIDDLE);
                    }
                }
            }
        }
    }

    #[test]
    fn cards_never_jump() {
        let mut a = demo();
        let total = a.web.lists.items.len() + 1;
        let cards = |a: &App| {
            let l = crate::sidebar::Layout::new(a.cards_left(left(a) + INSET, W, H), H, a.list_mode);
            (0..total)
                .map(|i| a.slide.card(i, l.place(i, a.rail.pos)).corner())
                .collect::<Vec<_>>()
        };
        let mut last = cards(&a);
        let mut check = |a: &App| {
            let now = cards(a);
            for (i, (p, q)) in last.iter().zip(&now).enumerate().take(10) {
                let far = (0..3).map(|k| (p[k] - q[k]).abs()).max().unwrap();
                assert!(far <= 60, "carte {i} : {p:?} -> {q:?} à {}", left(a));
            }
            last = now;
        };
        for to in (RAIL..=MAX).chain((RAIL..=MAX).rev()) {
            drag(&mut a, to);
            check(&a);
            a.slide.elapse(8);
        }
        a.drag = None;
        a.slide.release();
        // Le bouton, y compris interrompu en plein mouvement.
        for _ in 0..3 {
            for steps in [40, 9, 40] {
                let from = left(&a);
                a.act(Action::Sidebar, 0, None);
                a.slide.glide(from);
                for _ in 0..steps {
                    a.fit(W, H);
                    check(&a);
                    a.slide.elapse(8);
                }
            }
        }
    }

    /// Images avec SILLAGE_RAIL, et temps de dessin.
    #[test]
    #[ignore = "Images et mesures du panneau gauche"]
    fn strip() {
        use crate::platform::sys::Graphics::Gdi::GdiFlush;
        let dir = std::path::PathBuf::from(std::env::var_os("SILLAGE_RAIL").expect("dossier"));
        crate::glass::enable(true);
        let frame = crate::render::Surface::new(W * 2, H * 2, |p| p.fill(0)).unwrap();
        for list in [false, true] {
            let mut a = demo();
            a.list_mode = list;
            let mut times = vec![];
            let mut shot = |a: &App, name: Option<String>| {
                let t = std::time::Instant::now();
                unsafe { std::slice::from_raw_parts_mut(frame.bits, (W * H * 4) as usize).fill(0) };
                let mut c = Canvas {
                    dc: frame.dc,
                    w: W,
                    h: H,
                    scale: 2.,
                    hits: vec![],
                    hover: None,
                };
                c.draw(a);
                unsafe { GdiFlush() };
                times.push(t.elapsed().as_micros());
                if let Some(name) = name {
                    let bits = unsafe {
                        std::slice::from_raw_parts(frame.bits.cast::<u8>(), (W * H * 16) as usize)
                    };
                    std::fs::write(dir.join(format!("{name}.bgra")), bits).unwrap();
                }
            };
            let mode = if list { "liste" } else { "grille" };
            for to in RAIL..=MAX {
                drag(&mut a, to);
                let keep = [72, 110, 138, 146, 170, 210, 250, 280, 408, 420].contains(&to);
                shot(&a, keep.then(|| format!("{mode}-{to}")));
                a.slide.elapse(8);
            }
            a.drag = None;
            a.act(Action::Sidebar, 0, None);
            a.slide.glide(MAX);
            for i in 0..30 {
                a.fit(W, H);
                shot(&a, (i % 4 == 0).then(|| format!("{mode}-bouton-{i:02}")));
                a.slide.elapse(8);
            }
            times.sort();
            println!(
                "{mode} : médiane {} p95 {} max {} µs",
                times[times.len() / 2],
                times[times.len() * 95 / 100],
                times.last().unwrap()
            );
        }
        crate::glass::enable(false);
    }
}
