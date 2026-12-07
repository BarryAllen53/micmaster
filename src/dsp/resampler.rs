use super::filters::Biquad;

pub struct Resampler {
    hist: [f32; 4],
    frac: f64,
    anti_alias: Option<[Biquad; 2]>,
}

#[inline]
pub fn hermite(h: &[f32; 4], t: f32) -> f32 {
    let c0 = h[1];
    let c1 = 0.5 * (h[2] - h[0]);
    let c2 = h[0] - 2.5 * h[1] + 2.0 * h[2] - 0.5 * h[3];
    let c3 = 0.5 * (h[3] - h[0]) + 1.5 * (h[1] - h[2]);
    ((c3 * t + c2) * t + c1) * t + c0
}

impl Resampler {
    pub fn new(in_rate: f32, out_rate: f32) -> Self {
        let anti_alias = (out_rate < in_rate).then(|| {
            let f = out_rate * 0.45;
            [Biquad::lowpass(in_rate, f, 0.541), Biquad::lowpass(in_rate, f, 1.307)]
        });
        Self { hist: [0.0; 4], frac: 0.0, anti_alias }
    }

    #[inline]
    fn feed(&mut self, s: f32) {
        let s = match &mut self.anti_alias {
            Some([a, b]) => b.process(a.process(s)),
            None => s,
        };
        self.hist = [self.hist[1], self.hist[2], self.hist[3], s];
    }

    pub fn push(&mut self, input: &[f32], step: f64, mut out: impl FnMut(f32)) {
        for &s in input {
            self.feed(s);
            while self.frac < 1.0 {
                out(hermite(&self.hist, self.frac as f32));
                self.frac += step;
            }
            self.frac -= 1.0;
        }
    }

    #[inline]
    pub fn pull(&mut self, step: f64, mut source: impl FnMut() -> f32) -> f32 {
        while self.frac >= 1.0 {
            let s = source();
            self.feed(s);
            self.frac -= 1.0;
        }
        let y = hermite(&self.hist, self.frac as f32);
        self.frac += step;
        y
    }
}
