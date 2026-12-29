use super::filters::{adopt_all, Biquad, Lr4, BUTTERWORTH_Q};

#[derive(Clone)]
struct Path {
    low: Option<Lr4>,
    high: Option<Lr4>,
    align: Vec<Biquad>,
}

pub struct Crossover {
    bands: Vec<Vec<Path>>,
    rest: Vec<f32>,
    band: Vec<f32>,
    out: Vec<f32>,
}

impl Crossover {
    pub fn new(fs: f32, crossovers: &[f32], channels: usize) -> Self {
        let mut freqs: Vec<f32> = Vec::with_capacity(crossovers.len());
        for &f in crossovers {
            let floor = freqs.last().map_or(20.0, |p| p * 1.5);
            freqs.push(f.max(floor).min(fs * 0.45));
        }
        let bands = (0..=freqs.len())
            .map(|i| {
                let path = Path {
                    low: freqs.get(i).map(|&f| Lr4::lowpass(fs, f)),
                    high: (i > 0).then(|| Lr4::highpass(fs, freqs[i - 1])),
                    align: freqs.iter().skip(i + 1).map(|&f| Biquad::allpass(fs, f, BUTTERWORTH_Q)).collect(),
                };
                vec![path; channels]
            })
            .collect();
        Self { bands, rest: vec![0.0; channels], band: vec![0.0; channels], out: vec![0.0; channels] }
    }

    pub fn adopt(&mut self, old: &Crossover) {
        for (new, before) in self.bands.iter_mut().flatten().zip(old.bands.iter().flatten()) {
            if let (Some(n), Some(o)) = (&mut new.low, &before.low) {
                n.adopt(o);
            }
            if let (Some(n), Some(o)) = (&mut new.high, &before.high) {
                n.adopt(o);
            }
            adopt_all(&mut new.align, &before.align);
        }
    }

    #[inline]
    pub fn process(&mut self, x: &mut [f32], mut gain: impl FnMut(usize, &[f32]) -> f32) {
        self.rest.copy_from_slice(x);
        self.out.fill(0.0);
        for (i, paths) in self.bands.iter_mut().enumerate() {
            for ((path, rest), band) in paths.iter_mut().zip(self.rest.iter_mut()).zip(self.band.iter_mut()) {
                if let Some(high) = &mut path.high {
                    *rest = high.process(*rest);
                }
                let split = match &mut path.low {
                    Some(low) => low.process(*rest),
                    None => *rest,
                };
                *band = path.align.iter_mut().fold(split, |v, f| f.process(v));
            }
            let g = gain(i, &self.band);
            for (o, b) in self.out.iter_mut().zip(self.band.iter()) {
                *o += b * g;
            }
        }
        x.copy_from_slice(&self.out);
    }
}
