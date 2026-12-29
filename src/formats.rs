//! Disposition du mini-lecteur : chaque élément a une place pour toute taille de
//! fenêtre, et passe d'une disposition à l'autre sans saut.
use std::time::{Duration, Instant};

/// Plus petite fenêtre du mini-lecteur.
pub const MIN: (i32, i32) = (176, 56);
/// En dessous de cette hauteur, tout tient sur une ligne.
pub const ROW: i32 = 112;
const TIME: Duration = Duration::from_millis(200);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Item {
    Cover,
    Mark,
    Name,
    Title,
    Artist,
    Bar,
    Before,
    After,
    Play,
    Prev,
    Next,
    Shuffle,
    Repeat,
    Like,
    Mute,
    Volume,
    Exit,
}
use Item::*;
pub const ITEMS: [Item; 17] = [
    Cover, Mark, Name, Title, Artist, Bar, Before, After, Play, Prev, Next, Shuffle, Repeat, Like,
    Mute, Volume, Exit,
];
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    /// Une seule ligne.
    Row,
    /// Pochette à gauche, sur toute la hauteur.
    Side,
    /// Petite fenêtre : pochette et titre, puis avancement et boutons.
    Block,
    Compact,
    Tall,
}
/// Coin haut gauche des textes, de la pochette et des barres ; centre des boutons.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Spot {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// Taille du texte ou de l'icône.
    pub size: i32,
    pub opacity: i32,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Plan {
    pub shape: Shape,
    width: i32,
    spots: [Spot; ITEMS.len()],
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

impl Plan {
    pub fn new(w: i32, h: i32, like: bool) -> Self {
        let shape = if h < ROW {
            Shape::Row
        } else if w < 304 {
            if h < 184 + w / 2 {
                Shape::Block
            } else {
                Shape::Tall
            }
        } else if h < 202 || w >= (h * 155 / 100).max(520) {
            Shape::Side
        } else if h < 332 {
            Shape::Compact
        } else {
            Shape::Tall
        };
        let mut p = Self {
            shape,
            width: w,
            spots: Default::default(),
        };
        match shape {
            Shape::Row => p.row(w, h, like),
            Shape::Side => p.side(w, h, like),
            Shape::Block => p.block(w, h, like),
            Shape::Compact | Shape::Tall => p.full(w, h, like),
        }
        p
    }
    pub fn at(&self, item: Item) -> Spot {
        self.spots[item as usize]
    }
    fn set(&mut self, item: Item, x: i32, y: i32, w: i32, h: i32, size: i32) {
        self.spots[item as usize] = Spot {
            x,
            y,
            w,
            h,
            size,
            opacity: 255,
        };
    }
    fn icon(&mut self, item: Item, x: i32, y: i32, size: i32) {
        self.set(item, x, y, 32, 32, size);
    }
    /// Avancement, entouré des durées quand la place le permet.
    fn progress(&mut self, x: i32, y: i32, w: i32, times: i32) {
        if times > 0 {
            self.set(Before, x, y - 10, times, 20, 12);
            self.set(After, x + w - times, y - 10, times, 20, 12);
        }
        self.set(Bar, x + times, y, w - 2 * times, 4, 0);
    }
    fn controls(&mut self, x: i32, y: i32, step: i32, play: i32, five: bool, size: i32) {
        self.set(Play, x, y, play, play, 0);
        self.icon(Prev, x - step, y, size);
        self.icon(Next, x + step, y, size);
        if five {
            self.icon(Shuffle, x - 2 * step, y, 17);
            self.icon(Repeat, x + 2 * step, y, 17);
        }
    }
    fn volume(&mut self, x: i32, y: i32, w: i32) {
        self.icon(Mute, x - 19, y, 15);
        self.set(Volume, x, y, w, 4, 0);
    }
    fn row(&mut self, w: i32, h: i32, like: bool) {
        // Les boutons arrivent un par un : place prise, puis largeur laissée au titre.
        let mut text = w - 114;
        let mut open = |needs: i32, left: i32, allowed: bool, more: &mut bool| {
            if !allowed {
                return false;
            }
            *more &= text - needs >= left;
            if *more {
                text -= needs;
            }
            *more
        };
        let mut more = true;
        let next = open(32, 76, true, &mut more);
        let mute = open(32, 76, true, &mut more);
        let prev = open(32, 78, true, &mut more);
        let like = open(32, 96, like, &mut more);
        let volume = open(76, 110, true, &mut more);
        let exit = open(34, 118, true, &mut more);
        let five = open(64, 130, true, &mut more);
        let cy = h / 2;
        let base = (h - 16).min(44);
        let n = (h - 16).min(base + (text - 96).max(0));
        text -= n - 44;
        self.set(Cover, 8, (h - n) / 2, n, n, 0);

        let mut right = w - 6;
        let mut place = |p: &mut Self, item, needs: i32, size| {
            right -= needs;
            p.icon(item, right + needs / 2, cy, size);
        };
        if exit {
            place(self, Exit, 34, 17);
        }
        if volume {
            place(self, Volume, 76, 0);
            let x = self.at(Volume).x - 38;
            self.set(Volume, x + 1, cy, 66, 4, 0);
        }
        if mute {
            place(self, Mute, 32, 17);
        }
        if five {
            place(self, Repeat, 32, 17);
        }
        if next {
            place(self, Next, 32, 17);
        }
        place(self, Play, 40, 0);
        let x = self.at(Play).x;
        self.set(Play, x, cy, 32, 32, 0);
        if prev {
            place(self, Prev, 32, 17);
        }
        if five {
            place(self, Shuffle, 32, 17);
        }
        if like {
            place(self, Like, 32, 20);
        }

        let x = 18 + n;
        let grow = (h - 60).clamp(0, 28);
        let (title, artist) = (13 + grow / 9, 12 + grow / 14);
        let y = (h - 44 - grow / 2) / 2;
        self.set(Title, x, y - 1, text, 19 + grow / 7, title);
        self.set(Artist, x, y + 16 + grow / 7, text, 17 + grow / 14, artist);
        self.progress(x, y + 39 + grow / 2, text, if text >= 240 { 46 } else { 0 });
    }
    fn side(&mut self, w: i32, h: i32, like: bool) {
        let grow = (h - ROW).min(220);
        let s = |a: i32, b: i32| a + (b - a) * grow / 220;
        let n = (h - 24).min(w * 36 / 100);
        self.set(Cover, 12, (h - n) / 2, n, n, 0);
        let x = 26 + n;
        let cw = w - x - 14;
        let (title, artist, play) = (s(14, 26), s(12, 16), s(36, 56));
        let (th, ah) = (title + 7, artist + 6);
        let (above, below) = (s(9, 20), s(12, 18));
        let y = (h - th - ah - above - below - play) / 2;
        // Le titre cède la place du bouton du coin tant qu'il est à sa hauteur.
        let corner = 32 * (44 - y).clamp(0, 20) / 20;
        self.icon(Exit, w - 25, 22, 17);
        let like = like && cw - corner - 35 >= 80;
        let text = cw - corner - if like { 35 } else { 0 };
        self.set(Title, x, y, text, th, title);
        self.set(Artist, x, y + th, text, ah, artist);
        if like {
            self.icon(Like, x + text + 19, y + (th + ah) / 2, 21);
        }
        let by = y + th + ah + above;
        self.progress(x, by, cw, if cw >= 240 { 48 } else { 0 });
        let step = (play / 2 + 18 + s(4, 20))
            .min((cw - 66) / 4)
            .max(play / 2 + 17);
        // Le son garde le bord droit : l'icône seule, puis son curseur.
        let five = cw >= 4 * step + 66;
        let half = if five { 2 } else { 1 } * step + 16;
        let bar = (cw / 6).clamp(64, 130);
        let volume = five && cw >= 2 * half + bar + 46;
        let cx = (cw / 2).min(cw - half - if volume { bar + 46 } else { 34 });
        let cy = by + below + play / 2;
        self.controls(x + cx, cy, step, play, five, 19);
        if volume {
            self.volume(x + cw - bar, cy, bar);
        } else {
            self.icon(Mute, x + cw - 14, cy, 17);
        }
    }
    fn block(&mut self, w: i32, h: i32, like: bool) {
        let most = w * 34 / 100;
        let volume = h - 104 >= most;
        let bottom = if volume { h - 28 } else { h };
        let n = (bottom - 76).min(most);
        let cover = 8 + (bottom - 74 - n) / 2;
        self.set(Cover, 12, cover, n, n, 0);
        let x = 22 + n;
        let mut text = w - x - 10;
        let mut open = |needs: i32, left: i32| {
            let fits = text - needs >= left;
            if fits {
                text -= needs;
            }
            fits
        };
        let exit = open(30, 74);
        let like = exit && like && open(34, 80);
        let y = cover + (n - 38) / 2;
        let cy = y + 19;
        self.set(Title, x, y, text, 20, 14);
        self.set(Artist, x, y + 20, text, 18, 12);
        if exit {
            self.icon(Exit, w - 23, cy, 17);
        }
        if like {
            self.icon(Like, w - 56, cy, 20);
        }
        let cy = bottom - 26;
        self.progress(12, cy - 30, w - 24, if w >= 240 { 46 } else { 0 });
        if volume {
            let five = w >= 200;
            let step = if five { ((w - 56) / 4).min(52) } else { 46 };
            self.controls(w / 2, cy, step, 36, five, 18);
            self.volume(42, h - 17, w - 56);
        } else {
            // Sans la ligne du volume, l'icône du son suit les boutons.
            let five = w >= 222;
            let gaps = if five { 5 } else { 3 };
            let step = ((w - 52) / gaps).min(46);
            let first = (w - gaps * step) / 2;
            let play = first + step * if five { 2 } else { 1 };
            self.controls(play, cy, step, 36, five, 18);
            self.icon(Mute, first + gaps * step, cy, 17);
        }
    }
    fn full(&mut self, w: i32, h: i32, like: bool) {
        // Sous 304 px de large, les marges se resserrent peu à peu.
        let tight = (304 - w).max(0);
        let t = |n: i32| n * tight / 128;
        if w >= 230 {
            self.set(Mark, 17, 14, 14, 16, 0);
        }
        let bar = 70;
        let vx = w - 54 - bar;
        if w >= 280 {
            self.set(Name, 40, 5, w - 210, 34, 14);
        }
        self.volume(vx, 22, bar);
        self.icon(Exit, w - 25, 22, 17);
        let compact = self.shape == Shape::Compact;
        let taken = if compact { 139 } else { 212 - t(22) };
        let n = if compact {
            (h - taken).clamp(54, 118).min(w / 3)
        } else {
            (h - taken).min(w - 32)
        };
        let base = (h - taken - n) / 2 + 43;
        self.set(Cover, if compact { 16 } else { (w - n) / 2 }, base, n, n, 0);
        let x = if compact { 30 + n } else { 16 };
        let y = if compact {
            base + (n - 48) / 2
        } else {
            base + n + 11
        };
        let right = w - 16;
        let text = right - x - if like { 35 } else { 0 };
        let size = if compact { 16 } else { 19 - t(3) };
        self.set(Title, x, y, text, 26, size);
        self.set(Artist, x, y + 26, text, 21, 14);
        if like {
            self.icon(Like, right - 13, y + 23, 21);
        }
        let cy = if compact { h - 38 } else { h - 47 + t(9) };
        let by = if compact { cy - 39 } else { cy - 53 + t(8) };
        if w >= 240 {
            self.set(Before, 14, by - 10, 46, 20, 12);
            self.set(After, w - 63, by - 10, 48, 20, 12);
            self.set(Bar, 62, by, w - 124, 4, 0);
        } else {
            self.set(Bar, 16, by, w - 32, 4, 0);
        }
        let five = w >= 200;
        let step = if five {
            ((w - 72 + t(24)) / 4).min(64)
        } else {
            46
        };
        let play = if compact { 42 } else { 48 - t(10) };
        self.controls(w / 2, cy, step, play, five, 19);
    }
    fn same_items(&self, o: &Self) -> bool {
        self.shape == o.shape
            && (self.spots.iter().zip(&o.spots)).all(|(a, b)| (a.opacity > 0) == (b.opacity > 0))
    }
}

struct Motion {
    from: Plan,
    /// Première disposition visée : l'écart avec `from` se résorbe.
    start: Plan,
    since: Instant,
    /// D'une forme à l'autre, le contenu s'efface puis revient à sa nouvelle place.
    across: bool,
}
impl Motion {
    fn progress(&self) -> f32 {
        self.since.elapsed().as_secs_f32() / TIME.as_secs_f32()
    }
    fn show(&self, to: &Plan) -> Plan {
        let t = self.progress();
        if t >= 1. {
            return *to;
        }
        let left = 1. - ease(t);
        let mix = |a: Spot, b: Spot, c: Spot| {
            let f = |a: i32, b: i32, c: i32| c + ((a - b) as f32 * left).round() as i32;
            // La cible bouge pendant le trajet : une taille reste entre le départ et l'arrivée.
            let g = |a: i32, b: i32, c: i32| f(a, b, c).clamp(a.min(c), a.max(c));
            Spot {
                x: f(a.x, b.x, c.x),
                y: f(a.y, b.y, c.y),
                w: g(a.w, b.w, c.w),
                h: g(a.h, b.h, c.h),
                size: g(a.size, b.size, c.size),
                opacity: c.opacity,
            }
        };
        let fade = |o: i32, k: f32| (o as f32 * k.clamp(0., 1.)) as i32;
        let mut p = *to;
        for (i, spot) in p.spots.iter_mut().enumerate() {
            let (a, b, c) = (self.from.spots[i], self.start.spots[i], to.spots[i]);
            *spot = if i == Cover as usize {
                mix(a, b, c)
            } else if self.across {
                if t < 0.4 {
                    Spot {
                        opacity: fade(a.opacity, 1. - t / 0.4),
                        ..a
                    }
                } else {
                    Spot {
                        opacity: fade(c.opacity, (t - 0.45) / 0.55),
                        ..c
                    }
                }
            } else if c.opacity == 0 {
                Spot {
                    x: a.x + to.width - self.from.width,
                    opacity: fade(a.opacity, 1. - t / 0.45),
                    ..a
                }
            } else {
                // Un nouveau venu apparaît directement à sa place.
                let mut s = if a.opacity == 0 || b.opacity == 0 {
                    c
                } else {
                    mix(a, b, c)
                };
                s.opacity = a.opacity + fade(c.opacity - a.opacity, (t - 0.4) / 0.6);
                s
            };
        }
        p
    }
}
#[derive(Default)]
pub struct Formats {
    target: Option<Plan>,
    motion: Option<Motion>,
}
impl Formats {
    pub fn moving(&self) -> bool {
        self.motion.is_some()
    }
    /// La fenêtre vient de changer d'un coup : rien à relier.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    pub fn show(&mut self, w: i32, h: i32, like: bool) -> Plan {
        let to = Plan::new(w, h, like);
        if self.motion.as_ref().is_some_and(|m| m.progress() >= 1.) {
            self.motion = None;
        }
        if let Some(old) = self.target.filter(|old| !old.same_items(&to)) {
            // Tant que l'ancien contenu s'efface, seule l'arrivée change.
            match &mut self.motion {
                Some(m) if m.across && m.progress() < 0.4 => {
                    let cover = m.show(&old).at(Cover);
                    m.from.spots[Cover as usize] = cover;
                    m.start = to;
                    let left = 1. - ease(m.progress());
                    let far = |a: i32, b: i32| b + ((a - b) as f32 / left).round() as i32;
                    let b = to.at(Cover);
                    let c = &mut m.from.spots[Cover as usize];
                    (c.x, c.y) = (far(cover.x, b.x), far(cover.y, b.y));
                    (c.w, c.h) = (far(cover.w, b.w).max(24), far(cover.h, b.h).max(24));
                }
                m => {
                    let from = m.as_ref().map_or(old, |m| m.show(&old));
                    *m = Some(Motion {
                        across: from.shape != to.shape,
                        from,
                        start: to,
                        since: Instant::now(),
                    });
                }
            }
        }
        self.target = Some(to);
        self.motion.as_ref().map_or(to, |m| m.show(&to))
    }
    #[cfg(test)]
    pub fn elapse(&mut self, ms: u64) {
        if let Some(m) = &mut self.motion {
            m.since -= Duration::from_millis(ms);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wider_or_taller_never_loses_a_button() {
        let buttons = [Play, Prev, Next, Like, Mute, Volume, Shuffle, Repeat, Exit];
        for h in MIN.1..ROW {
            let mut seen = [false; 9];
            for w in MIN.0..1600 {
                let p = Plan::new(w, h, true);
                for (seen, item) in seen.iter_mut().zip(buttons) {
                    let on = p.at(item).opacity > 0;
                    assert!(on || !*seen, "{item:?} {w} × {h}");
                    *seen = on;
                }
            }
            assert_eq!(seen, [true; 9]);
        }
        for w in MIN.0..1600 {
            let row = Plan::new(w, MIN.1, true);
            for h in MIN.1..ROW {
                let p = Plan::new(w, h, true);
                for item in buttons {
                    assert_eq!(
                        p.at(item).opacity,
                        row.at(item).opacity,
                        "{item:?} {w} × {h}"
                    );
                }
            }
        }
    }
    #[test]
    fn title_stays_readable() {
        for w in (MIN.0..700).chain([900, 1600, 2500]) {
            for h in (MIN.1..700).chain([900, 1400]) {
                for like in [false, true] {
                    let t = Plan::new(w, h, like).at(Title);
                    assert!(t.w >= if w < 222 { 62 } else { 76 }, "{} : {w} × {h}", t.w);
                    assert!((13..=26).contains(&t.size));
                }
            }
        }
    }
    /// Tirer un bord pixel par pixel ne fait jamais sauter un élément visible.
    #[test]
    fn dragging_an_edge_never_jumps() {
        let paths: Vec<Vec<(i32, i32)>> = vec![
            (MIN.0..1000).map(|w| (w, 60)).collect(),
            (MIN.0..1000).map(|w| (w, 150)).collect(),
            (MIN.0..1000).map(|w| (w, 260)).collect(),
            (MIN.1..700).map(|h| (180, h)).collect(),
            (MIN.1..700).map(|h| (336, h)).collect(),
            (MIN.1..700).map(|h| (900, h)).collect(),
        ];
        for path in paths {
            for path in [path.clone(), path.into_iter().rev().collect()] {
                let mut f = Formats::default();
                let mut old: Option<Plan> = None;
                for (w, h) in path {
                    f.elapse(8);
                    let p = f.show(w, h, true);
                    if let Some(old) = old {
                        for item in ITEMS {
                            let (a, b) = (old.at(item), p.at(item));
                            if a.opacity < 40 || b.opacity < 40 {
                                assert!((a.opacity - b.opacity).abs() < 90, "{item:?} {w} × {h}");
                                continue;
                            }
                            let far = [a.x - b.x, a.y - b.y, a.w - b.w, a.h - b.h]
                                .into_iter()
                                .map(i32::abs)
                                .max()
                                .unwrap();
                            assert!(far <= 26, "{item:?} {far} px : {w} × {h}");
                        }
                    }
                    old = Some(p);
                }
                f.elapse(300);
                f.show(1, 1, true);
            }
        }
    }
}
