use std::f64::consts::PI;

pub struct Fft {
    n: usize,
    rev: Vec<usize>,
    cos: Vec<f32>,
    sin: Vec<f32>,
}

impl Fft {
    pub fn new(n: usize) -> Self {
        assert!(n.is_power_of_two() && n >= 2);
        let bits = n.trailing_zeros();
        let rev = (0..n).map(|i| i.reverse_bits() >> (usize::BITS - bits)).collect();
        let half = n / 2;
        let cos = (0..half).map(|k| (2.0 * PI * k as f64 / n as f64).cos() as f32).collect();
        let sin = (0..half).map(|k| (2.0 * PI * k as f64 / n as f64).sin() as f32).collect();
        Self { n, rev, cos, sin }
    }

    pub fn run(&self, re: &mut [f32], im: &mut [f32], inverse: bool) {
        let n = self.n;
        for (i, &j) in self.rev.iter().enumerate() {
            if j > i {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let sign = if inverse { 1.0 } else { -1.0 };
        let mut size = 2;
        while size <= n {
            let half = size / 2;
            let step = n / size;
            for start in (0..n).step_by(size) {
                for k in 0..half {
                    let wr = self.cos[k * step];
                    let wi = sign * self.sin[k * step];
                    let a = start + k;
                    let b = a + half;
                    let tr = re[b] * wr - im[b] * wi;
                    let ti = re[b] * wi + im[b] * wr;
                    re[b] = re[a] - tr;
                    im[b] = im[a] - ti;
                    re[a] += tr;
                    im[a] += ti;
                }
            }
            size *= 2;
        }
        if inverse {
            let scale = 1.0 / n as f32;
            re.iter_mut().for_each(|v| *v *= scale);
            im.iter_mut().for_each(|v| *v *= scale);
        }
    }
}

pub struct RealFft {
    n: usize,
    half: Fft,
    cos: Vec<f32>,
    sin: Vec<f32>,
}

impl RealFft {
    pub fn new(n: usize) -> Self {
        assert!(n.is_power_of_two() && n >= 4);
        let quarter = n / 4;
        let cos = (0..=quarter).map(|k| (2.0 * PI * k as f64 / n as f64).cos() as f32).collect();
        let sin = (0..=quarter).map(|k| (2.0 * PI * k as f64 / n as f64).sin() as f32).collect();
        Self { n, half: Fft::new(n / 2), cos, sin }
    }

    pub fn bins(&self) -> usize {
        self.n / 2 + 1
    }

    pub fn forward(&self, x: &[f32], re: &mut [f32], im: &mut [f32]) {
        let m = self.n / 2;
        for i in 0..m {
            re[i] = x[2 * i];
            im[i] = x[2 * i + 1];
        }
        self.half.run(&mut re[..m], &mut im[..m], false);
        re[m] = re[0];
        im[m] = im[0];
        for k in 0..=m / 2 {
            let j = m - k;
            let (ar, ai, br, bi) = (re[k], im[k], re[j], im[j]);
            let (er, ei) = (0.5 * (ar + br), 0.5 * (ai - bi));
            let (or, oi) = (0.5 * (ai + bi), -0.5 * (ar - br));
            let (wr, wi) = (self.cos[k], -self.sin[k]);
            let (tr, ti) = (wr * or - wi * oi, wr * oi + wi * or);
            re[k] = er + tr;
            im[k] = ei + ti;
            re[j] = er - tr;
            im[j] = -(ei - ti);
        }
    }

    pub fn inverse(&self, re: &mut [f32], im: &mut [f32], x: &mut [f32]) {
        let m = self.n / 2;
        for k in 0..=m / 2 {
            let j = m - k;
            let (ar, ai, br, bi) = (re[k], im[k], re[j], im[j]);
            let (er, ei) = (0.5 * (ar + br), 0.5 * (ai - bi));
            let (dr, di) = (0.5 * (ar - br), 0.5 * (ai + bi));
            let (wr, wi) = (self.cos[k], self.sin[k]);
            let (or, oi) = (dr * wr - di * wi, dr * wi + di * wr);
            re[k] = er - oi;
            im[k] = ei + or;
            if j != k {
                re[j] = er + oi;
                im[j] = or - ei;
            }
        }
        self.half.run(&mut re[..m], &mut im[..m], true);
        for i in 0..m {
            x[2 * i] = re[i];
            x[2 * i + 1] = im[i];
        }
    }
}
