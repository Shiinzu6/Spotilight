//! Deux voiles qui se croisent, en gardant un peu d'air entre les fils.

pub(super) fn lines(t: f32, phase: f32, power: f32, mut stroke: impl FnMut(f32, f32, f32)) {
    let axis = 0.52 + 0.075 * (0.82 * t + phase).sin() + 0.04 * (2.6 * t - phase).sin();
    let sweep = 1.65 * t - phase;
    let (cross, turn) = sweep.sin_cos();
    let offset = (0.075 + 0.15 * power) * cross;
    let billow = 0.024 * (2.1 * t + phase).sin();
    let spread = 0.04 + 0.024 * power;
    for sign in [-1.0, 1.0] {
        let center = axis + sign * (offset + billow);
        let half = spread * (0.68 + sign * 0.32 * turn);
        // À chaque croisement, le voile qui passe devant est plus lumineux.
        let ink = 0.26 + sign * 0.075 * turn;
        stroke(center - half, 0.46, ink * 0.48);
        stroke(center, 0.58, ink);
        stroke(center + half, 0.46, ink * 0.48);
    }
}

#[test]
fn veil_bounds_and_phase_wrap() {
    let tau = std::f32::consts::TAU;
    for x in 0..=96 {
        let t = x as f32 * tau / 96.0;
        for power in [0.16, 0.5, 1.0] {
            let mut first = [(0.0, 0.0); 6];
            for step in 0..=48 {
                let mut i = 0;
                lines(t, step as f32 * tau / 48.0, power, |y, radius, alpha| {
                    assert!((0.05..=0.95).contains(&y));
                    assert!((0.4..=0.6).contains(&radius));
                    assert!((0.0..=0.35).contains(&alpha));
                    if step == 0 {
                        first[i] = (y, alpha);
                    } else if step == 48 {
                        assert!((first[i].0 - y).abs() < 1e-5);
                        assert!((first[i].1 - alpha).abs() < 1e-5);
                    }
                    i += 1;
                });
                assert_eq!(i, 6);
            }
        }
    }
}
