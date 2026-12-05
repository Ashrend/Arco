use super::{
    super::{AudioOutputSettings, ProjectResult},
    pcm::{ClipCache, Mix, PcmMixer, PlaybackRequest},
};
use arcade_playback::OutputTiming;
use concurrent_queue::ConcurrentQueue;
use cpal::{
    BufferSize, Device, FromSample, SampleFormat, SizedSample, Stream, StreamConfig, StreamInstant,
    SupportedBufferSize, SupportedStreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::{
    io,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering},
    },
    thread::{self, Thread},
    time::Duration,
};

const BLOCK_FRAMES: u32 = 128;
const UNKNOWN_LATENCY: u64 = u64::MAX;

pub fn available_audio_apis() -> Vec<&'static str> {
    cpal::available_hosts()
        .into_iter()
        .map(|host| host.name())
        .collect()
}

pub struct AudioApiChoice {
    pub api: &'static str,
    pub driver: Option<String>,
}

impl AudioApiChoice {
    pub fn label(&self) -> String {
        self.driver.as_ref().map_or_else(
            || self.api.into(),
            |driver| format!("{} · {driver}", self.api),
        )
    }
}

pub fn audio_api_choices() -> Vec<AudioApiChoice> {
    let mut choices = Vec::new();
    for host in cpal::available_hosts() {
        let api = host.name();
        // ASIO supplies individual drivers and has no system-default device.
        if api == "ASIO" {
            if let Ok(host) = cpal::host_from_id(host)
                && let Ok(devices) = host.devices()
            {
                choices.extend(devices.filter_map(|device| {
                    Some(AudioApiChoice {
                        api,
                        driver: Some(device.description().ok()?.name().to_owned()),
                    })
                }));
            }
        } else {
            choices.push(AudioApiChoice { api, driver: None });
        }
    }
    choices
}

pub(super) fn output_device(
    settings: &AudioOutputSettings,
) -> ProjectResult<(&'static str, Device)> {
    let host = match settings.api.as_deref() {
        None => cpal::default_host(),
        Some(name) => {
            let id = cpal::available_hosts()
                .into_iter()
                .find(|host| host.name() == name)
                .ok_or_else(|| io::Error::other(format!("音频 API {name} 当前不可用")))?;
            cpal::host_from_id(id)?
        }
    };
    let api = host.id().name();
    let device = if let Some(driver) = settings.driver.as_deref().filter(|_| api == "ASIO") {
        host.devices()?
            .find(|device| {
                device
                    .description()
                    .is_ok_and(|description| description.name() == driver)
            })
            .ok_or_else(|| io::Error::other(format!("ASIO 驱动 {driver} 当前不可用")))?
    } else {
        host.default_output_device()
            .ok_or_else(|| io::Error::other(format!("{api} 没有默认音频输出设备")))?
    };
    Ok((api, device))
}

pub(super) fn device_buffer(default: &SupportedStreamConfig, requested: u32) -> u32 {
    let preferred = if requested == 0 {
        (default.sample_rate() / 200).max(64)
    } else {
        requested
    };
    match *default.buffer_size() {
        SupportedBufferSize::Range { min, max } => preferred.clamp(min, max).max(1),
        SupportedBufferSize::Unknown => preferred,
    }
}

struct BufferPlan {
    blocks: usize,
    start_blocks: usize,
}

impl BufferPlan {
    fn new(hz: u32, device_frames: u32, input_frames: u32) -> Self {
        let device_blocks = device_frames.min(65_536).div_ceil(BLOCK_FRAMES) as usize;
        let input_frames = if input_frames == 0 {
            (hz / 25).clamp(512, 16_384)
        } else {
            input_frames
        };
        let start_blocks = (device_blocks * 2).max(2);
        let blocks = (input_frames.div_ceil(BLOCK_FRAMES) as usize).max(start_blocks);
        Self {
            blocks,
            start_blocks,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct AudioStatus {
    pub api: &'static str,
    pub sample_rate: u32,
    pub device_frames: u32,
    pub input_frames: u32,
    /// Host estimate from callback invocation to playback of its first frame.
    pub output_latency: Option<Duration>,
    pub underruns: u32,
}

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
    start_blocks: usize,
    ready: ConcurrentQueue<Block>,
    free: ConcurrentQueue<Block>,
    anchors: ConcurrentQueue<Anchor>,
    producer: OnceLock<Thread>,
    producer_done: AtomicBool,
    stopped: AtomicBool,
    failed: AtomicBool,
    callback_frames: AtomicU32,
    latency_ns: AtomicU64,
    underruns: AtomicU32,
}
impl Buffers {
    fn on_stream_error(&self, kind: cpal::ErrorKind) {
        match kind {
            cpal::ErrorKind::Xrun => {
                self.underruns.fetch_add(1, Ordering::Relaxed);
            }
            cpal::ErrorKind::RealtimeDenied => {}
            _ => self.failed.store(true, Ordering::Release),
        }
    }

    fn new(channels: usize, plan: &BufferPlan) -> Self {
        let free = ConcurrentQueue::bounded(plan.blocks);
        for _ in 0..plan.blocks {
            let _ = free.push(Block {
                data: vec![Mix::default(); BLOCK_FRAMES as usize * channels].into_boxed_slice(),
                len: 0,
            });
        }
        Self {
            start_blocks: plan.start_blocks,
            ready: ConcurrentQueue::bounded(plan.blocks),
            free,
            anchors: ConcurrentQueue::bounded(256),
            producer: OnceLock::new(),
            producer_done: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
            failed: AtomicBool::new(false),
            callback_frames: AtomicU32::new(0),
            latency_ns: AtomicU64::new(UNKNOWN_LATENCY),
            underruns: AtomicU32::new(0),
        }
    }

    fn wake_producer(&self) {
        if let Some(producer) = self.producer.get() {
            producer.unpark();
        }
    }
}

struct Output {
    buffers: Arc<OnceLock<Buffers>>,
    current: Option<Block>,
    offset: usize,
    played: u64,
    channels: usize,
    volume: Arc<Volume>,
    started: bool,
    compensate: bool,
}

impl Output {
    fn write<T: SizedSample + FromSample<f32>>(
        &mut self,
        out: &mut [T],
        timestamp: cpal::OutputStreamTimestamp,
    ) {
        let Some(buffers) = self.buffers.get() else {
            out.fill(T::EQUILIBRIUM);
            return;
        };
        buffers
            .callback_frames
            .store((out.len() / self.channels) as u32, Ordering::Relaxed);
        let latency = timestamp.playback.duration_since(timestamp.callback);
        buffers.latency_ns.store(
            latency.as_nanos().min(u128::from(UNKNOWN_LATENCY - 1)) as u64,
            Ordering::Relaxed,
        );
        // The decoder can finish early on a short preview. In that case start with its remaining data.
        let done = buffers.producer_done.load(Ordering::Acquire);
        if !self.started {
            self.started =
                buffers.ready.len() >= buffers.start_blocks || (done && !buffers.ready.is_empty());
            if !self.started {
                out.fill(T::EQUILIBRIUM);
                return;
            }
        }

        let music = f32::from(self.volume.music.load(Ordering::Relaxed)) / 100.0;
        let effects = f32::from(self.volume.effects.load(Ordering::Relaxed)) / 100.0;
        let mut filled = 0;
        let mut recycled = false;
        while filled < out.len() {
            if self.current.is_none() {
                self.current = buffers.ready.pop().ok();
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
                let _ = buffers.free.push(self.current.take().unwrap());
                recycled = true;
            }
        }
        if recycled {
            buffers.wake_producer();
        }
        if filled < out.len() && !done {
            buffers.underruns.fetch_add(1, Ordering::Relaxed);
            self.started = false;
        }
        out[filled..].fill(T::EQUILIBRIUM);
        let frames = (filled / self.channels) as u64;
        let at = if self.compensate {
            timestamp.playback.max(timestamp.callback)
        } else {
            timestamp.callback
        };
        let _ = buffers.anchors.force_push(Anchor {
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
            move |out: &mut [T], info| self.write(out, info.timestamp()),
            move |error| {
                if let Some(state) = buffers.get() {
                    state.on_stream_error(error.kind());
                }
            },
            None,
        )
    }
}

/// Each stream owns its queues. Dropping a generation disconnects its samples and clock together.
pub(super) struct MusicStream {
    stream: Stream,
    buffers: Arc<OnceLock<Buffers>>,
    pending: Option<Anchor>,
    clock_anchor: Option<Anchor>,
    api: &'static str,
    hz: u32,
    device_frames: u32,
    input_frames: u32,
    timing: OutputTiming,
    chart_ms: i64,
}

impl MusicStream {
    pub fn start(
        request: PlaybackRequest,
        settings: &AudioOutputSettings,
        compensate: bool,
        volume: Arc<Volume>,
        clips: Arc<ClipCache>,
    ) -> ProjectResult<Self> {
        let (api, device) = output_device(settings)?;
        let default = device.default_output_config()?;
        let mut config = default.config();
        let hz = config.sample_rate;
        let channels = usize::from(config.channels);
        let device_frames = device_buffer(&default, settings.device_frames);
        let buffers = Arc::new(OnceLock::new());
        let build = |config| {
            let output = Output {
                buffers: buffers.clone(),
                current: None,
                offset: 0,
                played: 0,
                channels,
                volume: volume.clone(),
                started: false,
                compensate,
            };
            let stream = match default.sample_format() {
                SampleFormat::F32 => output.build::<f32>(&device, config),
                SampleFormat::F64 => output.build::<f64>(&device, config),
                SampleFormat::I8 => output.build::<i8>(&device, config),
                SampleFormat::I16 => output.build::<i16>(&device, config),
                SampleFormat::I24 => output.build::<cpal::I24>(&device, config),
                SampleFormat::I32 => output.build::<i32>(&device, config),
                SampleFormat::I64 => output.build::<i64>(&device, config),
                SampleFormat::U8 => output.build::<u8>(&device, config),
                SampleFormat::U16 => output.build::<u16>(&device, config),
                SampleFormat::U24 => output.build::<cpal::U24>(&device, config),
                SampleFormat::U32 => output.build::<u32>(&device, config),
                SampleFormat::U64 => output.build::<u64>(&device, config),
                format => return Err(io::Error::other(format!("不支持的输出格式 {format}")).into()),
            };
            Ok::<_, Box<dyn std::error::Error>>(stream?)
        };
        config.buffer_size = BufferSize::Fixed(device_frames);
        let stream = match build(config) {
            Err(_) if settings.device_frames == 0 => build(default.config())?,
            result => result?,
        };
        let device_frames = stream.buffer_size().unwrap_or(device_frames);
        let plan = BufferPlan::new(hz, device_frames, settings.input_frames);
        // CPAL reports the native period after negotiation. Initialise the queue before play().
        buffers.get_or_init(|| Buffers::new(channels, &plan));
        let session = Self {
            stream,
            buffers: buffers.clone(),
            pending: None,
            clock_anchor: None,
            api,
            hz,
            device_frames,
            input_frames: plan.blocks as u32 * BLOCK_FRAMES,
            timing: OutputTiming::new(request.rate, request.source_ms),
            chart_ms: request.chart_ms,
        };
        thread::Builder::new()
            .name("arcade-pcm".into())
            .spawn(move || {
                let buffers = buffers.get().unwrap();
                let _ = buffers.producer.set(thread::current());
                if buffers.stopped.load(Ordering::Acquire) {
                    return;
                }
                let mut mix =
                    match PcmMixer::open(request, hz, channels as u16, &clips, &buffers.stopped) {
                        Ok(mix) => mix,
                        Err(err) => {
                            eprintln!("音频解码失败。{err}");
                            buffers.failed.store(true, Ordering::Release);
                            return;
                        }
                    };
                while !buffers.stopped.load(Ordering::Acquire) {
                    let Ok(mut block) = buffers.free.pop() else {
                        thread::park();
                        continue;
                    };
                    block.len = mix.fill(&mut block.data);
                    if block.len == 0 {
                        break;
                    }
                    let _ = buffers.ready.push(block);
                }
                buffers.producer_done.store(true, Ordering::Release);
            })?;
        session.stream.play()?;
        Ok(session)
    }

    pub fn failed(&self) -> bool {
        self.buffers().failed.load(Ordering::Acquire)
    }
    fn buffers(&self) -> &Buffers {
        self.buffers.get().unwrap()
    }

    pub fn chart_time(&mut self) -> Option<i64> {
        let now = self.stream.now();
        while let Some(anchor) = self
            .pending
            .take()
            .or_else(|| self.buffers().anchors.pop().ok())
        {
            if anchor.at > now {
                self.pending = Some(anchor);
                break;
            }
            self.clock_anchor = Some(anchor);
        }
        self.clock_anchor.map(|anchor| {
            self.chart_ms.saturating_add(
                self.timing
                    .elapsed_ms(anchor.frames_at(now, self.hz), self.hz),
            )
        })
    }

    pub fn status(&self) -> AudioStatus {
        let buffers = self.buffers();
        let latency = buffers.latency_ns.load(Ordering::Relaxed);
        let observed = buffers.callback_frames.load(Ordering::Relaxed);
        AudioStatus {
            api: self.api,
            sample_rate: self.hz,
            device_frames: if observed == 0 {
                self.device_frames
            } else {
                observed
            },
            input_frames: self.input_frames,
            output_latency: (latency != UNKNOWN_LATENCY).then(|| Duration::from_nanos(latency)),
            underruns: buffers.underruns.load(Ordering::Relaxed),
        }
    }
}

impl Anchor {
    fn frames_at(self, now: StreamInstant, hz: u32) -> u64 {
        let passed = now.duration_since(self.at).as_nanos() * u128::from(hz) / 1_000_000_000;
        self.first + passed.min(u128::from(self.frames)) as u64
    }
}

impl Drop for MusicStream {
    fn drop(&mut self) {
        self.buffers().stopped.store(true, Ordering::Release);
        self.buffers().wake_producer();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pcm_buffer_covers_one_native_callback_and_honors_larger_input_requests() {
        let plan = BufferPlan::new(48_000, 480, 64);
        assert_eq!(plan.blocks, 8);
        assert_eq!(plan.start_blocks, 8);
        let plan = BufferPlan::new(48_000, 128, 1024);
        assert_eq!(plan.blocks, 8);
        assert_eq!(plan.start_blocks, 2);
    }

    #[test]
    fn callback_prefills_then_mixes_music_and_effect_at_the_same_timestamp() {
        let offered = StreamInstant::new(1, 0);
        let heard = offered + Duration::from_millis(18);
        let time = cpal::OutputStreamTimestamp {
            callback: offered,
            playback: heard,
        };
        for compensate in [true, false] {
            let state = Arc::new(OnceLock::new());
            let buffers = state.get_or_init(|| {
                Buffers::new(
                    1,
                    &BufferPlan {
                        blocks: 2,
                        start_blocks: 2,
                    },
                )
            });
            let mut output = Output {
                buffers: state.clone(),
                current: None,
                offset: 0,
                played: 0,
                channels: 1,
                volume: Arc::new(Volume::default()),
                started: false,
                compensate,
            };
            let mut out = [1.0_f32; 2];
            output.write(&mut out, time);
            assert_eq!(out, [0.0, 0.0]);
            assert!(buffers.anchors.is_empty());
            for _ in 0..2 {
                let mut block = buffers.free.pop().ok().unwrap();
                block.data[0] = Mix {
                    music: 0.25,
                    effect: 0.5,
                };
                block.len = 1;
                assert!(buffers.ready.push(block).is_ok());
            }
            output.write(&mut out, time);
            assert_eq!(out, [0.75, 0.75]);
            let anchor = buffers.anchors.pop().unwrap();
            assert_eq!(anchor.at, if compensate { heard } else { offered });
            assert_eq!((anchor.first, anchor.frames), (0, 2));
            assert_eq!(buffers.latency_ns.load(Ordering::Relaxed), 18_000_000);
            assert_eq!(buffers.underruns.load(Ordering::Relaxed), 0);
            output.write(&mut out, time);
            assert_eq!(out, [0.0, 0.0]);
            assert_eq!(buffers.anchors.pop().unwrap().frames, 0);
            assert_eq!(buffers.underruns.load(Ordering::Relaxed), 1);
            let mut block = buffers.free.pop().ok().unwrap();
            block.data[0].music = 0.25;
            block.len = 1;
            assert!(buffers.ready.push(block).is_ok());
            output.write(&mut out, time);
            assert_eq!(out, [0.0, 0.0]);
            assert!(buffers.anchors.is_empty());
        }
    }
}
