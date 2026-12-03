use super::{
    super::ProjectResult,
    pcm::{Mix, PcmMixer, PlaybackRequest},
};
use arcade_playback::OutputTiming;
use concurrent_queue::ConcurrentQueue;
use cpal::{
    Device, FromSample, SampleFormat, SizedSample, Stream, StreamConfig, StreamInstant,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    thread,
    time::Duration,
};

const BLOCK_FRAMES: usize = 256;
const BLOCKS: usize = 32;

pub(super) struct Volume {
    pub music: AtomicU8,
    pub effects: AtomicU8,
}
impl Default for Volume {
    fn default() -> Self {
        Self {
            music: AtomicU8::new(100),
            effects: AtomicU8::new(100),
        }
    }
}
struct Block {
    data: Box<[Mix]>,
    len: usize,
}
#[derive(Copy, Clone)]
struct Anchor {
    at: StreamInstant,
    first: u64,
    frames: u64,
}

struct Buffers {
    ready: ConcurrentQueue<Block>,
    free: ConcurrentQueue<Block>,
    anchors: ConcurrentQueue<Anchor>,
    stopped: AtomicBool,
    failed: AtomicBool,
}
impl Buffers {
    fn on_stream_error(&self, kind: cpal::ErrorKind) {
        if !matches!(
            kind,
            cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied
        ) {
            self.failed.store(true, Ordering::Release);
        }
    }
    fn new(channels: usize) -> Self {
        let free = ConcurrentQueue::bounded(BLOCKS);
        for _ in 0..BLOCKS {
            let _ = free.push(Block {
                data: vec![Mix::default(); BLOCK_FRAMES * channels].into_boxed_slice(),
                len: 0,
            });
        }
        Self {
            ready: ConcurrentQueue::bounded(BLOCKS),
            free,
            anchors: ConcurrentQueue::bounded(256),
            stopped: AtomicBool::new(false),
            failed: AtomicBool::new(false),
        }
    }
}
struct Output {
    buffers: Arc<Buffers>,
    current: Option<Block>,
    offset: usize,
    played: u64,
    channels: usize,
    volume: Arc<Volume>,
}
impl Output {
    fn write<T: SizedSample + FromSample<f32>>(&mut self, out: &mut [T], at: StreamInstant) {
        let music = f32::from(self.volume.music.load(Ordering::Relaxed)) / 100.;
        let effects = f32::from(self.volume.effects.load(Ordering::Relaxed)) / 100.;
        let mut filled = 0;
        while filled < out.len() {
            if self.current.is_none() {
                self.current = self.buffers.ready.pop().ok();
                self.offset = 0;
            }
            let Some(block) = self.current.as_ref() else {
                break;
            };
            let count = (block.len - self.offset).min(out.len() - filled);
            for (dst, sample) in out[filled..filled + count]
                .iter_mut()
                .zip(&block.data[self.offset..])
            {
                *dst =
                    T::from_sample((sample.music * music + sample.effect * effects).clamp(-1., 1.));
            }
            self.offset += count;
            filled += count;
            if self.offset == block.len {
                let _ = self.buffers.free.push(self.current.take().unwrap());
            }
        }
        out[filled..].fill(T::EQUILIBRIUM);
        let frames = (filled / self.channels) as u64;
        let _ = self.buffers.anchors.force_push(Anchor {
            at,
            first: self.played,
            frames,
        });
        self.played += frames;
    }
    fn build<T: SizedSample + FromSample<f32>>(
        mut self,
        device: &Device,
        config: StreamConfig,
    ) -> Result<Stream, cpal::Error> {
        let buffers = self.buffers.clone();
        device.build_output_stream(
            config,
            move |out: &mut [T], info| self.write(out, info.timestamp().playback),
            move |error| buffers.on_stream_error(error.kind()),
            None,
        )
    }
}

/// Each stream owns its queues. Dropping a generation disconnects its samples and clock together.
pub(super) struct MusicStream {
    stream: Stream,
    buffers: Arc<Buffers>,
    pending: Option<Anchor>,
    audible: Option<Anchor>,
    hz: u32,
    timing: OutputTiming,
    chart_ms: i64,
}
impl MusicStream {
    pub fn start(request: PlaybackRequest, volume: Arc<Volume>) -> ProjectResult<Self> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or_else(|| io::Error::other("没有默认音频输出设备"))?;
        let default = device.default_output_config()?;
        let config = default.config();
        let hz = config.sample_rate;
        let channels = usize::from(config.channels);
        let buffers = Arc::new(Buffers::new(channels));
        let output = Output {
            buffers: buffers.clone(),
            current: None,
            offset: 0,
            played: 0,
            channels,
            volume,
        };
        let stream = match default.sample_format() {
            SampleFormat::F32 => output.build::<f32>(&device, config),
            SampleFormat::F64 => output.build::<f64>(&device, config),
            SampleFormat::I16 => output.build::<i16>(&device, config),
            SampleFormat::I24 => output.build::<cpal::I24>(&device, config),
            SampleFormat::I32 => output.build::<i32>(&device, config),
            SampleFormat::U8 => output.build::<u8>(&device, config),
            format => return Err(io::Error::other(format!("不支持的输出格式 {format}")).into()),
        }?;
        let session = Self {
            stream,
            buffers: buffers.clone(),
            pending: None,
            audible: None,
            hz,
            timing: OutputTiming::new(request.rate, request.source_ms),
            chart_ms: request.chart_ms,
        };
        thread::Builder::new()
            .name("arcade-pcm".into())
            .spawn(move || {
                let mut mix = match PcmMixer::open(request, hz, channels as u16) {
                    Ok(mix) => mix,
                    Err(err) => {
                        eprintln!("音频解码失败。{err}");
                        buffers.failed.store(true, Ordering::Release);
                        return;
                    }
                };
                while !buffers.stopped.load(Ordering::Acquire) {
                    let Ok(mut block) = buffers.free.pop() else {
                        thread::sleep(Duration::from_millis(2));
                        continue;
                    };
                    block.len = mix.fill(&mut block.data);
                    if block.len == 0 {
                        break;
                    }
                    let _ = buffers.ready.push(block);
                }
            })?;
        session.stream.play()?;
        Ok(session)
    }
    pub fn failed(&self) -> bool {
        self.buffers.failed.load(Ordering::Acquire)
    }
    pub fn chart_time(&mut self) -> i64 {
        let now = self.stream.now();
        while let Some(anchor) = self
            .pending
            .take()
            .or_else(|| self.buffers.anchors.pop().ok())
        {
            if anchor.at > now {
                self.pending = Some(anchor);
                break;
            }
            self.audible = Some(anchor);
        }
        let frames = self
            .audible
            .map_or(0, |anchor| anchor.frames_at(now, self.hz));
        self.chart_ms + self.timing.elapsed_ms(frames, self.hz)
    }
}
impl Anchor {
    fn frames_at(self, now: StreamInstant, hz: u32) -> u64 {
        let passed =
            (now.duration_since(self.at).as_nanos() * u128::from(hz) / 1_000_000_000) as u64;
        self.first + passed.min(self.frames)
    }
}
impl Drop for MusicStream {
    fn drop(&mut self) {
        self.buffers.stopped.store(true, Ordering::Release);
    }
}
