//! Ruban de soie torsadé, dont les deux lisières passent à tour de rôle au premier plan.
pub(super) fn lines(t: f32, phase: f32, power: f32, mut stroke: impl FnMut(f32, f32, f32)) {
    let drift = (1.3 * t + phase).sin();
    let axis = 0.5 + power * (0.155 * (2.1 * t - phase).sin() + 0.045 * drift);
    let (depth, tilt) = (3.4 * t - 2.0 * phase + 0.55 * drift).sin_cos();
    let span = 0.045 + 0.165 * power;

    for i in -3..=3 {
        let u = i as f32 / 3.0;
        // Les fils centraux se courbent légèrement à chaque demi-tour.
        let y = axis + span * (u * tilt + 0.16 * (1.0 - u * u) * depth);
        let edge = u * u;
        let alpha = (0.155 + 0.155 * edge + 0.085 * u * depth) * (0.65 + 0.35 * tilt.abs());
        stroke(y, 0.45 + 0.18 * edge, alpha);
    }
}

#[cfg(test)]
mod tests {
    use super::lines;
    use std::f32::consts::TAU;

    #[test]
    fn ribbon_stays_inside_footer_and_loops_smoothly() {
        for power in [0.16, 0.6, 1.0] {
            for x in 0..=96 {
                let t = TAU * x as f32 / 96.0;
                let mut start = Vec::new();
                lines(t, 0.0, power, |y, _, alpha| start.push((y, alpha)));
                assert_eq!(start.len(), 7);
                for step in 1..=48 {
                    let mut i = 0;
                    lines(t, TAU * step as f32 / 48.0, power, |y, r, alpha| {
                        assert!((0.05..=0.95).contains(&y));
                        assert!((0.4..=0.7).contains(&r));
                        assert!((0.0..=0.4).contains(&alpha));
                        if step == 48 {
                            assert!((start[i].0 - y).abs() < 1e-5);
                            assert!((start[i].1 - alpha).abs() < 1e-5);
                        }
                        i += 1;
                    });
                    assert_eq!(i, 7);
                }
            }
        }
    }
}
