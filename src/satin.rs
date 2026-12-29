//! Satin — cinq fils dans un même pli, avec un reflet qui passe d'un bord à l'autre.
pub(super) fn lines(t: f32, phase: f32, power: f32, mut stroke: impl FnMut(f32, f32, f32)) {
    let drift = (0.84 * t + phase).sin();
    let fold = 1.24 * t - phase + 0.52 * drift;
    let center = 0.51 + power * (0.235 * fold.sin() + 0.07 * (2.1 * t + phase).cos());
    let twist = (1.63 * t - phase + 0.6 * drift).cos();
    let spread = (0.03 + 0.085 * twist) * (0.46 + 0.54 * power);
    let glint = (fold + 0.95 * twist).cos();
    for i in -2..=2 {
        let f = i as f32 * 0.5;
        let y = center + f * spread + f * f * 0.016 * drift;
        let sheen = (1. - (f - glint).abs()).max(0.);
        stroke(y, 0.44 + 0.16 * sheen, 0.17 + 0.24 * sheen);
    }
}

#[test]
fn satin_stays_in_bounds_and_loops_smoothly() {
    let tau = std::f32::consts::TAU;
    for power in [0.16, 0.5, 1.] {
        for x in 0..=96 {
            let t = x as f32 * tau / 96.;
            let mut first = [[0.; 3]; 5];
            for step in 0..=64 {
                let mut n = 0;
                lines(t, step as f32 * tau / 64., power, |y, radius, alpha| {
                    assert!((0.05..=0.95).contains(&y));
                    assert!((0.4..=0.61).contains(&radius));
                    assert!((0.15..=0.42).contains(&alpha));
                    if step == 0 {
                        first[n] = [y, radius, alpha];
                    } else if step == 64 {
                        for (a, b) in first[n].iter().zip([y, radius, alpha]) {
                            assert!((a - b).abs() < 1e-5);
                        }
                    }
                    n += 1;
                });
                assert_eq!(n, 5);
            }
        }
    }
}
