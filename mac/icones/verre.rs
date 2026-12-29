use std::io::Write;
type P = [f32; 3];
type V = [f32; 2];
const M: usize = 1024;
fn dot(a: P, b: P) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn add(a: P, b: P, t: f32) -> P {
    [a[0] + b[0] * t, a[1] + b[1] * t, a[2] + b[2] * t]
}
fn nrm(a: P) -> P {
    let l = dot(a, a).sqrt().max(1e-9);
    [a[0] / l, a[1] / l, a[2] / l]
}
fn cl(v: f32) -> f32 {
    v.clamp(0., 1.)
}
fn ss(a: f32, b: f32, x: f32) -> f32 {
    let t = cl((x - a) / (b - a));
    t * t * (3. - 2. * t)
}
fn mix(a: P, b: P, t: f32) -> P {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}
// Couleurs en lumière linéaire.
fn hx(c: u32) -> P {
    let f = |v: u32| (v as f32 / 255.).powf(2.2);
    [f((c >> 16) & 255), f((c >> 8) & 255), f(c & 255)]
}
fn seg(p: V, a: V, b: V) -> f32 {
    let (pa, ba) = ([p[0] - a[0], p[1] - a[1]], [b[0] - a[0], b[1] - a[1]]);
    let h = cl((pa[0] * ba[0] + pa[1] * ba[1]) / (ba[0] * ba[0] + ba[1] * ba[1]).max(1e-6));
    (pa[0] - ba[0] * h).hypot(pa[1] - ba[1] * h)
}
fn poly(p: V, v: &[V]) -> f32 {
    let mut d = f32::MAX;
    let mut s = 1f32;
    let n = v.len();
    for i in 0..n {
        let (a, b) = (v[i], v[(i + n - 1) % n]);
        d = d.min(seg(p, a, b));
        let c = [
            p[1] >= a[1],
            p[1] < b[1],
            (b[0] - a[0]) * (p[1] - a[1]) > (b[1] - a[1]) * (p[0] - a[0]),
        ];
        if c == [true; 3] || c == [false; 3] {
            s = -s
        }
    }
    s * d
}
/// Distance à une courbe, ou à la surface `dans` qu'elle entoure, rangée dans une grille
/// puis lue par B-spline cubique : normales continues, donc reflets sans facettes.
#[derive(Clone, Default)]
struct Trait {
    g: Vec<f32>,
}
const G: usize = 512;
impl Trait {
    fn new(pts: &[V], dans: impl Fn(V) -> bool + Sync) -> Self {
        let mut g = vec![0f32; G * G];
        std::thread::scope(|sc| {
            for (t, row) in g.chunks_mut(G * 16).enumerate() {
                let dans = &dans;
                sc.spawn(move || {
                    for (i, o) in row.iter_mut().enumerate() {
                        let p = [(i % G) as f32 * 2. + 1., (t * 16 + i / G) as f32 * 2. + 1.];
                        *o = if dans(p) {
                            0.
                        } else {
                            pts.iter()
                                .fold(f32::MAX, |d, q| d.min((p[0] - q[0]).hypot(p[1] - q[1])))
                        };
                    }
                });
            }
        });
        Self { g }
    }
    fn at(&self, p: V) -> f32 {
        let c = [p[0].clamp(4., 1019.), p[1].clamp(4., 1019.)];
        let (x, y) = ((c[0] - 1.) / 2., (c[1] - 1.) / 2.);
        let (i, j) = (x as usize, y as usize);
        let w = |t: f32| {
            let u = 1. - t;
            [
                u * u * u / 6.,
                (3. * t * t * t - 6. * t * t + 4.) / 6.,
                (3. * u * u * u - 6. * u * u + 4.) / 6.,
                t * t * t / 6.,
            ]
        };
        let (a, b) = (w(x - i as f32), w(y - j as f32));
        let mut v = 0.;
        for (m, wy) in b.iter().enumerate() {
            let l = &self.g[(j + m - 1) * G + i - 1..][..4];
            v += wy * (l[0] * a[0] + l[1] * a[1] + l[2] * a[2] + l[3] * a[3]);
        }
        v + (p[0] - c[0]).hypot(p[1] - c[1])
    }
}
/// S : une moitié en courbes de Bézier, l'autre par symétrie autour du centre.
fn lettre_s(e: f32, l: f32, bout: f32) -> Vec<V> {
    let k = [
        [118. * l, -150. + bout],
        [92. * l, -192. + bout * 0.3],
        [52. * l, -212.],
        [0., -212.],
        [-72. * l, -212.],
        [-126. * l, -170.],
        [-126. * l, -110.],
        [-126. * l, -38.],
        [-58. * l, -20.],
        [0., 0.],
    ];
    let mut o = vec![];
    for c in 0..3 {
        for i in 0..400 {
            let t = i as f32 / 400.;
            let u = 1. - t;
            let b = [u * u * u, 3. * u * u * t, 3. * u * t * t, t * t * t];
            let q = (0..4).fold([0.; 2], |q: V, i| {
                [q[0] + b[i] * k[c * 3 + i][0], q[1] + b[i] * k[c * 3 + i][1]]
            });
            o.push([512. + q[0] * e, 512. + q[1] * e]);
            o.push([512. - q[0] * e, 512. - q[1] * e]);
        }
    }
    o.push([512., 512.]);
    o
}
/// Onde : bords haut et bas de son cœur en x, plus épais au milieu. L'arrondi vient de `ray`.
fn onde(x: f32, e: f32, larg: f32, amp: f32, tours: f32, gonfle: f32) -> V {
    let t = (x - 512.) / (larg * e);
    let y = 512. + (t * tours * std::f32::consts::PI).sin() * amp * e;
    let g = gonfle * e * (t * std::f32::consts::FRAC_PI_2).cos().powi(2);
    [y - g, y + g]
}
fn squircle(p: V) -> f32 {
    let q = [(p[0] - 512.).abs() - 212., (p[1] - 512.).abs() - 212.];
    let (a, b) = (q[0].max(0.), q[1].max(0.));
    (a.powf(2.3) + b.powf(2.3)).powf(1. / 2.3) + q[0].max(q[1]).min(0.) - 200.
}
#[derive(Clone)]
struct Scene {
    shape: u8,
    pal: u8,
    /// Couleurs vues dans le verre (d'ordinaire celles du fond) et leur éclat.
    pal2: u8,
    eclat: f32,
    h: f32,
    rr: f32,
    lift: f32,
    ior: f32,
    disp: f32,
    /// Échelle de la forme et arrondi de ses coins (triangle) ou demi-épaisseur (anneau).
    ech: f32,
    ray: f32,
    /// Décalage horizontal du triangle.
    dx: f32,
    /// Clarté minimale du fond vu à travers le verre.
    ombre: f32,
    /// Part de blanc dans le verre, en haut et en bas de la forme.
    lait: f32,
    lait2: f32,
    voile: f32,
    ciel: f32,
    /// Part du lait retirée sur la tranche : bord de verre clair autour d'un cœur blanc.
    bord: f32,
    trait_: Trait,
    /// Photons lancés par fil d'exécution (14 fils).
    photons: usize,
}
impl Scene {
    fn flat(&self, p: V) -> f32 {
        match self.shape {
            1 => {
                let v = |x: f32, y: f32| {
                    [
                        512. + (x - 512.) * self.ech + self.dx,
                        512. + (y - 512.) * self.ech,
                    ]
                };
                poly(p, &[v(428., 372.), v(428., 652.), v(668., 512.)]) - self.ray
            }
            _ => self.trait_.at(p) - self.ray,
        }
    }
    fn d(&self, p: P) -> f32 {
        let f = self.flat([p[0], p[1]]);
        let z = (p[2] - self.lift - self.h).abs();
        let q = [f + self.rr, z - self.h + self.rr];
        q[0].max(0.).hypot(q[1].max(0.)) + q[0].max(q[1]).min(0.) - self.rr
    }
    fn n(&self, p: P) -> P {
        let e = 0.35;
        let k = [[1., -1., -1.], [-1., -1., 1.], [-1., 1., -1.], [1., 1., 1.]];
        let mut o = [0.; 3];
        for v in k {
            let d = self.d(add(p, v, e));
            o = add(o, v, d)
        }
        nrm(o)
    }
    fn march(&self, o: P, d: P, s: f32) -> Option<P> {
        let mut t = 0.;
        for _ in 0..220 {
            let p = add(o, d, t);
            let v = self.d(p) * s;
            if v < 0.02 && t > 0. {
                return Some(p);
            }
            t += v.max(0.03);
            if p[2] < 0. || p[2] > self.lift + 2. * self.h + 60. || t > 2600. {
                return None;
            }
        }
        None
    }
    fn paper(&self, p: V) -> P {
        self.teinte(p, self.pal)
    }
    fn teinte(&self, p: V, pal: u8) -> P {
        let (x, y) = ((p[0] - 100.) / 824., (p[1] - 100.) / 824.);
        let blob = |cx: f32, cy: f32, r: f32| {
            let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() / r;
            (-d * d * 1.6).exp()
        };
        let v: &[(u32, f32, f32, f32)] = match pal {
            0 => &[
                (0x5a2cf0, 0.5, 0.5, 9.),
                (0x25a8ff, 0.05, 0.05, 0.62),
                (0xff3f9a, 1.0, 0.95, 0.62),
            ],
            1 => &[
                (0xff4a4a, 0.5, 0.5, 9.),
                (0xffbd2e, 0.05, 0.02, 0.66),
                (0xd22bd0, 1.0, 1.0, 0.62),
            ],
            // Fonds profonds des motifs clairs : nuit, violet, noir, braise.
            3 => &[
                (0x0a1f8f, 0.5, 0.5, 9.),
                (0x2f6bff, 0.30, 0.0, 0.62),
                (0x050b45, 0.75, 1.05, 0.60),
            ],
            4 => &[
                (0x5a17c4, 0.5, 0.5, 9.),
                (0x9a4bff, 0.25, 0.0, 0.62),
                (0x2a0777, 0.80, 1.05, 0.62),
            ],
            5 => &[
                (0x0c0c12, 0.5, 0.5, 9.),
                (0x34343f, 0.35, -0.05, 0.60),
                (0x020204, 0.7, 1.05, 0.60),
            ],
            6 => &[
                (0xd8330c, 0.5, 0.5, 9.),
                (0xff7a1f, 0.25, 0.0, 0.62),
                (0x7d0a12, 0.80, 1.05, 0.62),
            ],
            _ => &[
                (0x0b1a6b, 0.5, 0.5, 9.),
                (0x12c2ff, 0.12, 0.90, 0.52),
                (0x5b3bff, 0.85, 0.15, 0.55),
                (0xff4fa0, 0.98, 0.80, 0.42),
                (0x0a5bff, 0.15, 0.20, 0.50),
            ],
        };
        let mut c = [0.; 3];
        for &(h, a, b, r) in v {
            let k = if r > 5. { 1. } else { blob(a, b, r) };
            c = mix(c, hx(h), k * 0.96)
        }
        c
    }
    fn env(&self, d: P) -> P {
        // d pointe vers le ciel : studio avec deux boîtes à lumière.
        let z = d[2].max(0.02);
        let (u, v) = (d[0] / z, d[1] / z);
        let bx = |cu: f32, cv: f32, w: f32, h: f32, s: f32| {
            ss(w + s, w - s, (u - cu).abs()) * ss(h + s, h - s, (v - cv).abs())
        };
        let side = self.teinte([512. + d[0] * 620., 512. + d[1] * 620.], self.pal2);
        let mut c = mix(
            [side[0] * 1.5, side[1] * 1.5, side[2] * 1.5],
            [1.; 3],
            0.24 + 0.34 * cl(-d[1]),
        );
        c = add(c, [1., 0.99, 0.97], 7. * bx(-0.5, -1.5, 1.0, 0.42, 0.10));
        c = add(c, [0.95, 0.97, 1.], 3.2 * bx(1.0, 1.9, 1.1, 0.30, 0.14));
        c
    }
}
fn refract(d: P, n: P, e: f32) -> Option<P> {
    let c = -dot(d, n);
    let k = 1. - e * e * (1. - c * c);
    if k < 0. {
        None
    } else {
        let mut r = [0.; 3];
        for i in 0..3 {
            r[i] = e * d[i] + (e * c - k.sqrt()) * n[i]
        }
        Some(nrm(r))
    }
}
fn reflect(d: P, n: P) -> P {
    add(d, n, -2. * dot(d, n))
}
fn fres(c: f32, n: f32) -> f32 {
    let r = ((n - 1.) / (n + 1.)).powi(2);
    r + (1. - r) * (1. - c.abs()).max(0.).powi(5)
}
enum End {
    Paper(V, f32),
    Sky(P, f32),
}
/// Trajet à travers le verre depuis un point d'entrée, avec réflexions totales.
fn through(s: &Scene, p: P, d: P, n: P, ior: f32) -> (End, f32) {
    let mut d = refract(d, n, 1. / ior).unwrap_or(d);
    let mut o = add(p, n, -0.6);
    let mut len = 0.;
    let mut w = 1.;
    for _ in 0..7 {
        let Some(q) = s.march(o, d, -1.) else { break };
        len += ((q[0] - o[0]).powi(2) + (q[1] - o[1]).powi(2) + (q[2] - o[2]).powi(2)).sqrt();
        let m = s.n(q);
        let i = [-m[0], -m[1], -m[2]];
        if let Some(r) = refract(d, i, ior) {
            w *= 1. - fres(dot(r, m), ior);
            let o2 = add(q, m, 0.8);
            if let Some(h) = s.march(o2, r, 1.) {
                // rentre dans une autre partie de la forme
                let k = s.n(h);
                if let Some(r2) = refract(r, k, 1. / ior) {
                    d = r2;
                    o = add(h, k, -0.6);
                    continue;
                }
            }
            if r[2] < 0. {
                let t = -o2[2] / r[2];
                return (End::Paper([o2[0] + r[0] * t, o2[1] + r[1] * t], w), len);
            }
            return (End::Sky(r, w), len);
        }
        d = reflect(d, m);
        o = add(q, m, -0.6)
    }
    (End::Sky(d, w * 0.8), len)
}
struct Rng(u32);
impl Rng {
    fn f(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / 16777216.
    }
}
const LM: usize = 512;
fn light(s: &Scene) -> Vec<P> {
    let th = 14;
    let per = s.photons;
    let maps: Vec<Vec<P>> = std::thread::scope(|sc| {
        let hs: Vec<_> = (0..th)
            .map(|t| {
                sc.spawn(move || {
                    let mut g = vec![[0f32; 3]; LM * LM];
                    let mut r = Rng(7919 * (t as u32 + 3));
                    let top = s.lift + 2. * s.h + 2.;
                    for _ in 0..per {
                        let (a, b) = (r.f() + r.f() - 1., r.f() + r.f() - 1.);
                        let d = nrm([0.13 + a * 0.20, 0.34 + b * 0.20, -1.]);
                        let g0 = [r.f() * 1224. - 100., r.f() * 1224. - 100.];
                        let k = top / (-d[2]);
                        let o = [g0[0] - d[0] * k, g0[1] - d[1] * k, top];
                        let mut put = |q: V, c: usize, w: f32| {
                            let (x, y) = (q[0] * LM as f32 / 1024., q[1] * LM as f32 / 1024.);
                            if x >= 0. && y >= 0. && x < LM as f32 && y < LM as f32 {
                                g[y as usize * LM + x as usize][c] += w
                            }
                        };
                        match s.march(o, d, 1.) {
                            None => {
                                for c in 0..3 {
                                    put(g0, c, 1.)
                                }
                            }
                            Some(p) => {
                                let n = s.n(p);
                                let f = fres(dot(d, n), s.ior);
                                for c in 0..3 {
                                    let i = s.ior + s.disp * (c as f32 - 1.);
                                    if let (End::Paper(q, w), l) = through(s, p, d, n, i) {
                                        put(q, c, w * (1. - f) * (-l * 0.0004).exp())
                                    }
                                }
                            }
                        }
                    }
                    g
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let norm = (LM * LM) as f32 * (1224. * 1224.) / (1024. * 1024.) / (per * th) as f32;
    let mut a = vec![[0f32; 3]; LM * LM];
    for m in &maps {
        for (i, v) in m.iter().enumerate() {
            for c in 0..3 {
                a[i][c] += v[c] * norm
            }
        }
    }
    for _ in 0..3 {
        for pass in 0..2 {
            let o = a.clone();
            for y in 0..LM {
                for x in 0..LM {
                    let mut z = [0.; 3];
                    for k in -2i32..=2 {
                        let (i, j) = if pass == 0 {
                            ((x as i32 + k).clamp(0, LM as i32 - 1), y as i32)
                        } else {
                            (x as i32, (y as i32 + k).clamp(0, LM as i32 - 1))
                        };
                        z = add(z, o[j as usize * LM + i as usize], 0.2)
                    }
                    a[y * LM + x] = z
                }
            }
        }
    }
    a
}
fn samp(m: &[P], p: V) -> P {
    let (x, y) = (
        (p[0] / 2. - 0.5).clamp(0., LM as f32 - 1.01),
        (p[1] / 2. - 0.5).clamp(0., LM as f32 - 1.01),
    );
    let (i, j) = (x as usize, y as usize);
    mix(
        mix(m[j * LM + i], m[j * LM + i + 1], x - i as f32),
        mix(m[(j + 1) * LM + i], m[(j + 1) * LM + i + 1], x - i as f32),
        y - j as f32,
    )
}
fn floor(m: &[P], p: V, base: f32, c: P) -> P {
    let mut l = samp(m, p);
    for v in &mut l {
        let e = *v - 1.;
        *v = 1. + e * ss(0.02, 0.10, e.abs())
    }
    let mut o = [0.; 3];
    for i in 0..3 {
        o[i] = c[i] * (base + (1. - base) * l[i].min(1.) + 0.75 * (l[i] - 1.).max(0.))
            + 0.11 * (l[i] - 1.).max(0.)
    }
    o
}
fn shade(s: &Scene, m: &[P], x: f32, y: f32) -> P {
    let d = [0., 0., -1.];
    let o = [x, y, s.lift + 2. * s.h + 50.];
    let Some(p) = s.march(o, d, 1.) else {
        return floor(m, [x, y], 0.58, s.paper([x, y]));
    };
    let n = s.n(p);
    let f = fres(dot(d, n), s.ior);
    let r = s.env(reflect(d, n));
    let tint = s.teinte([x, y], s.pal2);
    let lait = s.lait + (s.lait2 - s.lait) * ss(250., 780., y);
    let lait = lait * (1. - s.bord * (1. - ss(0.25, 0.95, n[2])));
    let (mut c, mut v, mut part) = ([0.; 3], [0.; 3], 0.);
    for i in 0..3 {
        let (e, l) = through(s, p, d, n, s.ior + s.disp * (i as f32 - 1.));
        let u = match e {
            End::Paper(q, w) => floor(m, q, s.ombre, s.teinte(q, s.pal2))[i] * w * s.eclat,
            End::Sky(q, w) => s.env([q[0], q[1], q[2].abs()])[i] * w * s.ciel,
        };
        part += u / tint[i].max(0.02) / 3.;
        v[i] = (u + (1. - u) * lait) * (-l * [0.00035, 0.00022, 0.00012][i]).exp();
    }
    // Voile blanc dans les zones claires, teinté dans l'ombre : sinon l'ombre tourne au gris.
    let clair = ss(0.65, 0.95, part);
    for i in 0..3 {
        let voile = s.voile * (1.5 * tint[i] * (1. - clair) + clair);
        c[i] = v[i] * (1. - f) * 1.06 + voile + r[i] * f * 1.15
    }
    c
}
fn tone(v: f32) -> f32 {
    let v = v.max(0.);
    let v = if v > 0.75 {
        0.75 + 0.25 * (1. - (-(v - 0.75) / 0.25).exp())
    } else {
        v
    };
    v.powf(1. / 2.2)
}
fn png(px: &[u8], n: usize, name: &str) {
    let mut raw = vec![];
    for y in 0..n {
        raw.push(0);
        raw.extend(&px[y * n * 4..(y + 1) * n * 4])
    }
    let mut t = [0u32; 256];
    for i in 0..256 {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 == 1 { 0xedb88320 ^ (c >> 1) } else { c >> 1 }
        }
        t[i] = c
    }
    let crc = |d: &[u8]| {
        !d.iter()
            .fold(!0u32, |c, b| t[((c ^ *b as u32) & 255) as usize] ^ (c >> 8))
    };
    let mut z = vec![0x78, 1];
    let m = raw.chunks(65535).count();
    for (i, c) in raw.chunks(65535).enumerate() {
        z.push((i + 1 == m) as u8);
        z.extend((c.len() as u16).to_le_bytes());
        z.extend((!(c.len() as u16)).to_le_bytes());
        z.extend(c)
    }
    let (mut a, mut b) = (1u32, 0u32);
    for v in &raw {
        a = (a + *v as u32) % 65521;
        b = (b + a) % 65521
    }
    z.extend((b << 16 | a).to_be_bytes());
    let mut o = std::fs::File::create(name).unwrap();
    o.write_all(b"\x89PNG\r\n\x1a\n").unwrap();
    let mut h = vec![];
    h.extend((n as u32).to_be_bytes());
    h.extend((n as u32).to_be_bytes());
    h.extend([8, 6, 0, 0, 0]);
    for (k, d) in [(b"IHDR", &h), (b"IDAT", &z), (b"IEND", &vec![])] {
        let mut c = k.to_vec();
        c.extend(d);
        o.write_all(&(d.len() as u32).to_be_bytes()).unwrap();
        o.write_all(&c).unwrap();
        o.write_all(&crc(&c).to_be_bytes()).unwrap()
    }
}
/// `logo` : recadré sur la tuile avec 2 % de marge, sans liseré, couleurs prolongées sous la transparence.
fn render(s: Scene, n: usize, aa: usize, logo: bool, name: &str) {
    let m = light(&s);
    let (org, span) = if logo { (83., 858.) } else { (0., M as f32) };
    let k = span / n as f32;
    let mut px = vec![0u8; n * n * 4];
    let rows = n.div_ceil(16);
    std::thread::scope(|sc| {
        for (t, b) in px.chunks_mut(rows * n * 4).enumerate() {
            let (s, m) = (&s, &m);
            sc.spawn(move || {
                let mut rng = Rng(104729 * (t as u32 + 1));
                for (i, o) in b.chunks_mut(4).enumerate() {
                    let (x, y) = (i % n, t * rows + i / n);
                    let at = |dx: f32, dy: f32| [org + (x as f32 + dx) * k, org + (y as f32 + dy) * k];
                    let q = at(0.5, 0.5);
                    let a = cl(0.5 - squircle(q) / k);
                    if a <= 0. && !logo {
                        continue;
                    }
                    let mut c = [0.; 3];
                    for j in 0..aa * aa {
                        let u = at(
                            ((j % aa) as f32 + 0.5) / aa as f32,
                            ((j / aa) as f32 + 0.5) / aa as f32,
                        );
                        let v = shade(s, m, u[0], u[1]);
                        for i in 0..3 {
                            c[i] += tone(v[i]) / (aa * aa) as f32
                        }
                    }
                    if !logo {
                        let g = 2.;
                        let mut w = [
                            squircle([q[0] + g, q[1]]) - squircle([q[0] - g, q[1]]),
                            squircle([q[0], q[1] + g]) - squircle([q[0], q[1] - g]),
                        ];
                        let l = w[0].hypot(w[1]).max(1e-3);
                        w = [w[0] / l, w[1] / l];
                        let li = -(w[0] * 0.45 + w[1] * 0.89);
                        let thin = cl(1. - (squircle(q) + 4.5).abs() / 5.);
                        let edge = 0.10 + 0.55 * li.max(0.).powi(2) + 0.30 * (-li).max(0.).powi(3);
                        c = mix(c, [1.; 3], thin * edge);
                    }
                    // Léger bruit avant l'arrondi à 8 bits : pas de bandes dans les dégradés.
                    let grain = if n >= 256 { rng.f() + rng.f() - 1. } else { 0. };
                    for i in 0..3 {
                        o[i] = (cl(c[i]) * 255. + grain).round() as u8
                    }
                    o[3] = (a * 255.).round() as u8
                }
            });
        }
    });
    png(&px, n, name)
}
// Usage : verre lecture|s|soie|lecture-nuit|s-violet|vague-noir|disque taille sortie.png [logo] [vue=N] [réglage=valeur ...]
// `vue` : dessine la variante prévue pour N pixels, quelle que soit la taille rendue.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let motif = a[1].as_str();
    let play = matches!(motif, "lecture" | "lecture-nuit");
    let s_ = matches!(motif, "s" | "s-violet");
    // Motifs clairs sur fond profond, dessinés d'abord pour le Dock.
    let clair = matches!(motif, "lecture-nuit" | "s-violet" | "vague-noir" | "disque");
    assert!(clair || matches!(motif, "lecture" | "s" | "soie"), "motif inconnu : {motif}");
    let n: usize = a[2].parse().expect("taille");
    let mut s = Scene {
        shape: if play { 1 } else { 2 },
        pal: 1,
        pal2: 1,
        eclat: 1.,
        h: if play {
            60.
        } else if s_ {
            48.
        } else {
            60.
        },
        rr: if play {
            58.
        } else if s_ {
            42.
        } else {
            54.
        },
        lift: 18.,
        ior: 1.42,
        disp: 0.03,
        ech: 1.,
        ray: if play {
            108.
        } else if s_ {
            68.
        } else {
            56.
        },
        dx: 0.,
        ombre: 0.64,
        lait: 0.,
        lait2: 0.,
        voile: 0.045,
        ciel: 0.75,
        bord: 0.,
        trait_: Trait::default(),
        photons: if n <= 64 { 2_000_000 } else { 9_000_000 },
    };
    let logo = a.iter().any(|v| v == "logo");
    let (mut larg, mut amp, mut tours, mut gonfle, mut bout) =
        (if s_ { 1.08 } else { 500. }, 150., 1.1, 90., 0.);
    let mut aa = (4096 / n).clamp(4, 32);
    // Petites tailles : même dessin, plus grand, plus épais, verre plus clair.
    let vue = a
        .iter()
        .find_map(|v| v.strip_prefix("vue="))
        .map_or(n, |v| v.parse().expect("vue"));
    if vue <= 128 {
        let c = [24, 48, 64, 128].iter().position(|&n| vue <= n).unwrap();
        s.ombre = [0.95, 0.92, 0.80, 0.72][c];
        s.lait = [0.74, 0.55, 0.30, 0.17][c];
        s.lait2 = [0.60, 0.43, 0.21, 0.11][c];
        if play {
            (s.ech, s.ray, s.dx) = [
                (1.15, 125., -6.),
                (1.10, 118., -3.),
                (1.04, 111., 0.),
                (1.0, 108., 0.),
            ][c];
        } else if s_ {
            (s.ech, s.ray, larg) = [
                (1.18, 66., 1.2),
                (1.10, 70., 1.17),
                (1.05, 70., 1.12),
                (1.0, 69., 1.1),
            ][c];
        } else {
            (s.ray, amp) = [(68., 165.), (64., 160.), (59., 153.), (57., 150.)][c];
        }
    }
    if clair {
        // Petites tailles : forme un peu plus grande, plus blanche, bord de verre plus discret.
        let c = [24, 48, 64, 128].iter().position(|&n| vue <= n).unwrap_or(4);
        let e = [1.14, 1.09, 1.05, 1.02, 1.][c];
        s.ombre = 0.9;
        s.lait = [0.95, 0.93, 0.86, 0.74, 0.60][c];
        s.lait2 = [0.84, 0.76, 0.62, 0.46, 0.30][c];
        s.bord = [0.15, 0.25, 0.55, 0.75, 0.85][c];
        s.eclat = [1.2, 1.4, 1.8, 2.2, 2.4][c];
        s.ech = e;
        match motif {
            "lecture-nuit" => {
                (s.pal, s.ray, s.dx) = (3, 108. * e, -6.);
                // Grande face plane : sans reflet pour l'éclairer, elle demande plus de lait.
                (s.lait, s.lait2) = (s.lait.max(0.80), s.lait2.max(0.52));
            }
            "s-violet" => (s.pal, s.ray, larg) = (4, 72. * e, 1.12),
            "vague-noir" => {
                s.pal = 5;
                s.ray = 86. * e;
            }
            _ => {
                // Tranche peu arrondie et petit trou : un disque, pas une bouée.
                (s.pal, s.h, s.rr) = (6, 44., 34.);
                s.ray = [84., 88., 93., 97., 98.][c] * e;
            }
        }
        // Le noir n'a pas de couleur à réfracter : la vague porte celles de « Soie ».
        s.pal2 = if s.pal == 5 { 1 } else { s.pal };
    }
    for (k, v) in a.iter().skip(4).filter_map(|v| v.split_once('=')) {
        let v: f32 = v.parse().expect("valeur");
        match k {
            "h" => s.h = v,
            "rr" => s.rr = v,
            "lift" => s.lift = v,
            "ior" => s.ior = v,
            "disp" => s.disp = v,
            "ech" => s.ech = v,
            "ray" => s.ray = v,
            "dx" => s.dx = v,
            "ombre" => s.ombre = v,
            "lait" => s.lait = v,
            "lait2" => s.lait2 = v,
            "voile" => s.voile = v,
            "ciel" => s.ciel = v,
            "bord" => s.bord = v,
            "eclat" => s.eclat = v,
            "pal" => s.pal = v as u8,
            "pal2" => s.pal2 = v as u8,
            "larg" => larg = v,
            "amp" => amp = v,
            "tours" => tours = v,
            "gonfle" => gonfle = v,
            "bout" => bout = v,
            "vue" => {}
            "aa" => aa = v as usize,
            _ => panic!("réglage inconnu : {k}"),
        }
    }
    if !play {
        s.trait_ = if s_ {
            Trait::new(&lettre_s(s.ech, larg, bout), |_| false)
        } else if motif == "vague-noir" {
            // Deux arcs de cercle raccordés au centre : jamais plus serrés que l'épaisseur.
            let (r, max) = (116. * s.ech, 72f32.to_radians());
            let pts: Vec<V> = (0..=1200)
                .map(|i| (i as f32 / 600. - 1.) * max)
                .flat_map(|t| {
                    let (x, y) = (r * (max.sin() + t.sin()), r * (t.cos() - max.cos()));
                    [[512. - x, 512. - y], [512. + x, 512. + y]]
                })
                .collect();
            Trait::new(&pts, |_| false)
        } else if motif == "disque" {
            let pts: Vec<V> = (0..2400)
                .map(|i| (i as f32 / 2400. * std::f32::consts::TAU).sin_cos())
                .map(|(a, b)| [512. + 152. * s.ech * a, 512. + 152. * s.ech * b])
                .collect();
            Trait::new(&pts, |_| false)
        } else {
            let (w, e) = (larg * s.ech, s.ech);
            let bords = |x: f32| onde(x, e, larg, amp, tours, gonfle);
            let pts: Vec<V> = (0..=1600)
                .map(|i| 512. + (i as f32 / 800. - 1.) * w)
                .flat_map(|x| bords(x).map(|y| [x, y]))
                .collect();
            Trait::new(&pts, |p| {
                (p[0] - 512.).abs() < w && p[1] > bords(p[0])[0] && p[1] < bords(p[0])[1]
            })
        };
    }
    render(s, n, aa, logo, &a[3])
}
