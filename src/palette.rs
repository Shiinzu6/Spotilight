//! A single swatch from the current decoded cover. No network or pixel copies.
use crate::{
    app::App,
    art::{mix, Art},
};
const FADE_MS: f32 = 780.;

fn dominant(art: &Art) -> Option<u32> {
    let n = usize::try_from(art.size).ok()?;
    if n == 0 || art.pixels.len() < n.checked_mul(n)? {
        return None;
    }
    // Group similar hues before averaging so opposing colors don't turn grey.
    let mut bins = [[0u64; 4]; 24];
    let mut colored = 0u64;
    let mut chroma = 0u64;
    let mut surface = [0u64; 3];
    for y in 0..32 {
        for x in 0..32 {
            let px = art.pixels[((2 * y + 1) * n / 64) * n + (2 * x + 1) * n / 64];
            let [_, r, g, b] = px.to_be_bytes();
            let hi = r.max(g).max(b);
            let d = hi - r.min(g).min(b);
            if hi < 35 || d < 14 {
                continue;
            }
            colored += 1;
            chroma += u64::from(d);
            for (dest, v) in surface.iter_mut().zip([r, g, b]) {
                *dest += 255 * u64::from(v - (hi - d)) / u64::from(d);
            }
            let (r, g, b) = (i32::from(r), i32::from(g), i32::from(b));
            let (base, delta) = if r >= g && r >= b {
                (0, g - b)
            } else if g >= b {
                (8, b - r)
            } else {
                (16, r - g)
            };
            let sector = (base + 4 * delta / i32::from(d)).rem_euclid(24) as usize;
            let weight = u64::from(d.min(150)) * u64::from(hi.min(185));
            let row = &mut bins[sector];
            row[0] += weight;
            for (dest, value) in row[1..].iter_mut().zip([r, g, b]) {
                *dest += weight * value as u64;
            }
        }
    }
    if colored < 20 {
        return Some(0xd3d5d9);
    }
    let [weight, r, g, b] = (0..24)
        .map(|i| {
            std::array::from_fn(|c| bins[(i + 23) % 24][c] + 2 * bins[i][c] + bins[(i + 1) % 24][c])
        })
        .max_by_key(|row: &[u64; 4]| row[0])?;
    // When nearby hues cover most of the picture, give every region a
    // vote. Keep the winning cluster for opposing or highly saturated hues.
    let mean = surface.map(|c| c / colored);
    let spread = mean.iter().max()? - mean.iter().min()?;
    let soft = chroma / colored < 90 && spread >= 145;
    let rgb = if soft {
        mean
    } else {
        [r / weight, g / weight, b / weight]
    };
    let lo = *rgb.iter().min()?;
    let range = rgb.iter().max()? - lo;
    if range == 0 {
        return None;
    }
    let saturation = if soft {
        (chroma / colored + 12).clamp(38, 84)
    } else {
        94
    };
    let peak = if soft { 230 } else { 247 };
    let [r, g, b] = rgb.map(|c| (peak - saturation + saturation * (c - lo) / range) as u8);
    Some(u32::from_be_bytes([0, r, g, b]))
}

#[derive(Default)]
pub struct CoverColor {
    generation: Option<u64>,

    pub current: Option<u32>,
    start: u32,
    end: u32,
    elapsed: f32,
}
impl CoverColor {
    fn update(&mut self, cover: Option<&Art>, manual: u32) {
        let key = cover.map(|a| a.generation);
        if key == self.generation && self.current.is_some() {
            return;
        }
        self.generation = key;
        let picked = cover.and_then(dominant);

        let target = picked.unwrap_or(manual);
        let current = *self.current.get_or_insert(manual);
        if target != self.end {
            self.start = current;
            self.end = target;
            self.elapsed = 0.;
        }
    }
    pub fn animating(&self) -> bool {
        self.current.is_some_and(|c| c != self.end)
    }
    pub fn advance(&mut self, ms: f32) -> bool {
        if !self.animating() {
            return false;
        }
        self.elapsed += ms;
        let t = (self.elapsed / FADE_MS).clamp(0., 1.);
        self.current = Some(mix(self.start, self.end, t * t * (3. - 2. * t)));
        true
    }
}
impl App {
    pub fn sync_pastel(&mut self) {
        let Some(manual) = self.options.pastel.filter(|_| self.options.follow_cover) else {
            self.cover_color = CoverColor::default();
            return;
        };
        let url = &self.player.item.cover;
        if self.demo || (!url.is_empty() && self.library.loaded(url)) {
            self.cover_color
                .update(Some(self.library.get(url, 0)), manual);
        } else if url.is_empty() || self.library.failed(url) {
            self.cover_color.update(None, manual);
        }
        // While a cover is loading, keep the previous accent.
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn neutral_and_competing_colors() {
        assert_eq!(dominant(&Art::new(1, vec![0xaaaaaa])), Some(0xd3d5d9));
        let mut pixels = vec![0x759d92; 12];
        pixels.extend([0xe5b041; 4]);
        let sage = dominant(&Art::new(4, pixels)).unwrap();
        assert!((sage >> 8 & 255) > (sage >> 16 & 255));
        let art = Art::new(2, vec![0xe60000, 0xd20000, 0x0000ff, 0xffffff]);
        assert_eq!(dominant(&art), Some(0xf79999));
    }
    #[test]
    fn interrupted_fade_resumes_from_displayed_color() {
        let mut c = CoverColor::default();
        let red = Art::new(1, vec![0xff0000]);
        let blue = Art::new(1, vec![0x0000ff]);
        let manual = 0xb9a7ef;
        c.update(Some(&red), manual);
        assert_eq!(c.current, Some(manual));
        c.advance(FADE_MS / 2.);
        let mid = c.current;
        assert_eq!(mid, Some(mix(manual, 0xf79999, 0.5)));
        c.update(Some(&blue), manual);
        assert_eq!(mid, c.current);
        c.advance(FADE_MS);
        assert_eq!(c.current, Some(0x9999f7));
        assert!(!c.animating());
        c.update(None, manual);
        c.advance(FADE_MS);
        assert_eq!(c.current, Some(manual));
    }
}
