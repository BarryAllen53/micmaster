use crate::dsp::resampler::Resampler;
use anyhow::{anyhow, bail, Context, Result};
use ogg::writing::PacketWriteEndInfo;
use ogg::PacketWriter;
use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use unsafe_libopus::{
    opus_encode_float, opus_encoder_create, opus_encoder_ctl, opus_encoder_destroy, OpusEncoder, OPUS_APPLICATION_AUDIO, OPUS_GET_LOOKAHEAD_REQUEST, OPUS_OK,
    OPUS_SET_BITRATE_REQUEST, OPUS_SET_COMPLEXITY_REQUEST,
};

pub const MIN_KBPS: f32 = 64.0;
pub const MAX_KBPS: f32 = 510.0;
const OPUS_RATE: u32 = 48_000;
const CHANNELS: usize = 2;
const PACKET_FRAMES: usize = 960;
const PACKETS_PER_PAGE: u64 = 50;
const MAX_PACKET_BYTES: usize = 4000;
const RING_SECONDS: usize = 8;
const IDLE: Duration = Duration::from_millis(20);
const SERIAL: u32 = 0x4d4d_4943;

pub struct Feed {
    producer: HeapProd<f32>,
    lost: Arc<AtomicU64>,
}

impl Feed {
    pub fn push(&mut self, block: &[f32]) {
        if self.producer.vacant_len() >= block.len() {
            self.producer.push_slice(block);
        } else {
            self.lost.fetch_add(1, Ordering::Relaxed);
        }
    }
}

pub type Tap = Arc<Mutex<Option<Feed>>>;

struct Encoder(*mut OpusEncoder);

unsafe impl Send for Encoder {}

impl Encoder {
    fn new(kbps: f32) -> Result<Self> {
        let mut status = OPUS_OK;
        let raw = unsafe { opus_encoder_create(OPUS_RATE as i32, CHANNELS as i32, OPUS_APPLICATION_AUDIO, &mut status) };
        if raw.is_null() || status != OPUS_OK {
            bail!("the Opus encoder could not start (code {status})");
        }
        let encoder = Self(raw);
        let bits = (kbps.clamp(MIN_KBPS, MAX_KBPS) * 1000.0) as i32;
        let accepted = unsafe { [opus_encoder_ctl!(raw, OPUS_SET_BITRATE_REQUEST, bits), opus_encoder_ctl!(raw, OPUS_SET_COMPLEXITY_REQUEST, 10)] };
        if accepted.iter().any(|code| *code != OPUS_OK) {
            bail!("the Opus encoder refused a bitrate of {kbps:.0} kbps");
        }
        Ok(encoder)
    }

    fn lookahead(&self) -> u64 {
        let mut samples = 0i32;
        unsafe { opus_encoder_ctl!(self.0, OPUS_GET_LOOKAHEAD_REQUEST, &mut samples) };
        samples.max(0) as u64
    }

    fn encode(&mut self, pcm: &[f32; PACKET_FRAMES * CHANNELS], packet: &mut [u8; MAX_PACKET_BYTES]) -> Result<usize> {
        let written = unsafe { opus_encode_float(self.0, pcm.as_ptr(), PACKET_FRAMES as i32, packet.as_mut_ptr(), MAX_PACKET_BYTES as i32) };
        usize::try_from(written).map_err(|_| anyhow!("Opus encoding failed (code {written})"))
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        unsafe { opus_encoder_destroy(self.0) };
    }
}

pub struct OpusFile {
    encoder: Encoder,
    ogg: PacketWriter<'static, BufWriter<File>>,
    resampler: Resampler,
    step: f64,
    direct: bool,
    pcm: [f32; PACKET_FRAMES * CHANNELS],
    filled: usize,
    skip: u64,
    heard: u64,
    packets: u64,
    waiting: Option<Vec<u8>>,
}

impl OpusFile {
    pub fn create(path: &Path, rate: f32, kbps: f32) -> Result<Self> {
        let encoder = Encoder::new(kbps)?;
        let skip = encoder.lookahead();
        let file = File::create_new(path).with_context(|| format!("creating {}", path.display()))?;
        let mut ogg = PacketWriter::new(BufWriter::new(file));
        let mut head = b"OpusHead\x01".to_vec();
        head.push(CHANNELS as u8);
        head.extend((skip as u16).to_le_bytes());
        head.extend((rate as u32).to_le_bytes());
        head.extend([0, 0, 0]);
        ogg.write_packet(head, SERIAL, PacketWriteEndInfo::EndPage, 0)?;
        let vendor = concat!("MicMaster ", env!("CARGO_PKG_VERSION")).as_bytes();
        let mut tags = b"OpusTags".to_vec();
        tags.extend((vendor.len() as u32).to_le_bytes());
        tags.extend(vendor);
        tags.extend(0u32.to_le_bytes());
        ogg.write_packet(tags, SERIAL, PacketWriteEndInfo::EndPage, 0)?;
        Ok(Self {
            encoder,
            ogg,
            resampler: Resampler::new(rate, OPUS_RATE as f32, CHANNELS),
            step: rate as f64 / OPUS_RATE as f64,
            direct: rate as u32 == OPUS_RATE,
            pcm: [0.0; PACKET_FRAMES * CHANNELS],
            filled: 0,
            skip,
            heard: 0,
            packets: 0,
            waiting: None,
        })
    }

    pub fn write(&mut self, frame: [f32; CHANNELS]) -> Result<()> {
        if self.direct {
            return self.accept(frame);
        }
        let mut ready = [[0f32; CHANNELS]; 8];
        let mut count = 0;
        self.resampler.push(&frame, self.step, |s| {
            if let Some(slot) = ready.get_mut(count) {
                slot.copy_from_slice(s);
                count += 1;
            }
        });
        ready[..count].iter().try_for_each(|f| self.accept(*f))
    }

    fn accept(&mut self, frame: [f32; CHANNELS]) -> Result<()> {
        self.heard += 1;
        self.fill(frame)
    }

    fn fill(&mut self, frame: [f32; CHANNELS]) -> Result<()> {
        self.pcm[self.filled * CHANNELS..(self.filled + 1) * CHANNELS].copy_from_slice(&frame);
        self.filled += 1;
        if self.filled == PACKET_FRAMES {
            self.filled = 0;
            self.encode()?;
        }
        Ok(())
    }

    fn encode(&mut self) -> Result<()> {
        let mut packet = [0u8; MAX_PACKET_BYTES];
        let n = self.encoder.encode(&self.pcm, &mut packet)?;
        if let Some(before) = self.waiting.replace(packet[..n].to_vec()) {
            self.packets += 1;
            let page_full = self.packets.is_multiple_of(PACKETS_PER_PAGE);
            let end = if page_full { PacketWriteEndInfo::EndPage } else { PacketWriteEndInfo::NormalPacket };
            self.ogg.write_packet(before, SERIAL, end, self.packets * PACKET_FRAMES as u64)?;
            if page_full {
                self.ogg.inner_mut().flush()?;
            }
        }
        Ok(())
    }

    pub fn finish(mut self) -> Result<()> {
        let end = self.heard + self.skip;
        while self.packets * (PACKET_FRAMES as u64) + if self.waiting.is_some() { PACKET_FRAMES as u64 } else { 0 } < end {
            self.fill([0.0; CHANNELS])?;
        }
        if let Some(last) = self.waiting.take() {
            self.ogg.write_packet(last, SERIAL, PacketWriteEndInfo::EndStream, end)?;
        }
        self.ogg.inner_mut().flush()?;
        Ok(())
    }
}

fn run(mut file: OpusFile, mut ring: HeapCons<f32>, channels: usize, done: Arc<AtomicBool>) -> Result<()> {
    let mut block = vec![0f32; channels * PACKET_FRAMES];
    loop {
        let closing = done.load(Ordering::Acquire);
        let n = ring.pop_slice(&mut block);
        for frame in block[..n].chunks_exact(channels) {
            file.write([frame[0], frame[1]])?;
        }
        if n == 0 {
            if closing {
                return file.finish();
            }
            std::thread::sleep(IDLE);
        }
    }
}

pub struct Recording {
    pub path: PathBuf,
    started: Instant,
    tap: Tap,
    lost: Arc<AtomicU64>,
    done: Arc<AtomicBool>,
    worker: Option<JoinHandle<Result<()>>>,
}

impl Recording {
    pub fn start(tap: &Tap, path: PathBuf, rate: f32, channels: usize, kbps: f32) -> Result<Self> {
        let file = OpusFile::create(&path, rate, kbps)?;
        let (producer, consumer) = HeapRb::<f32>::new(rate as usize * RING_SECONDS * channels).split();
        let lost = Arc::new(AtomicU64::new(0));
        let done = Arc::new(AtomicBool::new(false));
        let finished = done.clone();
        let worker = std::thread::Builder::new().name("recorder".to_string()).spawn(move || run(file, consumer, channels, finished)).context("starting the recorder")?;
        *tap.lock().unwrap_or_else(|e| e.into_inner()) = Some(Feed { producer, lost: lost.clone() });
        Ok(Self { path, started: Instant::now(), tap: tap.clone(), lost, done, worker: Some(worker) })
    }

    pub fn seconds(&self) -> u64 {
        self.started.elapsed().as_secs()
    }

    pub fn lost_blocks(&self) -> u64 {
        self.lost.load(Ordering::Relaxed)
    }

    pub fn failed(&self) -> bool {
        self.worker.as_ref().is_some_and(|w| w.is_finished())
    }

    pub fn finish(mut self) -> Result<PathBuf> {
        self.close()?;
        Ok(std::mem::take(&mut self.path))
    }

    fn close(&mut self) -> Result<()> {
        let feed = self.tap.lock().unwrap_or_else(|e| e.into_inner()).take();
        drop(feed);
        self.done.store(true, Ordering::Release);
        match self.worker.take() {
            Some(w) => w.join().map_err(|_| anyhow!("the recorder stopped unexpectedly"))?,
            None => Ok(()),
        }
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

pub fn folder() -> Result<PathBuf> {
    use winapi::um::combaseapi::CoTaskMemFree;
    use winapi::um::knownfolders::FOLDERID_Music;
    use winapi::um::shlobj::SHGetKnownFolderPath;
    let mut raw: *mut u16 = std::ptr::null_mut();
    let code = unsafe { SHGetKnownFolderPath(&FOLDERID_Music, 0, std::ptr::null_mut(), &mut raw) };
    let music = (code == 0 && !raw.is_null()).then(|| unsafe {
        let len = (0..).take_while(|i| *raw.add(*i) != 0).count();
        std::ffi::OsString::from_wide(std::slice::from_raw_parts(raw, len))
    });
    unsafe { CoTaskMemFree(raw.cast()) };
    let dir = PathBuf::from(music.ok_or_else(|| anyhow!("the Music folder could not be found"))?).join("MicMaster");
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    Ok(dir)
}

pub fn new_path() -> Result<PathBuf> {
    let mut t = winapi::um::minwinbase::SYSTEMTIME::default();
    unsafe { winapi::um::sysinfoapi::GetLocalTime(&mut t) };
    let stem = format!("MicMaster {:04}-{:02}-{:02} {:02}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    let dir = folder()?;
    let first = dir.join(format!("{stem}.opus"));
    Ok(std::iter::once(first).chain((2..).map(|n| dir.join(format!("{stem} ({n}).opus")))).find(|p| !p.exists()).unwrap_or_default())
}

pub fn open_folder() -> Result<()> {
    let dir = folder()?;
    std::process::Command::new("explorer.exe").arg(&dir).spawn().with_context(|| format!("opening {}", dir.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests;
