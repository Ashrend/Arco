//! Compile a Lua easing once. Playback uses only the resulting immutable table.
const PROBES: usize = 512;
const EPSILON: f32 = 0.001;

pub(super) fn compile(sample: mlua::Function) -> mlua::Result<Vec<[f32; 2]>> {
    let mut points = Vec::with_capacity(PROBES + 1);
    for i in 0..=PROBES {
        let t = i as f64 / PROBES as f64;
        let (x, y): (f32, Option<f32>) = sample.call(t)?;
        let xy = [x, y.unwrap_or(x)];
        if xy.iter().any(|v| !v.is_finite() || v.abs() > 8.) {
            return Err(mlua::Error::runtime(format!(
                "Invalid curve sample at t={t}"
            )));
        }
        points.push(xy);
    }
    for (i, target) in [(0, 0.), (PROBES, 1.)] {
        if points[i].iter().any(|v| (*v - target).abs() > 0.00001) {
            return Err(mlua::Error::runtime(
                "Arc curve must start at (0,0) and end at (1,1)",
            ));
        }
        points[i] = [target; 2];
    }
    // Choose the smallest uniform table that interpolates every probe within tolerance.
    for segments in [1, 2, 4, 8, 16, 32, 64, 128, 256] {
        let step = PROBES / segments;
        let fits = (0..PROBES).all(|i| {
            let a = i / step * step;
            let t = (i - a) as f32 / step as f32;
            (0..2).all(|k| {
                let linear = points[a][k] * (1. - t) + points[a + step][k] * t;
                (linear - points[i][k]).abs() <= EPSILON
            })
        });
        if fits {
            return Ok(points.into_iter().step_by(step).collect());
        }
    }
    Err(mlua::Error::runtime(
        "Arc curve needs more than 256 segments",
    ))
}
