use crate::{ArcCurve, ArcSpec, ChartTimeMs};

impl ArcSpec {
    pub fn plugin_samples(&self) -> Option<&crate::CurveSamples> {
        self.plugin_curve.as_deref()?.samples()
    }

    /// AFF coordinates on the curve at a normalized time from zero to one.
    pub fn coordinates_at(&self, fraction: f32) -> [f32; 2] {
        use ArcCurve::{B, S, Si, SiSi, SiSo, So, SoSi, SoSo};
        let t = fraction.clamp(0.0, 1.0);
        let sine_in = || (std::f32::consts::FRAC_PI_2 * t).sin();
        let sine_out = || 1.0 - (std::f32::consts::FRAC_PI_2 * t).cos();
        let [x, y] = if let Some(samples) = self.plugin_samples() {
            samples.sample(t)
        } else {
            match self.curve {
                B => {
                    let bezier = t * t * (3.0 - 2.0 * t);
                    [bezier, bezier]
                }
                S => [t, t],
                Si => [sine_in(), t],
                So => [sine_out(), t],
                SiSi => [sine_in(), sine_in()],
                SiSo => [sine_in(), sine_out()],
                SoSi => [sine_out(), sine_in()],
                SoSo => [sine_out(), sine_out()],
            }
        };
        std::array::from_fn(|axis| {
            let ratio = [x, y][axis];
            self.start_position[axis] * (1.0 - ratio) + self.end_position[axis] * ratio
        })
    }

    pub fn fraction_at(&self, time: ChartTimeMs) -> f32 {
        let duration = i128::from(self.end_timing.0) - i128::from(self.timing.0);
        if duration == 0 {
            return 0.0;
        }
        let elapsed = i128::from(time.0) - i128::from(self.timing.0);
        (elapsed as f64 / duration as f64) as f32
    }

    pub fn is_sized_tap(&self) -> bool {
        self.color == 3
            && self.timing == self.end_timing
            && self.start_position[1] == self.end_position[1]
            && self.line_type == crate::ArcLineType::Normal
    }
}
