use crate::channels::{describe, Mapping};
use crate::config::{Config, DeviceRef};
use crate::dsp::chain::{new_update_slot, submit_update, Processor, SharedUpdates, FRAME};
use crate::dsp::flush_denormals;
use crate::dsp::resampler::Resampler;
use crate::meters::Meters;
use crate::recorder::{new_path, Recording, Tap};
use anyhow::{anyhow, bail, Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig, SupportedStreamConfig, SupportedStreamConfigRange};
use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

type Fault = Arc<Mutex<Option<String>>>;

const MAX_RATE: u32 = 192_000;
const FADE_SECONDS: f32 = 0.005;
const GROWTH_SECONDS: f32 = 0.01;
const MAX_GROWTH: f32 = 3.0;
const OVERFLOW: f32 = 4.0;
const RATE_CORRECTION: f64 = 0.003;

pub fn device_label(d: &Device) -> String {
    d.description().map(|x| x.name().to_string()).unwrap_or_else(|_| "Unknown device".to_string())
}

pub fn device_ref(d: &Device) -> DeviceRef {
    DeviceRef { name: device_label(d), id: d.id().map(|i| i.to_string()).unwrap_or_default() }
}

pub fn list_inputs(host: &cpal::Host) -> Vec<Device> {
    host.input_devices().map(|it| it.collect()).unwrap_or_default()
}

pub fn list_outputs(host: &cpal::Host) -> Vec<Device> {
    host.output_devices().map(|it| it.collect()).unwrap_or_default()
}

pub fn position_of(refs: &[DeviceRef], wanted: &DeviceRef) -> Option<usize> {
    refs.iter().position(|r| !wanted.id.is_empty() && r.id == wanted.id).or_else(|| refs.iter().position(|r| r.name == wanted.name))
}

fn find(devices: Vec<Device>, wanted: &DeviceRef) -> Option<Device> {
    let refs: Vec<DeviceRef> = devices.iter().map(device_ref).collect();
    let pos = position_of(&refs, wanted)?;
    devices.into_iter().nth(pos)
}

fn quality(f: SampleFormat) -> Option<u8> {
    Some(match f {
        SampleFormat::F32 => 9,
        SampleFormat::F64 => 8,
        SampleFormat::I32 => 7,
        SampleFormat::U32 => 6,
        SampleFormat::I24 => 5,
        SampleFormat::I16 => 4,
        SampleFormat::U16 => 3,
        SampleFormat::I8 => 2,
        SampleFormat::U8 => 1,
        _ => return None,
    })
}

fn format_label(f: SampleFormat) -> &'static str {
    match f {
        SampleFormat::F32 => "32-bit float",
        SampleFormat::F64 => "64-bit float",
        SampleFormat::I32 | SampleFormat::U32 => "32-bit",
        SampleFormat::I24 => "24-bit",
        SampleFormat::I16 | SampleFormat::U16 => "16-bit",
        _ => "8-bit",
    }
}

fn best_rate(r: &SupportedStreamConfigRange) -> u32 {
    r.max_sample_rate().min(MAX_RATE).max(r.min_sample_rate())
}

fn best_input(device: &Device) -> Result<SupportedStreamConfig> {
    let ranges: Vec<SupportedStreamConfigRange> =
        device.supported_input_configs().map(|it| it.filter(|r| quality(r.sample_format()).is_some()).collect()).unwrap_or_default();
    let best = ranges.iter().max_by_key(|r| (best_rate(r), r.channels(), quality(r.sample_format()))).and_then(|r| r.try_with_sample_rate(best_rate(r)));
    match best {
        Some(c) => Ok(c),
        None => device.default_input_config().context("querying input format"),
    }
}

fn best_output(device: &Device, rate: u32, channels: u16) -> Result<SupportedStreamConfig> {
    let default = device.default_output_config().context("querying output format")?;
    let ranges: Vec<SupportedStreamConfigRange> =
        device.supported_output_configs().map(|it| it.filter(|r| quality(r.sample_format()).is_some()).collect()).unwrap_or_default();
    let wanted = if channels == 1 { default.channels() } else { channels };
    let pick = |fits: &dyn Fn(u16) -> bool| {
        ranges
            .iter()
            .filter(|r| fits(r.channels()) && r.min_sample_rate() <= rate && rate <= r.max_sample_rate())
            .max_by_key(|r| (r.channels(), quality(r.sample_format())))
            .and_then(|r| r.try_with_sample_rate(rate))
    };
    Ok(pick(&|c| c == wanted).or_else(|| pick(&|c| c == default.channels())).or_else(|| pick(&|_| true)).unwrap_or(default))
}

pub struct Engine {
    _input: Stream,
    _output: Stream,
    updates: SharedUpdates,
    fault: Fault,
    tap: Tap,
    rate: f32,
    channels: usize,
    pub description: String,
}

struct InputSide {
    mapping: Mapping,
    device_frame: Vec<f32>,
    buf: Vec<f32>,
    out: Vec<f32>,
    filled: usize,
    processor: Processor,
    producer: HeapProd<f32>,
    tap: Tap,
}

impl InputSide {
    fn handle<T>(&mut self, data: &[T])
    where
        T: SizedSample,
        f32: FromSample<T>,
    {
        flush_denormals();
        let device_channels = self.mapping.from;
        let c = self.mapping.to;
        for frame in data.chunks_exact(device_channels) {
            for (d, s) in self.device_frame.iter_mut().zip(frame) {
                *d = f32::from_sample(*s);
            }
            let at = self.filled * c;
            self.mapping.apply(&self.device_frame, &mut self.buf[at..at + c]);
            self.filled += 1;
            if self.filled == FRAME {
                self.filled = 0;
                self.processor.process(&mut self.buf, &mut self.out);
                self.producer.push_slice(&self.out);
                if let Ok(mut tap) = self.tap.try_lock() {
                    if let Some(feed) = tap.as_mut() {
                        feed.push(&self.out);
                    }
                }
            }
        }
    }
}

struct OutputSide {
    resampler: Resampler,
    base_step: f64,
    consumer: HeapCons<f32>,
    channels: usize,
    target: f32,
    max_target: f32,
    fill_avg: f32,
    primed: bool,
    skipping: bool,
    gain: f32,
    fade: f32,
    last: Vec<f32>,
    frame: Vec<f32>,
    mapping: Mapping,
    mapped: Vec<f32>,
    rate: f32,
    meters: Arc<Meters>,
}

impl OutputSide {
    fn next_block(&mut self, frames: usize, mut write: impl FnMut(&[f32])) {
        flush_denormals();
        let c = self.channels;
        let fill = (self.consumer.occupied_len() / c) as f32;
        self.meters.buffer_ms.set(fill / self.rate * 1000.0);
        if !self.primed {
            if fill >= self.target {
                self.primed = true;
                self.fill_avg = fill;
                self.gain = 0.0;
            } else {
                self.mapped.fill(0.0);
                for _ in 0..frames {
                    write(&self.mapped);
                }
                return;
            }
        }
        if fill > self.target * OVERFLOW && !self.skipping {
            self.skipping = true;
            self.meters.xruns.fetch_add(1, Ordering::Relaxed);
        }
        self.fill_avg += (fill - self.fill_avg) * 0.02;
        let err = ((self.fill_avg - self.target) / self.target).clamp(-1.0, 1.0) as f64;
        let step = self.base_step * (1.0 + RATE_CORRECTION * err);
        let mut underrun = false;
        for _ in 0..frames {
            let Self { resampler, consumer, last, frame, .. } = self;
            resampler.pull(step, frame, |s| {
                if consumer.occupied_len() >= c {
                    consumer.pop_slice(s);
                    last.copy_from_slice(s);
                } else {
                    underrun = true;
                    for (v, l) in s.iter_mut().zip(last.iter_mut()) {
                        *l *= 0.95;
                        *v = *l;
                    }
                }
            });
            if self.skipping {
                self.gain = (self.gain - self.fade).max(0.0);
                if self.gain == 0.0 {
                    let excess = (self.consumer.occupied_len() / c).saturating_sub(self.target as usize);
                    self.consumer.skip(excess * c);
                    self.fill_avg = self.target;
                    self.skipping = false;
                }
            } else {
                self.gain = (self.gain + self.fade).min(1.0);
            }
            let gain = self.gain;
            self.frame.iter_mut().for_each(|v| *v *= gain);
            self.mapping.apply(&self.frame, &mut self.mapped);
            write(&self.mapped);
        }
        if underrun {
            self.primed = false;
            self.skipping = false;
            self.target = (self.target + GROWTH_SECONDS * self.rate).min(self.max_target);
            self.meters.xruns.fetch_add(1, Ordering::Relaxed);
        }
    }
}

fn report(e: cpal::Error, label: &str, fault: &Fault, meters: &Meters) {
    if matches!(e.kind(), cpal::ErrorKind::Xrun) {
        meters.xruns.fetch_add(1, Ordering::Relaxed);
    } else if let Ok(mut f) = fault.lock() {
        f.get_or_insert_with(|| format!("{label} device error: {e}"));
    }
}

fn build_input<T>(device: &Device, config: StreamConfig, mut side: InputSide, fault: Fault, meters: Arc<Meters>) -> Result<Stream>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let stream =
        device.build_input_stream(config, move |data: &[T], _: &cpal::InputCallbackInfo| side.handle(data), move |e| report(e, "Input", &fault, &meters), None)?;
    Ok(stream)
}

fn build_output<T>(device: &Device, config: StreamConfig, mut side: OutputSide, fault: Fault, meters: Arc<Meters>) -> Result<Stream>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = config.channels as usize;
    let stream = device.build_output_stream(
        config,
        move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
            let frames = data.len() / channels;
            let mut idx = 0;
            side.next_block(frames, |frame| {
                for (slot, v) in data[idx..idx + channels].iter_mut().zip(frame) {
                    *slot = T::from_sample(*v);
                }
                idx += channels;
            });
        },
        move |e| report(e, "Output", &fault, &meters),
        None,
    )?;
    Ok(stream)
}

macro_rules! dispatch {
    ($fmt:expr, $f:ident, $($arg:expr),*) => {
        match $fmt {
            SampleFormat::F32 => $f::<f32>($($arg),*),
            SampleFormat::F64 => $f::<f64>($($arg),*),
            SampleFormat::I16 => $f::<i16>($($arg),*),
            SampleFormat::I24 => $f::<cpal::I24>($($arg),*),
            SampleFormat::I32 => $f::<i32>($($arg),*),
            SampleFormat::I8 => $f::<i8>($($arg),*),
            SampleFormat::U8 => $f::<u8>($($arg),*),
            SampleFormat::U16 => $f::<u16>($($arg),*),
            SampleFormat::U32 => $f::<u32>($($arg),*),
            other => Err(anyhow!("unsupported sample format {other:?}")),
        }
    };
}

impl Engine {
    pub fn start(cfg: &Config, meters: Arc<Meters>, bypass: Arc<AtomicBool>) -> Result<Self> {
        let host = cpal::default_host();
        let in_ref = cfg.input_device.as_ref().ok_or_else(|| anyhow!("no input device selected"))?;
        let out_ref = cfg.output_device.as_ref().ok_or_else(|| anyhow!("no output device selected"))?;
        let input = find(list_inputs(&host), in_ref).ok_or_else(|| anyhow!("input device \"{}\" not found", in_ref.name))?;
        let output = find(list_outputs(&host), out_ref).ok_or_else(|| anyhow!("output device \"{}\" not found", out_ref.name))?;

        let in_sup = best_input(&input)?;
        if in_sup.channels() == 0 {
            bail!("the input device reports zero channels");
        }
        let in_mapping = Mapping::for_input(cfg.channels, in_sup.channels() as usize);
        let channels = in_mapping.to;
        let out_channels_chain = channels.max(2);
        let rate = in_sup.sample_rate();
        let out_sup = best_output(&output, rate, out_channels_chain as u16)?;
        if out_sup.channels() == 0 {
            bail!("the output device reports zero channels");
        }
        let in_cfg = in_sup.config();
        let out_cfg = out_sup.config();
        let fs = rate as f32;
        let out_rate = out_cfg.sample_rate as f32;

        let target = (cfg.buffer_ms.clamp(5.0, 500.0) * 0.001 * fs).max(FRAME as f32);
        let max_target = target * MAX_GROWTH;
        let ring = HeapRb::<f32>::new(((max_target * (OVERFLOW + 1.0)) as usize + FRAME * 8) * out_channels_chain);
        let tap: Tap = Arc::new(Mutex::new(None));
        let (producer, consumer) = ring.split();
        let fault: Fault = Arc::new(Mutex::new(None));
        let updates = new_update_slot(fs, channels);

        let input_side = InputSide {
            device_frame: vec![0.0; in_mapping.from],
            buf: vec![0.0; FRAME * channels],
            out: vec![0.0; FRAME * out_channels_chain],
            filled: 0,
            processor: Processor::new(cfg, updates.clone(), meters.clone(), bypass),
            producer,
            tap: tap.clone(),
            mapping: in_mapping,
        };
        let out_channels = out_cfg.channels as usize;
        let output_side = OutputSide {
            resampler: Resampler::new(fs, out_rate, out_channels_chain),
            base_step: (fs / out_rate) as f64,
            consumer,
            channels: out_channels_chain,
            target,
            max_target,
            fill_avg: 0.0,
            primed: false,
            skipping: false,
            gain: 0.0,
            fade: 1.0 / (FADE_SECONDS * out_rate),
            last: vec![0.0; out_channels_chain],
            frame: vec![0.0; out_channels_chain],
            mapping: Mapping::new(out_channels_chain, out_channels),
            mapped: vec![0.0; out_channels],
            rate: fs,
            meters: meters.clone(),
        };

        let in_stream = dispatch!(in_sup.sample_format(), build_input, &input, in_cfg, input_side, fault.clone(), meters.clone()).context("opening input stream")?;
        let out_stream = dispatch!(out_sup.sample_format(), build_output, &output, out_cfg, output_side, fault.clone(), meters).context("opening output stream")?;
        out_stream.play().context("starting output")?;
        in_stream.play().context("starting input")?;

        let description = format!(
            "{}, {}, {} hertz, {}, processed as {}, to {}, {}, {} hertz, {}",
            device_label(&input),
            describe(in_sup.channels() as usize),
            rate,
            format_label(in_sup.sample_format()),
            describe(channels),
            device_label(&output),
            describe(out_channels),
            out_sup.sample_rate(),
            format_label(out_sup.sample_format()),
        );
        Ok(Self { _input: in_stream, _output: out_stream, updates, fault, tap, rate: fs, channels: out_channels_chain, description })
    }

    pub fn update(&self, cfg: &Config) {
        submit_update(&self.updates, cfg);
    }

    pub fn record(&self, kbps: f32) -> Result<Recording> {
        Recording::start(&self.tap, new_path()?, self.rate, self.channels, kbps)
    }

    pub fn fault(&self) -> Option<String> {
        self.fault.lock().ok().and_then(|f| f.clone())
    }
}

#[cfg(test)]
mod tests;
