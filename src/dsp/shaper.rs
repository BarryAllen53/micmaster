const SAME_SAMPLE: f64 = 1e-5;

pub fn ln_cosh(x: f64) -> f64 {
    let a = x.abs();
    a + (-2.0 * a).exp().ln_1p() - std::f64::consts::LN_2
}

#[derive(Clone, Copy, Default)]
pub struct Shaper {
    last: f64,
    last_integral: Option<f64>,
}

impl Shaper {
    #[inline]
    pub fn excess(&mut self, x: f32, curve: impl Fn(f64) -> f64, integral: impl Fn(f64) -> f64) -> f32 {
        let x = x as f64;
        let area = integral(x);
        let before = self.last_integral.unwrap_or_else(|| integral(self.last));
        let step = x - self.last;
        let middle = 0.5 * (x + self.last);
        let shaped = if step.abs() < SAME_SAMPLE { curve(middle) } else { (area - before) / step };
        self.last = x;
        self.last_integral = Some(area);
        (shaped - middle) as f32
    }

    pub fn adopt(&mut self, old: &Shaper) {
        self.last = old.last;
    }
}
