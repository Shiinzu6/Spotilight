use crate::platform::http::Images as Client;
#[path = "cover_cache.rs"]
mod cover_cache;
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Condvar, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use zune_jpeg::{
    zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
    JpegDecoder,
};
pub struct Art {
    pub size: i32,
    pub pixels: Vec<u32>,
    pub(crate) generation: u64,
}
impl Art {
    // L'identité survit aux déplacements dans la bibliothèque. Une nouvelle
    // pochette n'hérite jamais du cache d'un ancien Vec à la même adresse.
    pub fn new(size: i32, pixels: Vec<u32>) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self {
            size,
            pixels,
            generation: NEXT.fetch_add(1, Ordering::Relaxed),
        }
    }
}
pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0., 1.);
    let c = |s: u32| ((a >> s & 255) as f32 * (1. - t) + (b >> s & 255) as f32 * t).round() as u32;
    c(16) << 16 | c(8) << 8 | c(0)
}

// Affiches originales de l'aperçu. Générées une seule fois à l'ouverture.
fn poster(i: usize) -> Art {
    let (a, b, c, d) = [
        (0x241350, 0xc45485, 0xffbb6a, 0x151531),
        (0x09243a, 0x14777e, 0x82e0cd, 0x062329),
        (0x441001, 0xf04522, 0xffca57, 0x391214),
        (0x211337, 0x6554c6, 0xffafec, 0x141226),
        (0x113032, 0x4c937b, 0xd4e78c, 0x102620),
        (0x100b31, 0x1354bd, 0x62d0ff, 0x110e2a),
        (0x502444, 0xd74976, 0xffbfb2, 0x1d1926),
    ][i];
    let size = if i == 0 { 384 } else { 112 };
    let n = size as f32;
    let mut pixels = Vec::with_capacity(size * size);
    let mut seed = 3871 + i as u32;
    let mut random = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as f32 / 16777216.
    };
    for y in 0..size {
        let v = y as f32 / n;
        let ripple = (random() - 0.5) * (v - 0.60).max(0.) * 0.52;
        for x in 0..size {
            let u = x as f32 / n;
            let sun = (u - 0.59).hypot(v - 0.437);
            let mut color = mix(mix(a, b, v * 2.35), c, (v - 0.29) * 3.);
            color = mix(color, 0xffde9d, 0.38 - sun);
            if random() > 0.9988 && v < 0.37 {
                color = 0xffefce;
            }
            if sun < 0.154 {
                color = mix(0xfff9d1, 0xffbf57, (v - 0.31) * 3.3);
            }
            for j in 0..4 {
                let k = j as f32;
                let q = u * 8. + i as f32 * 1.1 + k * 2.1;
                let ridge = 0.51 + k * 0.039 - 0.17 * (u - 0.54).abs()
                    + q.sin() * 0.039
                    + (q * 2.7).sin() * 0.012
                    + (q * 7.2).cos() * 0.005
                    + random() * 0.004;
                if v > ridge && v < 0.63 {
                    color = mix(b, d, 0.28 + k * 0.186);
                }
            }
            if v >= 0.63 {
                let dist = (u - 0.59 + ripple).abs();
                color = mix(
                    mix(b, d, (v - 0.6) * 2.8),
                    c,
                    0.38 - dist * 1.45 + random() * 0.06,
                );
                if dist < 0.08 + 0.02 * (v * 370.).sin() + 0.05 * random() && random() > 0.28 {
                    color = mix(c, b, (v - 0.62) * 2.5);
                }
                if (u - 0.47).abs()
                    > 0.46 - (v - 0.68) * 0.89 + (u * 26.).sin() * 0.031 + random() * 0.012
                {
                    color = d;
                }
            }
            if i % 3 == 1 {
                let t = ((u * 2. - 0.45).hypot(v * 2. - 1.4) * 12.).fract();
                color = mix(mix(a, b, u), c, t * t);
            } else if i % 3 == 2 {
                let q = (u - 0.5).hypot(v - 0.5);
                color = if q < 0.36 { mix(c, b, v) } else { mix(a, d, u) };
                if (v * 16.).fract() < 0.17 && v > 0.42 {
                    color = a;
                }
            }
            let grain = random() - 0.5;
            pixels.push(mix(
                color,
                if grain > 0. { 0xffffff } else { 0 },
                grain.abs() * 0.105,
            ));
        }
    }
    Art::new(size as i32, pixels)
}

pub(crate) fn profile_url(url: &str) -> bool {
    path(url).is_some_and(|(_, path)| path.starts_with("image/"))
}
fn path(url: &str) -> Option<(&str, &str)> {
    let (host, path) = url.strip_prefix("https://")?.split_once('/')?;
    if host == "blend-playlist-covers.spotifycdn.com"
        && path.len() <= 480
        && !path.contains("..")
        && path
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"/-._".contains(&c))
    {
        return Some((host, path));
    }
    if path.len() > 480
        || !path
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"/-_".contains(&c))
    {
        return None;
    }
    match host {
        "i.scdn.co"
        | "i2o.scdn.co"
        | "image-cdn.spotifycdn.com"
        | "image-cdn-ak.spotifycdn.com"
        | "image-cdn-fa.spotifycdn.com"
        | "image-cdn-cf.spotifycdn.com" => {
            let id = path.strip_prefix("image/")?;
            if !(16..=96).contains(&id.len()) || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
                return None;
            }
        }
        "mosaic.scdn.co" => {
            let (n, parts) = path.split_once('/')?;
            if !matches!(n, "60" | "64" | "300" | "320" | "640")
                || !parts
                    .split('/')
                    .all(|s| s.len() >= 16 && s.bytes().all(|c| c.is_ascii_hexdigit()))
            {
                return None;
            }
        }
        "thisis-images.spotifycdn.com" if path.starts_with("37i9") => {}
        _ => return None,
    }
    Some((host, path))
}

impl Client {
    fn fetch(&mut self, url: &str, current: &dyn Fn() -> bool) -> Option<Art> {
        let (host, resource) = path(url)?;
        if !current() {
            return None;
        }
        let key = cover_cache::key(url);
        if let Some(bytes) = cover_cache::read(&key) {
            if !current() {
                return None;
            }
            if let Some(art) = Self::decode(&bytes) {
                return Some(art);
            }
        }
        let bytes = self.get(host, resource, cover_cache::MAX_IMAGE, current)?;
        if !current() {
            return None;
        }
        let art = Self::decode(&bytes)?;
        cover_cache::store(&key, &bytes);
        Some(art)
    }

    fn decode(bytes: &[u8]) -> Option<Art> {
        let opts = DecoderOptions::default()
            .set_max_width(1024)
            .set_max_height(1024)
            .jpeg_set_out_colorspace(ColorSpace::RGB);
        let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), opts);
        let rgb = decoder.decode().ok()?;
        let info = decoder.info()?;
        Self::square_rgb(rgb, info.width as usize, info.height as usize)
    }

    fn square_rgb(mut rgb: Vec<u8>, width: usize, height: usize) -> Option<Art> {
        let w = width.min(height);
        if w == 0 || width > 1024 || height > 1024 || rgb.len() != width * height * 3 {
            return None;
        }
        // Spotify autorise les avatars rectangulaires. Centrer sans étirer,
        // en gardant la mémoire du décodeur et le JPEG original sur disque.
        if width != height {
            let x = (width - w) / 2;
            let y = (height - w) / 2;
            for row in 0..w {
                let start = ((row + y) * width + x) * 3;
                rgb.copy_within(start..start + w * 3, row * w * 3);
            }
            rgb.truncate(w * w * 3);
        }
        let n = w.min(640);
        if n == w {
            return Some(Art::new(
                n as i32,
                rgb.chunks_exact(3)
                    .map(|p| u32::from_be_bytes([0, p[0], p[1], p[2]]))
                    .collect(),
            ));
        }
        let mut pixels = Vec::with_capacity(n * n);
        // Moyenne pondérée avant mise en cache pour les pochettes de grande taille.
        crate::render::area(
            w,
            n,
            n,
            |i| {
                let k = i * 3;
                [rgb[k] as u32, rgb[k + 1] as u32, rgb[k + 2] as u32]
            },
            |_, _, [r, g, b]| pixels.push(r << 16 | g << 8 | b),
        );
        Some(Art::new(n as i32, pixels))
    }
}

const WORKERS: usize = 5;
const MAX_COVERS: usize = 64;

struct Cover {
    url: String,
    art: Option<Art>,
    received: Instant,
}

#[derive(Default)]
struct Jobs {
    pending: VecDeque<String>,
    // Le booléen indique si cette requête en cours est toujours utile.
    active: HashMap<String, bool>,
    ready: VecDeque<Cover>,
    closing: bool,
}

impl Jobs {
    fn schedule(&mut self, cache: &mut VecDeque<Cover>, urls: &[&str]) -> bool {
        let mut dirty = false;
        // Réessayer les échecs transitoires sans relancer une requête par trame.
        cache.retain(|c| c.art.is_some() || c.received.elapsed() < Duration::from_secs(30));
        for cover in self.ready.drain(..) {
            dirty |= cover.art.is_some() && urls.contains(&cover.url.as_str());
            cache.push_back(cover);
        }
        // Remplacer toute la file d'attente à chaque changement de vue.
        self.pending.clear();
        self.active.values_mut().for_each(|wanted| *wanted = false);
        for &url in urls {
            if let Some(i) = cache.iter().position(|c| c.url == url) {
                if let Some(entry) = cache.remove(i) {
                    cache.push_front(entry);
                }
            } else if let Some(wanted) = self.active.get_mut(url) {
                *wanted = true;
            } else {
                self.pending.push_back(url.to_owned());
            }
        }
        cache.truncate(MAX_COVERS);
        dirty
    }
}

#[derive(Default)]
struct Pool(Arc<(Mutex<Jobs>, Condvar)>);

impl Pool {
    fn start(
        fetch: impl Fn(&mut Client, &str, &dyn Fn() -> bool) -> Option<Art> + Send + Sync + 'static,
    ) -> Self {
        let pool = Self::default();
        let fetch = Arc::new(fetch);
        for i in 0..WORKERS {
            let shared = Arc::clone(&pool.0);
            let fetch = Arc::clone(&fetch);
            let _ = thread::Builder::new()
                .name(format!("cover-{i}"))
                .spawn(move || {
                    let mut client = Client::default();
                    let (lock, wake) = &*shared;
                    loop {
                        let url = {
                            let jobs = lock.lock().unwrap();
                            // Borner les résultats en transit si l'interface est occupée.
                            let mut jobs = wake
                                .wait_while(jobs, |j| {
                                    !j.closing
                                        && (j.pending.is_empty() || j.ready.len() >= WORKERS * 2)
                                })
                                .unwrap();
                            if jobs.closing {
                                return;
                            }
                            let url = jobs.pending.pop_front().unwrap();
                            jobs.active.insert(url.clone(), true);
                            url
                        };
                        // Ni le réseau ni le décodage JPEG ne retiennent le verrou.
                        let cancelled = std::cell::Cell::new(false);
                        let current = || {
                            let wanted = lock.lock().unwrap().active.get(&url) == Some(&true);
                            if !wanted {
                                cancelled.set(true);
                            }
                            wanted
                        };
                        let art = fetch(&mut client, &url, &current);
                        let mut jobs = lock.lock().unwrap();
                        if jobs.active.remove(&url) == Some(true) && !cancelled.get() {
                            jobs.ready.push_back(Cover {
                                url,
                                art,
                                received: Instant::now(),
                            });
                        }
                    }
                });
        }
        pool
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        let (lock, wake) = &*self.0;
        let mut jobs = lock.lock().unwrap();
        jobs.closing = true;
        jobs.active.clear();
        jobs.pending.clear();
        wake.notify_all();
    }
}

pub struct Library {
    pub liked: Art,
    pub posters: Vec<Art>,
    cache: VecDeque<Cover>,
    thumbnails: std::collections::HashSet<String>,
    previews: Vec<Cover>,
    pool: Option<Pool>,
}
impl Library {
    pub fn new() -> Self {
        Self {
            liked: Art::new(
                256,
                (0..256 * 256)
                    .map(|i| mix(0x3900ea, 0xbfeedd, ((i % 256 + i / 256) as f32) / 510.))
                    .collect(),
            ),
            posters: (0..7).map(poster).collect(),
            cache: VecDeque::new(),
            thumbnails: Default::default(),
            previews: Vec::new(),
            pool: None,
        }
    }
    pub fn get(&self, url: &str, index: usize) -> &Art {
        self.cache
            .iter()
            .chain(&self.previews)
            .filter(|c| c.url == url)
            .find_map(|c| c.art.as_ref())
            .unwrap_or(&self.posters[index % 7])
    }
    pub fn loaded(&self, url: &str) -> bool {
        self.cache
            .iter()
            .chain(&self.previews)
            .any(|c| c.url == url && c.art.is_some())
    }
    pub fn failed(&self, url: &str) -> bool {
        path(url).is_none()
            || (self.cache.iter().any(|c| c.url == url && c.art.is_none()) && !self.loaded(url))
    }

    fn trim_images(&mut self, large: &[&str]) {
        self.thumbnails
            .retain(|url| self.cache.iter().any(|c| c.url == *url));
        for cover in &mut self.cache {
            if large.contains(&cover.url.as_str()) {
                continue;
            }
            while let Some(img) = cover.art.as_ref().filter(|img| img.size > 160) {
                let w = img.size as usize;
                let n = w / 2;
                let mut pixels = Vec::with_capacity(n * n);
                for y in 0..n {
                    for x in 0..n {
                        let i = 2 * (y * w + x);
                        let avg = |a: u32, b: u32| (a & b) + (((a ^ b) & 0xfefefe) >> 1);
                        let p = &img.pixels;
                        pixels.push(avg(avg(p[i], p[i + 1]), avg(p[i + w], p[i + w + 1])));
                    }
                }
                self.thumbnails.insert(cover.url.clone());
                cover.art = Some(Art::new(n as i32, pixels));
            }
        }
    }
    pub fn update<'a>(&mut self, urls: impl Iterator<Item = &'a str>) -> bool {
        let mut wanted = Vec::with_capacity(MAX_COVERS);
        let mut large = Vec::with_capacity(2);
        for (i, url) in urls.enumerate() {
            if i < 2 {
                large.push(url);
            }
            if !wanted.contains(&url) && path(url).is_some() {
                wanted.push(url);
                if wanted.len() == MAX_COVERS {
                    break;
                }
            }
        }
        if wanted.is_empty() && self.pool.is_none() {
            return false;
        }
        // Garder la miniature visible pendant le chargement du grand format.
        self.previews.retain(|c| large.contains(&c.url.as_str()));
        for &url in &large {
            if self.thumbnails.remove(url) {
                if let Some(i) = self.cache.iter().position(|c| c.url == url) {
                    if let Some(c) = self.cache.remove(i) {
                        self.previews.push(c);
                    }
                }
            }
        }
        let pool = self.pool.get_or_insert_with(|| Pool::start(Client::fetch));
        let (lock, wake) = &*pool.0;
        let mut jobs = lock.lock().unwrap();
        let dirty = jobs.schedule(&mut self.cache, &wanted);
        if !jobs.pending.is_empty() {
            wake.notify_all();
        }
        drop(jobs);
        if dirty {
            self.previews.retain(|c| {
                !self
                    .cache
                    .iter()
                    .any(|full| full.url == c.url && full.art.is_some())
            });
            self.trim_images(&large);
        }
        dirty
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{atomic::AtomicBool, mpsc};

    #[test]
    fn center_crop_rectangular_avatars() {
        for (width, height) in [(300, 295), (295, 300), (301, 301), (800, 700)] {
            let rgb = (0..width * height)
                .flat_map(|i| [(i % width) as u8, (i / width) as u8, 1])
                .collect();
            let art = Client::square_rgb(rgb, width, height).unwrap();
            let side = width.min(height);
            assert_eq!(art.size as usize, side.min(640));
            assert_eq!(art.pixels.len(), side.min(640).pow(2));
            if side <= 640 {
                let x = (width - side) / 2;
                let y = (height - side) / 2;
                for i in [0, side / 2, side - 1] {
                    assert_eq!(
                        art.pixels[i * side + i],
                        u32::from_be_bytes([0, (x + i) as u8, (y + i) as u8, 1])
                    );
                }
            }
        }
        assert!(Client::square_rgb(vec![], 0, 3).is_none());
        assert!(Client::square_rgb(vec![0; 5], 2, 1).is_none());
    }
    #[test]
    #[ignore = "Vérification manuelle d’un avatar Spotify du Blend"]
    fn check_blend_avatar() {
        let raw = std::fs::read(crate::engine::home().join("blends.json")).unwrap();
        let data: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        let b = &data[0];
        let url = b["credits"]["members"]
            .as_array()
            .unwrap()
            .iter()
            .find_map(|m| {
                m["image"]
                    .as_str()
                    .filter(|u| profile_url(u) && b["avatar"][1] != *u)
            })
            .unwrap();
        let mut library = Library::new();
        for _ in 0..150 {
            library.update(["", "", url].into_iter());
            if library.loaded(url) {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(library.loaded(url));
        let surface = crate::render::Surface::new(24, 24, |pixels| pixels.fill(0)).unwrap();
        let rect = crate::platform::sys::Foundation::RECT {
            left: 0,
            top: 0,
            right: 24,
            bottom: 24,
        };
        crate::render::picture(surface.dc, rect, 12, library.get(url, 0));
        unsafe {
            crate::platform::sys::Graphics::Gdi::GdiFlush();
            let pixels = std::slice::from_raw_parts(surface.bits, 24 * 24);
            assert_ne!(pixels[12 * 24 + 12], 0);
            assert_eq!(pixels[0], 0);
        }
        let bytes = cover_cache::read(&cover_cache::key(url)).unwrap();
        println!(
            "Image décodée et affichée dans un cercle de 24 px, source carrée de {} px",
            Client::decode(&bytes).unwrap().size
        );
    }
    #[test]
    fn old_covers_stay_small_over_500_tracks() {
        let mut library = Library::new();
        for i in 0..500 {
            let url = i.to_string();
            library.cache.push_front(Cover {
                url: url.clone(),
                art: Some(Art::new(320, vec![0x8899aa; 320 * 320])),
                received: Instant::now(),
            });
            library.cache.truncate(MAX_COVERS);
            library.trim_images(&[&url, "0"]);
            assert_eq!(library.get(&url, 0).size, 320);
            let bytes = library
                .cache
                .iter()
                .filter_map(|c| c.art.as_ref())
                .map(|img| img.pixels.capacity() * 4)
                .sum::<usize>();
            assert!(bytes < 7 * 1024 * 1024);
        }
        assert_eq!(library.cache.len(), 64);
        assert_eq!(library.get("498", 0).size, 160);
        assert!(library.failed("https://unsupported.invalid/abc"));
        library.cache.front_mut().unwrap().art = None;
        library.cache.front_mut().unwrap().url = "https://i.scdn.co/image/aaaabbbbccccdddd".into();
        assert!(library.failed("https://i.scdn.co/image/aaaabbbbccccdddd"));
    }

    #[test]
    fn workers_deduplicate_and_cancel_on_scroll() {
        // Le client simulé garde chaque téléchargement en vol jusqu'au scroll.
        let mut library = Library::new();
        let urls: Vec<String> = (0..WORKERS + 5)
            .map(|id| format!("https://i.scdn.co/image/{id:016x}"))
            .collect();
        let (tx, rx) = mpsc::channel();
        let release = Arc::new(AtomicBool::new(false));
        let gate = Arc::clone(&release);
        library.pool = Some(Pool::start(move |_, url, current| {
            tx.send(url.to_owned()).ok()?;
            let start = Instant::now();
            while !gate.load(Ordering::Acquire) && start.elapsed() < Duration::from_secs(3) {
                thread::sleep(Duration::from_millis(1));
            }
            current().then(|| Art::new(1, vec![0x123456]))
        }));
        let first = &urls[..urls.len() - 1];
        library.update(first.iter().flat_map(|u| [u.as_str(), u.as_str()]));
        let mut started: Vec<_> = (0..WORKERS)
            .map(|_| rx.recv_timeout(Duration::from_secs(3)).unwrap())
            .collect();
        started.sort();
        assert_eq!(started, &first[..WORKERS]);
        let next = urls.last().unwrap().as_str();
        let visible = [next, first[1].as_str(), next];
        library.update(visible.into_iter());
        release.store(true, Ordering::Release);
        assert_eq!(rx.recv_timeout(Duration::from_secs(3)).unwrap(), next);
        let start = Instant::now();
        while !library.loaded(next) || !library.loaded(&first[1]) {
            assert!(start.elapsed() < Duration::from_secs(3));
            library.update(visible.into_iter());
            thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(library.get(next, 0).pixels, [0x123456]);
        assert!(!library.loaded(&first[0]));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn cache_respects_capacity_and_retries_after_a_delay() {
        let mut jobs = Jobs::default();
        let mut cache: VecDeque<Cover> = (0..MAX_COVERS)
            .map(|n| Cover {
                url: n.to_string(),
                art: Some(Art::new(1, vec![0])),
                received: Instant::now(),
            })
            .collect();
        jobs.ready.push_back(Cover {
            url: "new".into(),
            art: None,
            received: Instant::now(),
        });
        assert!(!jobs.schedule(&mut cache, &["new", "1"]));
        assert_eq!(cache.len(), MAX_COVERS);
        assert!(jobs.pending.is_empty());
        cache.iter_mut().find(|c| c.url == "new").unwrap().received -= Duration::from_secs(31);
        jobs.schedule(&mut cache, &["new", "1"]);
        assert_eq!(jobs.pending, ["new"]);
    }

    #[test]
    fn only_covers() {
        assert!(super::path("https://i.scdn.co/image/aaaabbbbccccdddd").is_some());
        assert!(super::path("https://i.scdn.co/image/../unrelated").is_none());
        assert!(super::path("https://some.com/image/aaaabbbbccccdddd").is_none());
    }
}
