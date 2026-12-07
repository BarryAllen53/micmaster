use crate::config::ChannelMode;
use std::f32::consts::FRAC_1_SQRT_2;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Speaker {
    FrontLeft,
    FrontRight,
    Center,
    Lfe,
    BackLeft,
    BackRight,
    SideLeft,
    SideRight,
    BackCenter,
    Extra(usize),
}

use Speaker::*;

fn layout(n: usize) -> Vec<Speaker> {
    match n {
        1 => vec![Center],
        2 => vec![FrontLeft, FrontRight],
        3 => vec![FrontLeft, FrontRight, Center],
        4 => vec![FrontLeft, FrontRight, BackLeft, BackRight],
        5 => vec![FrontLeft, FrontRight, Center, BackLeft, BackRight],
        6 => vec![FrontLeft, FrontRight, Center, Lfe, BackLeft, BackRight],
        7 => vec![FrontLeft, FrontRight, Center, Lfe, BackLeft, BackRight, BackCenter],
        8 => vec![FrontLeft, FrontRight, Center, Lfe, BackLeft, BackRight, SideLeft, SideRight],
        _ => (0..n)
            .map(|i| match i {
                0 => FrontLeft,
                1 => FrontRight,
                _ => Extra(i),
            })
            .collect(),
    }
}

fn destinations(s: Speaker, target: &[Speaker], mono_source: bool) -> Vec<(Speaker, f32)> {
    let has = |t: Speaker| target.contains(&t);
    let pair = |a: Speaker, b: Speaker, w: f32| if has(a) && has(b) { Some(vec![(a, w), (b, w)]) } else { None };
    let one = |a: Speaker, w: f32| has(a).then(|| vec![(a, w)]);
    if mono_source {
        let fronts: Vec<(Speaker, f32)> = [FrontLeft, FrontRight, Center].into_iter().filter(|t| has(*t)).map(|t| (t, 1.0)).collect();
        return if fronts.is_empty() { target.iter().map(|t| (*t, 1.0)).collect() } else { fronts };
    }
    if has(s) {
        return vec![(s, 1.0)];
    }
    let found = match s {
        Lfe => Some(Vec::new()),
        Center => pair(FrontLeft, FrontRight, FRAC_1_SQRT_2),
        FrontLeft | FrontRight => None,
        BackLeft => one(SideLeft, 1.0).or_else(|| one(FrontLeft, FRAC_1_SQRT_2)),
        BackRight => one(SideRight, 1.0).or_else(|| one(FrontRight, FRAC_1_SQRT_2)),
        SideLeft => one(BackLeft, 1.0).or_else(|| one(FrontLeft, FRAC_1_SQRT_2)),
        SideRight => one(BackRight, 1.0).or_else(|| one(FrontRight, FRAC_1_SQRT_2)),
        BackCenter => pair(BackLeft, BackRight, FRAC_1_SQRT_2).or_else(|| pair(FrontLeft, FrontRight, FRAC_1_SQRT_2)),
        Extra(i) => one(if i % 2 == 0 { FrontLeft } else { FrontRight }, FRAC_1_SQRT_2),
    };
    found.unwrap_or_else(|| one(Center, 1.0).unwrap_or_default())
}

pub fn matrix(from: usize, to: usize) -> Vec<f32> {
    let mut m = vec![0f32; from * to];
    if from == to {
        for i in 0..from {
            m[i * from + i] = 1.0;
        }
        return m;
    }
    let source = layout(from);
    let target = layout(to);
    for (j, s) in source.iter().enumerate() {
        for (t, w) in destinations(*s, &target, from == 1) {
            if let Some(i) = target.iter().position(|x| *x == t) {
                m[i * from + j] += w;
            }
        }
    }
    for row in m.chunks_mut(from) {
        let sum: f32 = row.iter().sum();
        if sum > 1.0 {
            row.iter_mut().for_each(|w| *w /= sum);
        }
    }
    m
}

pub struct Mapping {
    pub from: usize,
    pub to: usize,
    weights: Vec<f32>,
    identity: bool,
}

impl Mapping {
    pub fn new(from: usize, to: usize) -> Self {
        Self::with_weights(from, to, matrix(from, to))
    }

    fn with_weights(from: usize, to: usize, weights: Vec<f32>) -> Self {
        let identity = from == to && (0..from).all(|i| (0..from).all(|j| weights[i * from + j] == if i == j { 1.0 } else { 0.0 }));
        Self { from, to, weights, identity }
    }

    pub fn for_input(mode: ChannelMode, device: usize) -> Self {
        let device = device.max(1);
        match mode {
            ChannelMode::Automatic => Self::new(device, device),
            ChannelMode::Mono => Self::new(device, 1),
            ChannelMode::Stereo => Self::new(device, 2),
            ChannelMode::Surround51 => Self::new(device, 6),
            ChannelMode::Surround71 => Self::new(device, 8),
            ChannelMode::Single(n) if (n as usize) < device => {
                let mut w = vec![0.0; device];
                w[n as usize] = 1.0;
                Self::with_weights(device, 1, w)
            }
            ChannelMode::Single(_) => Self::new(device, 1),
        }
    }

    #[inline]
    pub fn apply(&self, input: &[f32], out: &mut [f32]) {
        if self.identity {
            out.copy_from_slice(input);
            return;
        }
        for (o, row) in out.iter_mut().zip(self.weights.chunks(self.from)) {
            *o = row.iter().zip(input).map(|(w, x)| w * x).sum();
        }
    }
}

pub fn describe(n: usize) -> String {
    match n {
        1 => "mono".to_string(),
        2 => "stereo".to_string(),
        6 => "5.1 surround".to_string(),
        8 => "7.1 surround".to_string(),
        n => format!("{n} channels"),
    }
}
