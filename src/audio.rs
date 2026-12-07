use crate::config::{Config, DeviceRef};
use crate::dsp::chain::{new_update_slot, submit_update, Processor, SharedUpdates, FRAME, RATE};
use crate::dsp::resampler::Resampler;
use crate::meters::Meters;
use anyhow::{anyhow, bail, Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig};
use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

type Fault = Arc<Mutex<Option<String>>>;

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

pub struct Engine {
    _input: Stream,
    _output: Stream,
    updates: SharedUpdates,
    fault: Fault,
    pub description: String,
}

struct InputSide {
    resampler: Resampler,
    step: f64,
    frame: [f32; FRAME],
    filled: usize,
    processor: Processor,
    producer: HeapProd<f32>,
}

impl InputSide {
    fn handle(&mut self, mono: &[f32]) {
        let Self { resampler, step, frame, filled, processor, producer } = self;
        resampler.push(mono, *step, |s| {
            frame[*filled] = s;
            *filled += 1;
            if *filled == FRAME {
                *filled = 0;
                processor.process(frame);
                producer.push_slice(frame);
            }
        });
    }
}

struct OutputSide {
    resampler: Resampler,
    base_step: f64,
    consumer: HeapCons<f32>,
    target: f32,
    fill_avg: f32,
    primed: bool,
    last: f32,
    meters: Arc<Meters>,
}

impl OutputSide {
    fn next_block(&mut self, frames: usize, mut write: impl FnMut(f32)) {
        let mut fill = self.consumer.occupied_len() as f32;
        self.meters.buffer_ms.set(fill / RATE * 1000.0);
        if !self.primed {
            if fill >= self.target {
                self.primed = true;
                self.fill_avg = fill;
            } else {
                for _ in 0..frames {
                    write(0.0);
                }
                return;
            }
        }
        if fill > self.target * 4.0 {
            self.consumer.skip((fill - self.target) as usize);
            fill = self.target;
            self.fill_avg = self.target;
        }
        self.fill_avg += (fill - self.fill_avg) * 0.02;
        let err = ((self.fill_avg - self.target) / self.target).clamp(-1.0, 1.0) as f64;
        let step = self.base_step * (1.0 + 0.005 * err);
        let mut underrun = false;
        for _ in 0..frames {
            let consumer = &mut self.consumer;
            let last = &mut self.last;
            let y = self.resampler.pull(step, || match consumer.try_pop() {
                Some(s) => {
                    *last = s;
                    s
                }
                None => {
                    underrun = true;
                    *last *= 0.95;
                    *last
                }
            });
            write(y);
        }
        if underrun {
            self.primed = false;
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

fn build_input<T>(device: &Device, config: StreamConfig, channel: i32, mut side: InputSide, fault: Fault, meters: Arc<Meters>) -> Result<Stream>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = config.channels as usize;
    let pick = (channel >= 0 && (channel as usize) < channels).then_some(channel as usize);
    let mut mono: Vec<f32> = Vec::with_capacity(16384);
    let stream = device.build_input_stream(
        config,
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            mono.clear();
            for frame in data.chunks(channels) {
                let v = match pick {
                    Some(c) => f32::from_sample(frame[c]),
                    None => frame.iter().map(|&s| f32::from_sample(s)).sum::<f32>() / channels as f32,
                };
                mono.push(v);
            }
            side.handle(&mono);
        },
        move |e| report(e, "Input", &fault, &meters),
        None,
    )?;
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
            side.next_block(frames, |v| {
                let s = T::from_sample(v);
                for slot in &mut data[idx..idx + channels] {
                    *slot = s;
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

        let in_sup = input.default_input_config().context("querying input format")?;
        let out_sup = output.default_output_config().context("querying output format")?;
        let in_cfg = in_sup.config();
        let out_cfg = out_sup.config();
        if in_cfg.channels == 0 || out_cfg.channels == 0 {
            bail!("device reports zero channels");
        }
        let in_rate = in_cfg.sample_rate as f32;
        let out_rate = out_cfg.sample_rate as f32;

        let target = (cfg.buffer_ms.clamp(5.0, 500.0) * 0.001 * RATE).max(FRAME as f32);
        let ring = HeapRb::<f32>::new((target as usize) * 8 + FRAME * 8);
        let (producer, consumer) = ring.split();
        let fault: Fault = Arc::new(Mutex::new(None));
        let updates = new_update_slot();

        let input_side = InputSide {
            resampler: Resampler::new(in_rate, RATE),
            step: (in_rate / RATE) as f64,
            frame: [0.0; FRAME],
            filled: 0,
            processor: Processor::new(cfg, updates.clone(), meters.clone(), bypass),
            producer,
        };
        let output_side = OutputSide {
            resampler: Resampler::new(RATE, out_rate),
            base_step: (RATE / out_rate) as f64,
            consumer,
            target,
            fill_avg: 0.0,
            primed: false,
            last: 0.0,
            meters: meters.clone(),
        };

        let in_stream = dispatch!(in_sup.sample_format(), build_input, &input, in_cfg, cfg.input_channel, input_side, fault.clone(), meters.clone())
            .context("opening input stream")?;
        let out_stream = dispatch!(out_sup.sample_format(), build_output, &output, out_cfg, output_side, fault.clone(), meters).context("opening output stream")?;
        out_stream.play().context("starting output")?;
        in_stream.play().context("starting input")?;

        let description = format!("{} at {} hertz to {} at {} hertz", device_label(&input), in_cfg.sample_rate, device_label(&output), out_cfg.sample_rate);
        Ok(Self { _input: in_stream, _output: out_stream, updates, fault, description })
    }

    pub fn update(&self, cfg: &Config) {
        submit_update(&self.updates, cfg);
    }

    pub fn fault(&self) -> Option<String> {
        self.fault.lock().ok().and_then(|f| f.clone())
    }
}
