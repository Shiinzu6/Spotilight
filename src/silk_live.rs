//! Enveloppes rapides et lentes de la crête Soloist. Chaque impulsion
//! traverse le ruban en retardant progressivement l'enveloppe, sans PCM.
use std::f32::consts::TAU;

pub(super) const STYLE: u8 = 7;
#[derive(Default, Clone, Copy)]
pub(super) struct Silk {
    pause_time: f32,
    low: f32,
    low_avg: f32,
    thump: f32,
    impact: f32,
    baseline: f32,
    fast: f32,
    average: f32,
    level: f32,
    trail: [f32; 16],
    pub opacity: f32,
    pub phase: f32,
}
fn follow(value: &mut f32, target: f32, dt: f32, tau: f32) {
    *value += (target - *value) * (1. - (-dt / tau).exp());
}

impl Silk {
    pub fn preview() -> Self {
        Self {
            level: 0.72,
            opacity: 1.,
            phase: 1.1,
            trail: std::array::from_fn(|i| (i as f32 * 0.36).sin().powi(2)),
            ..Self::default()
        }
    }
    pub fn low_band(&mut self, amp: f32, dt: f32) {
        let tau = if amp > self.low { 0.018 } else { 0.083 };
        follow(&mut self.low, amp, dt, tau);
        follow(&mut self.low_avg, self.low, dt, 0.42);
        let rise = ((self.low - self.low_avg * 1.12) / (0.032 + self.low_avg * 0.88)).clamp(0., 1.);
        let strength = (self.low / (self.low_avg + 0.065)).min(1.);
        let target = rise * 0.78 + strength * 0.22;
        let tau = if target > self.thump { 0.025 } else { 0.148 };
        follow(&mut self.thump, target, dt, tau);
    }
    pub fn step(&mut self, peak: f32, dt: f32, paused: bool) {
        let peak = peak.clamp(0., 1.);
        // Comparer la crête au niveau des dernières fractions de seconde.
        // Un passage fort et constant ne doit pas entretenir le rebond.
        let jump = ((peak - self.baseline) / (self.baseline + 0.12) - 0.115).max(0.);
        let hit = (jump * 1.65).min(1.) * (peak / 0.18).min(1.);
        follow(&mut self.baseline, peak, dt, 0.135);
        let tau = if hit > self.impact { 0.024 } else { 0.165 };
        follow(&mut self.impact, hit, dt, tau);
        let fast_tau = if peak > self.fast { 0.022 } else { 0.085 };
        follow(&mut self.fast, peak, dt, fast_tau);
        follow(&mut self.average, peak, dt, 1.15);
        let reference = self.average.max(0.035);
        // Une attaque reste perceptible même sur un titre très compressé.
        let accent = ((self.fast - reference) * 2.1 / (reference + 0.07) - 0.08).clamp(0., 1.);
        let energy = (self.fast / (reference + 0.06) * 0.46 + 0.34 * self.fast + 0.25 * accent)
            .clamp(0., 1.);
        let release = if energy > self.level { 0.052 } else { 0.34 };
        follow(&mut self.level, energy, dt, release);
        let mut pulse = accent.max(self.impact * 0.86).max(self.thump);
        for value in &mut self.trail {
            follow(value, pulse, dt, 0.055);
            pulse = *value;
        }
        // Absorber les transitions courtes entre deux états du lecteur.
        self.pause_time = if paused { self.pause_time + dt } else { 0. };
        let target = if paused && self.pause_time < 0.22 {
            self.opacity
        } else if paused {
            0.
        } else if peak > 0.001 {
            1.
        } else {
            0.55
        };
        let tau = if paused {
            0.46
        } else if target > self.opacity {
            0.13
        } else {
            0.68
        };
        follow(&mut self.opacity, target, dt, tau);
        if paused && self.opacity < 0.008 {
            self.opacity = 0.;
        }
        self.phase = (self.phase
            + dt * TAU
                * (0.145
                    + 0.20 * self.level
                    + 0.17 * self.trail[0]
                    + 0.12 * self.impact
                    + 0.10 * self.thump))
            % TAU;
    }
    pub fn lines(&self, t: f32, mut stroke: impl FnMut(f32, f32, f32)) {
        let at = t / TAU * 14.;
        let i = (at as usize).min(14);
        let local = self.trail[i] + (self.trail[i + 1] - self.trail[i]) * (at - i as f32);
        let power = (0.25 + 0.55 * self.level + 0.24 * local).min(1.);
        let a = (t * 1.72 - self.phase + 0.55 * local).sin();
        let b = (t * 2.7 + self.phase).sin();
        let lift = (t * 3.6 - 2. * self.phase).sin() * local;
        let punch = self.impact * (1. - self.thump * 0.8) + self.thump * 1.3;
        let kick = punch * (t * 1.25 - self.phase * 2.).sin();
        let mid = 0.52 + power * (0.218 * a + 0.084 * b + 0.047 * lift) + 0.091 * kick;
        let spread = (0.025 + 0.112 * (t * 2.1 - 2. * self.phase).cos())
            * (0.24 + 0.53 * self.level + 0.34 * local + 0.30 * punch);
        for k in -2..=2 {
            let f = k as f32 * 0.5;
            let y = mid + f * spread + f * f * 0.027 * lift;
            stroke(
                y.clamp(0.045, 0.955),
                0.56,
                (0.35 - 0.155 * f.abs() + 0.065 * local) * self.opacity,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn silence_drifts_pause_fades_and_resume_keeps_phase() {
        let mut s = Silk::default();
        for _ in 0..60 {
            s.step(0.4, 1. / 60., false);
        }
        let loud = s.level;
        let before = s.phase;
        for _ in 0..240 {
            s.step(0., 1. / 60., false);
        }
        assert!(s.phase != before && s.level < loud * 0.1 && s.opacity >= 0.41);
        s.step(0., 0.016, true);
        assert!(s.opacity > 0.35);
        let at = s.phase;
        s.step(0.8, 0.016, false);
        assert!((s.phase - at).abs() < 0.1);
        for _ in 0..180 {
            s.step(0., 1. / 60., true);
        }
        assert_eq!(s.opacity, 0.);
    }
    #[test]
    fn bass_moves_under_constant_voice() {
        let mut s = Silk::default();
        for _ in 0..480 {
            s.low_band(0.005, 1. / 240.);
            s.step(0.82, 1. / 240., false);
        }
        let mut voice = s;
        for _ in 0..18 {
            s.low_band(0.105, 1. / 240.);
            s.step(0.82, 1. / 240., false);
            voice.low_band(0.005, 1. / 240.);
            voice.step(0.82, 1. / 240., false);
        }
        assert!(s.thump > 0.75 && voice.thump < 0.03);
        let extent = |a: Silk| {
            let mut y = 0.;
            a.lines(1., |v, _, _| y += v);
            y / 5.
        };
        assert!((0..32).any(|i| {
            s.phase = i as f32 * 0.2;
            voice.phase = s.phase;
            (extent(s) - extent(voice)).abs() > 0.07
        }));
    }
    #[test]
    fn strong_hits_expand_then_settle_at_different_refresh_rates() {
        for hz in [60, 120, 240] {
            let mut s = Silk::default();
            let dt = 1. / hz as f32;
            for _ in 0..hz * 2 {
                s.step(0.48, dt, false);
            }
            let mut soft = s;
            for _ in 0..hz / 20 {
                s.step(0.98, dt, false);
                soft.step(0.53, dt, false);
            }
            assert!(s.impact > 0.62 && soft.impact < 0.05);
            for _ in 0..hz {
                s.step(0.98, dt, false);
            }
            assert!(s.impact < 0.01);
        }
    }
    #[test]
    fn short_player_gap_keeps_motion_and_brightness() {
        let mut s = Silk::preview();
        for _ in 0..12 {
            let prev = s.phase;
            s.step(0., 0.016, true);
            assert!(s.phase > prev);
            assert_eq!(s.opacity, 1.);
        }
        s.step(0.45, 0.016, false);
        assert_eq!(s.pause_time, 0.);
    }
    #[test]
    fn transients_propagate_instead_of_scaling_all_threads_together() {
        let mut s = Silk::default();
        for _ in 0..240 {
            s.step(0.23, 1. / 60., false);
        }
        for _ in 0..6 {
            s.step(0.94, 1. / 60., false);
        }
        assert!(s.trail[0] > 0.6 && s.trail[10] < 0.04);
        for _ in 0..36 {
            s.step(0.23, 1. / 60., false);
        }
        assert!(s.trail[10] > s.trail[0]);
    }
}
