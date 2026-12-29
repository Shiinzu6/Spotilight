//! Images et film du README, dessinés hors écran avec la bibliothèque de
//! démonstration : aucun compte, aucun vrai titre, rien de l'écran.
//!   SILLAGE_README=<dossier> SILLAGE_LANGUE=en cargo test film::images -- --ignored
//!   SILLAGE_FILM=<fichier> SILLAGE_LANGUE=en cargo test film::film -- --ignored
use crate::{
    app::{Action, App},
    panels::Pane,
    player::Item,
    preferences::Setting,
    render::Surface,
    ui::Canvas,
};
use std::io::Write;

const W: i32 = 1400;
const H: i32 = 860;
/// Le décor en points, fenêtre comprise.
const STAGE: (f32, f32) = (1600., 1000.);
const LEFT: f32 = 100.;
const TOP: f32 = 66.;
const LAVENDER: u32 = 0xb9a7ef;
type Rgb = [f32; 3];

const NAMES: &[(&str, &str)] = &[
    ("Lumière oblique", "Golden Hour Drive"),
    ("Studio Sillage", "Paper Lanterns"),
    ("Horizon rose", "Pink Horizon"),
    ("Marée basse", "Low Tide"),
    ("Maison Bleue", "The Blue House"),
    ("Courants", "Currents & Coast"),
    ("Verre dépoli", "Frosted Glass"),
    ("Éloi Martin", "Eli Marten"),
    ("En clair", "Plain Sight"),
    ("Au large", "Far Offshore"),
    ("Mira & Lune", "Mira & Moon"),
    ("La traversée", "The Crossing"),
    ("Équinoxe", "Equinox Road"),
    ("Atlas Nord", "Atlas North"),
    ("Lignes de fuite", "Vanishing Lines"),
    ("Soleil d’hiver", "Winter Sunlight"),
    ("Club Azur", "Azure Club"),
    ("Saisons", "Four Seasons"),
    ("Les heures mauves", "Violet Hours"),
    ("À contre-jour", "Backlit"),
    ("Nuit d’été", "August Night"),
    ("Fenêtres ouvertes", "Open Windows"),
    ("Bain de minuit", "Midnight Swim"),
    ("Léo Marin", "Leo Marlow"),
    ("Ici et ailleurs", "Here & Elsewhere"),
    ("Les îles", "Island Time"),
    ("Jonas Pierre", "Jonas Pike"),
    ("Plein sud", "Due South"),
    ("Première neige", "First Snow"),
    ("Alice et Rose", "Alice & Rose"),
    ("Azur", "Azure"),
];
const LINES: [[&str; 10]; 2] = [
    [
        "Les feux du port s’effacent au loin",
        "On a quitté le quai ce matin",
        "Le soir se plie dans le bleu de l’eau",
        "Et trace une route sous le bateau",
        "Garde la lumière encore un instant",
        "Chaque vague rentre à la maison",
        "La nuit est large, plus fort le vent",
        "Et l’on suit la même chanson",
        "Garde la lumière encore un instant",
        "Jusqu’au bord de l’horizon",
    ],
    [
        "The harbor lights are fading slow",
        "We left the shore an hour ago",
        "The evening folds into the sea",
        "And draws a golden road for me",
        "Hold the light a little longer",
        "Every wave is coming home",
        "The night is wide, the wind is stronger",
        "And no one here will sail alone",
        "Hold the light a little longer",
        "Until the morning finds the road",
    ],
];

fn english() -> bool {
    std::env::var("SILLAGE_LANGUE").is_ok_and(|l| l == "en")
}
fn demo(start: f32, step: f32) -> App {
    let mut a = App::new(false);
    a.installed = true;
    a.act(Action::Demo, 0, None);
    if english() {
        let tr = |s: &mut String| {
            if let Some((_, to)) = NAMES.iter().find(|(from, _)| from == s) {
                *s = (*to).into();
            }
        };
        let rename = |t: &mut Item| {
            tr(&mut t.name);
            tr(&mut t.artist);
            tr(&mut t.album);
        };
        rename(&mut a.player.item);
        a.player.queue.iter_mut().for_each(rename);
        a.player.history.iter_mut().for_each(rename);
        a.web.likes.items.iter_mut().for_each(rename);
        a.web.lists.items.iter_mut().for_each(rename);
    }
    a.notice.clear();
    a.options.memory = false;
    a.options.glass = true;
    a.options.glass_unavailable = false;
    a.options.pastel = None;
    a.options.pastel_intensity = 60;
    a.options.waves = crate::ripple::LIVE;
    crate::glass::enable(true);
    a.player.status = "playing".into();
    a.show_pane(Pane::Now);
    a.lyrics_tick();
    let sheet: String = LINES[usize::from(english())]
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let t = start + i as f32 * step;
            format!("[{:02}:{:05.2}]{l}\n", t as i32 / 60, t % 60.)
        })
        .collect();
    a.lyrics.demo_sheet(&sheet);
    a
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
fn rgb(c: u32) -> Rgb {
    [16, 8, 0].map(|s| (c >> s & 255) as f32)
}
/// Fond d'écran dessiné, assez doux pour servir aussi de fond flouté au verre.
struct Wall(Vec<Rgb>);
const TILE: (usize, usize) = (321, 201);
impl Wall {
    fn new() -> Self {
        let spots = [
            (0.05, 0.05, 0.55, 0x3b5bdb),
            (0.95, 0.00, 0.50, 0xc2559d),
            (0.00, 1.00, 0.55, 0x0e8f9c),
            (1.00, 0.95, 0.55, 0xf08a4b),
            (0.50, 0.45, 0.35, 0x5a3f9e),
        ];
        let mut all = Vec::with_capacity(TILE.0 * TILE.1);
        for j in 0..TILE.1 {
            for i in 0..TILE.0 {
                let x = i as f32 / (TILE.0 - 1) as f32;
                let y = j as f32 / (TILE.1 - 1) as f32;
                let (mut sum, mut total) = ([0.; 3], 0.);
                for (cx, cy, r, color) in spots {
                    let d = ((x - cx).powi(2) + ((y - cy) * 0.75).powi(2)) / (r * r);
                    let k = (-2.2 * d).exp() + 0.001;
                    let c = rgb(color);
                    for n in 0..3 {
                        sum[n] += c[n] * k;
                    }
                    total += k;
                }
                all.push(sum.map(|v| v / total));
            }
        }
        Self(all)
    }
    fn at(&self, x: f32, y: f32) -> Rgb {
        let x = (x / STAGE.0).clamp(0., 0.9999) * (TILE.0 - 1) as f32;
        let y = (y / STAGE.1).clamp(0., 0.9999) * (TILE.1 - 1) as f32;
        let (i, j) = (x as usize, y as usize);
        let (u, v) = (x - i as f32, y - j as f32);
        let k = j * TILE.0 + i;
        std::array::from_fn(|n| {
            let top = mix(self.0[k][n], self.0[k + 1][n], u);
            let low = mix(self.0[k + TILE.0][n], self.0[k + TILE.0 + 1][n], u);
            mix(top, low, v)
        })
    }
}
/// Distance signée au bord d'un rectangle arrondi, négative à l'intérieur.
fn round(x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let dx = (x - w / 2.).abs() - w / 2. + r;
    let dy = (y - h / 2.).abs() - h / 2. + r;
    (dx.max(0.).powi(2) + dy.max(0.).powi(2)).sqrt() + dx.max(dy).min(0.) - r
}
const ARROW: [(f32, f32); 7] = [
    (0., 0.),
    (0., 17.),
    (4., 13.2),
    (6.7, 19.4),
    (9.4, 18.2),
    (6.8, 12.2),
    (12.2, 12.2),
];
/// Distance signée à la flèche de la souris.
fn arrow(x: f32, y: f32) -> f32 {
    let (mut best, mut inside) = (f32::MAX, false);
    for i in 0..ARROW.len() {
        let (a, b) = (ARROW[i], ARROW[(i + 1) % ARROW.len()]);
        let (ex, ey) = (b.0 - a.0, b.1 - a.1);
        let (px, py) = (x - a.0, y - a.1);
        let t = ((px * ex + py * ey) / (ex * ex + ey * ey)).clamp(0., 1.);
        best = best.min((px - ex * t).hypot(py - ey * t));
        if (a.1 > y) != (b.1 > y) && x < ex * (y - a.1) / ey + a.0 {
            inside = !inside;
        }
    }
    if inside {
        -best
    } else {
        best
    }
}
#[derive(Clone, Copy)]
struct Camera {
    x: f32,
    y: f32,
    zoom: f32,
}
struct Shot<'a> {
    ui: &'a [u32],
    size: (i32, i32),
    glass: bool,
    camera: Camera,
    /// Position dans la fenêtre et taille de la flèche.
    mouse: Option<(f32, f32, f32)>,
}
/// Une image du décor : fond, ombre, fenêtre arrondie, boutons et souris.
fn compose(shot: &Shot, wall: &Wall, out: (usize, usize)) -> Vec<[u8; 3]> {
    let mut image = vec![[0u8; 3]; out.0 * out.1];
    let scale = shot.size.0 as f32 / W as f32;
    let veil = 0.25 + 0.7 * crate::glass::veil_alpha(40) as f32 / 255.;
    let step = STAGE.0 / shot.camera.zoom / out.0 as f32;
    let origin = (
        shot.camera.x - STAGE.0 / shot.camera.zoom / 2.,
        shot.camera.y - STAGE.1 / shot.camera.zoom / 2.,
    );
    let texel = |x: i32, y: i32| {
        let x = x.clamp(0, shot.size.0 - 1);
        let y = y.clamp(0, shot.size.1 - 1);
        shot.ui[(y * shot.size.0 + x) as usize]
    };
    let sample = |sx: f32, sy: f32| -> Rgb {
        let back = wall.at(sx, sy);
        let (x, y) = (sx - LEFT, sy - TOP);
        let edge = round(x, y, W as f32, H as f32, 16.);
        let far = round(x, y - 20., W as f32, H as f32, 16.).max(0.);
        let shade = 1. - 0.4 * (-(far / 42.).powi(2)).exp();
        let mut color = back.map(|v| v * shade);
        let cover = (0.5 - edge / step).clamp(0., 1.);
        if cover > 0. {
            let (u, v) = (x * scale - 0.5, y * scale - 0.5);
            let (i, j) = (u.floor(), v.floor());
            let (fu, fv) = (u - i, v - j);
            let (i, j) = (i as i32, j as i32);
            let mut c = [0.; 4];
            for (px, k) in [
                (texel(i, j), (1. - fu) * (1. - fv)),
                (texel(i + 1, j), fu * (1. - fv)),
                (texel(i, j + 1), (1. - fu) * fv),
                (texel(i + 1, j + 1), fu * fv),
            ] {
                for (n, s) in [16, 8, 0, 24].into_iter().enumerate() {
                    c[n] += (px >> s & 255) as f32 * k;
                }
            }
            let inv = if shot.glass { 1. - c[3] / 255. } else { 0. };
            let mut win: Rgb =
                std::array::from_fn(|n| c[n] + inv * (back[n] * (1. - veil) + 14. * veil));
            // Liseré clair des fenêtres sombres de macOS.
            let rim = (1. - (edge + 0.7).abs() / 0.9).max(0.) * 0.22;
            win = win.map(|v| mix(v, 255., rim));
            for (bx, tint) in [(24., 0xff5f57), (46., 0xfebc2e), (68., 0x28c840)] {
                let d = (x - bx).hypot(y - 31.) - 6.5;
                let k = (0.5 - d / step).clamp(0., 1.);
                let tint = rgb(tint);
                win = std::array::from_fn(|n| mix(win[n], tint[n], k));
            }
            color = std::array::from_fn(|n| mix(color[n], win[n], cover));
        }
        if let Some((mx, my, size)) = shot.mouse {
            let (ax, ay) = ((x - mx) / size, (y - my) / size);
            if (-3. ..16.).contains(&ax) && (-3. ..24.).contains(&ay) {
                let d = arrow(ax, ay);
                let px = step / size;
                let soft = (1. - (arrow(ax - 0.6, ay - 1.4) / 3.).max(0.)).max(0.) * 0.3;
                color = color.map(|v| v * (1. - soft));
                let white = (0.5 - (d - 1.1) / px).clamp(0., 1.);
                let black = (0.5 - d / px).clamp(0., 1.);
                color = color.map(|v| mix(mix(v, 255., white), 12., black));
            }
        }
        color
    };
    let rows = out.1.div_ceil(12);
    std::thread::scope(|threads| {
        for (n, part) in image.chunks_mut(rows * out.0).enumerate() {
            let sample = &sample;
            threads.spawn(move || {
                for (i, px) in part.iter_mut().enumerate() {
                    let (x, y) = (i % out.0, i / out.0 + n * rows);
                    let mut sum = [0.; 3];
                    for (dx, dy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                        let c = sample(
                            origin.0 + (x as f32 + dx) * step,
                            origin.1 + (y as f32 + dy) * step,
                        );
                        for k in 0..3 {
                            sum[k] += c[k] / 4.;
                        }
                    }
                    *px = sum.map(|v| v.round().clamp(0., 255.) as u8);
                }
            });
        }
    });
    image
}
fn ppm(path: &std::path::Path, image: &[[u8; 3]], size: (usize, usize)) {
    let mut file = format!("P6\n{} {}\n255\n", size.0, size.1).into_bytes();
    file.extend_from_slice(image.as_flattened());
    std::fs::write(path, file).unwrap();
}
const FULL: Camera = Camera {
    x: STAGE.0 / 2.,
    y: STAGE.1 / 2.,
    zoom: 1.,
};

#[test]
#[ignore = "Images du README"]
fn images() {
    let root = std::path::PathBuf::from(std::env::var_os("SILLAGE_README").expect("dossier"));
    let wall = Wall::new();
    for (name, glass, pastel, follow, lyrics) in [
        ("glass", true, None, false, false),
        ("pastel-lavender", true, Some(LAVENDER), false, false),
        ("pastel-mint", true, Some(0x9fe0c4), false, false),
        ("pastel-cover", true, Some(LAVENDER), true, false),
        ("classic", false, None, false, false),
        ("lyrics", true, Some(LAVENDER), true, true),
    ] {
        let mut a = demo(52., 6.);
        a.player.hold(74_000);
        a.options.glass = glass;
        a.options.pastel = pastel;
        a.options.follow_cover = follow;
        crate::glass::enable(glass);
        a.sync_pastel();
        a.cover_color.advance(1000.);
        if lyrics {
            a.show_pane(Pane::Lyrics);
            a.lyrics_large = true;
        }
        for _ in 0..4 {
            a.lyrics_tick();
            a.fit(W, H);
        }
        a.lyrics.follow();
        a.lyrics_tick();
        a.fit(W, H);
        let to = a.now_scroll.target;
        a.now_scroll.jump(to);
        for i in 0..240 {
            beat(i as f32 / 60.);
        }
        let frame = Surface::new(W * 2, H * 2, |px| px.fill(0)).unwrap();
        draw(&a, &frame, None);
        let shot = Shot {
            ui: pixels(&frame),
            size: (W * 2, H * 2),
            glass,
            camera: FULL,
            mouse: None,
        };
        let size = (1920, 1200);
        ppm(
            &root.join(format!("{name}.ppm")),
            &compose(&shot, &wall, size),
            size,
        );
        crate::glass::enable(false);
    }
}
/// Un morceau simulé à 112 battements par minute, pour animer la soie.
fn beat(t: f32) {
    let since = t % (60. / 112.);
    let kick = (-since * 9.).exp();
    let swell = 0.5 + 0.5 * (t * 0.9).sin();
    crate::ripple::film(
        0.30 + 0.22 * swell + 0.35 * kick,
        0.12 + 0.6 * kick,
        1. / 60.,
    );
}
fn draw(a: &App, frame: &Surface, hover: Option<Action>) -> Vec<crate::ui::Hit> {
    let data = unsafe { std::slice::from_raw_parts_mut(frame.bits, (frame.w * frame.h) as usize) };
    data.fill(0);
    let mut c = Canvas {
        dc: frame.dc,
        w: W,
        h: H,
        scale: frame.w as f32 / W as f32,
        hits: vec![],
        hover,
    };
    c.draw(a);
    c.suggestions(a);
    unsafe { crate::platform::sys::Graphics::Gdi::GdiFlush() };
    c.hits
}
fn pixels(frame: &Surface) -> &[u32] {
    unsafe { std::slice::from_raw_parts(frame.bits, (frame.w * frame.h) as usize) }
}

struct Film {
    app: App,
    wall: Wall,
    frame: Surface,
    hits: Vec<crate::ui::Hit>,
    file: std::io::BufWriter<std::fs::File>,
    size: (usize, usize),
    time: f32,
    mouse: (f32, f32),
    press: f32,
    down: bool,
    camera: [[f32; 2]; 3],
    aim: Camera,
}
impl Film {
    /// Une image à 60 par seconde.
    fn step(&mut self) {
        let ms = 1000. / 60.;
        self.time += 1. / 60.;
        let a = &mut self.app;
        a.player.hold(40_000 + (self.time * 1000.) as u64);
        a.lyrics_tick();
        a.sync_pastel();
        a.fit(W, H);
        a.page.advance(ms);
        a.rail.advance(ms);
        a.cover_color.advance(ms);
        a.lyrics.preview.lyric_step(ms);
        a.now_scroll.lyric_step(ms);
        beat(self.time);
        // Caméra et clic : ressorts sans rebond.
        let goal = [self.aim.x, self.aim.y, self.aim.zoom];
        for (axis, goal) in self.camera.iter_mut().zip(goal) {
            let omega = 4.6;
            let pull = omega * omega * (goal - axis[0]) - 2. * omega * axis[1];
            axis[1] += pull / 60.;
            axis[0] += axis[1] / 60.;
        }
        self.press += (f32::from(u8::from(self.down)) - self.press) * 0.35;
        let (x, y) = ((self.mouse.0 * 2.) as i32, (self.mouse.1 * 2.) as i32);
        let hover = self
            .hits
            .iter()
            .rev()
            .find(|h| h.hit(x, y))
            .map(|h| h.action);
        self.hits = draw(&self.app, &self.frame, hover);
        let zoom = self.camera[2][0].max(1.);
        let (vw, vh) = (STAGE.0 / zoom / 2., STAGE.1 / zoom / 2.);
        let shot = Shot {
            ui: pixels(&self.frame),
            size: (W * 2, H * 2),
            glass: true,
            camera: Camera {
                x: self.camera[0][0].clamp(vw, STAGE.0 - vw),
                y: self.camera[1][0].clamp(vh, STAGE.1 - vh),
                zoom,
            },
            mouse: Some((self.mouse.0, self.mouse.1, 1.5 - 0.22 * self.press)),
        };
        let image = compose(&shot, &self.wall, self.size);
        self.file.write_all(image.as_flattened()).unwrap();
    }
    fn wait(&mut self, s: f32) {
        for _ in 0..(s * 60.) as usize {
            self.step();
        }
    }
    /// Cadre un point de la fenêtre.
    fn look(&mut self, x: f32, y: f32, zoom: f32) {
        self.aim = Camera {
            x: LEFT + x,
            y: TOP + y,
            zoom,
        };
    }
    fn wide(&mut self) {
        self.aim = FULL;
    }
    fn place(&self, action: Action) -> (f32, f32) {
        let r = self
            .hits
            .iter()
            .rev()
            .find(|h| h.action == action)
            .unwrap_or_else(|| panic!("{action:?} absent à {:.1} s", self.time))
            .rect;
        (
            (r.left + r.right) as f32 / 4.,
            (r.top + r.bottom) as f32 / 4.,
        )
    }
    fn glide(&mut self, to: (f32, f32), s: f32) {
        let from = self.mouse;
        let n = (s * 60.) as usize;
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let k = t * t * t * (t * (t * 6. - 15.) + 10.);
            let bend = (k * std::f32::consts::PI).sin() * 0.05;
            let (dx, dy) = (to.0 - from.0, to.1 - from.1);
            self.mouse = (from.0 + dx * k - dy * bend, from.1 + dy * k + dx * bend);
            self.step();
        }
    }
    fn tap(&mut self, action: Action) {
        self.down = true;
        self.wait(0.1);
        self.app.act(action, 0, None);
        self.app.notice.clear();
        self.down = false;
        self.wait(0.12);
    }
    fn click(&mut self, action: Action, s: f32) {
        let to = self.place(action);
        self.glide(to, s);
        self.tap(action);
    }
}

#[test]
#[ignore = "Film du README"]
fn film() {
    let path = std::env::var_os("SILLAGE_FILM").expect("fichier");
    let size = (1600, 1000);
    let mut f = Film {
        app: demo(41., 2.7),
        wall: Wall::new(),
        frame: Surface::new(W * 2, H * 2, |px| px.fill(0)).unwrap(),
        hits: vec![],
        file: std::io::BufWriter::new(std::fs::File::create(path).unwrap()),
        size,
        time: 0.,
        mouse: (760., 640.),
        press: 0.,
        down: false,
        camera: [[FULL.x, 0.], [FULL.y, 0.], [1., 0.]],
        aim: FULL,
    };
    for i in 0..240 {
        beat(i as f32 / 60.);
    }
    f.wait(1.0);
    // Recherche.
    f.look(700., 200., 1.55);
    f.click(Action::Global, 0.8);
    f.wait(0.25);
    for c in if english() { "mi" } else { "ma" }.chars() {
        f.app.edit(&c.to_string());
        f.wait(0.22);
    }
    f.app.submit();
    f.app.online_tick();
    f.wait(0.9);
    let first = f.place(Action::SuggestPlay(0));
    f.glide(first, 0.7);
    f.wait(0.6);
    f.app.clear_global();
    f.app.act(Action::CloseMenu, 0, None);
    // Couleurs, dans les Préférences.
    f.look(1150., 240., 1.3);
    f.click(Action::ProfileMenu, 0.7);
    f.wait(0.25);
    f.click(Action::Preferences, 0.45);
    f.look(700., 430., 1.5);
    f.wait(0.4);
    let toggle = Action::Adjust(Setting::TogglePastel);
    for _ in 0..12 {
        if f.hits
            .iter()
            .any(|h| h.action == toggle && h.rect.top > 400 && h.rect.bottom < 1000)
        {
            break;
        }
        f.app.page.aim(70);
        f.wait(0.05);
    }
    f.wait(0.3);
    f.click(toggle, 0.6);
    f.wait(0.5);
    let hue = f
        .hits
        .iter()
        .find(|h| h.action == Action::PastelHue)
        .unwrap()
        .rect;
    let (x0, x1) = (hue.left as f32 / 2. + 12., hue.right as f32 / 2. - 12.);
    let y = (hue.top + hue.bottom) as f32 / 4.;
    f.glide((mix(x0, x1, 0.72), y), 0.5);
    f.down = true;
    for i in 0..=130 {
        let t = i as f32 / 130.;
        let k = 0.72 - 0.62 * (0.5 - 0.5 * (t * std::f32::consts::PI).cos());
        f.mouse.0 = mix(x0, x1, k);
        f.app.act(Action::PastelHue, (k * 360.) as u64, None);
        f.step();
    }
    f.down = false;
    f.wait(0.2);
    f.click(Action::Adjust(Setting::FollowCover), 0.6);
    f.wait(0.5);
    f.wide();
    f.click(Action::Go(crate::catalog::View::Likes), 0.9);
    f.wait(0.9);
    // Paroles.
    f.look(1200., 560., 1.45);
    f.click(Action::FullPreview, 0.9);
    f.app.lyrics.follow();
    f.look(700., 400., 1.08);
    f.glide((1330., 760.), 1.2);
    f.wait(3.6);
    f.wide();
    f.click(Action::ExpandLyrics, 0.7);
    f.wait(1.3);
    f.file.flush().unwrap();
    println!("film : {:.1} s", f.time);
}
