use super::{
    super::{AudioOutputSettings, ProjectResult},
    pcm::{ClipCache, Mix, PcmMixer, PlaybackRequest},
};
use crate::project::Issue;
use arco_playback::OutputTiming;
use arco_presentation::ui::i18n::Text;
use concurrent_queue::ConcurrentQueue;
use cpal::{
    BufferSize, Device, FromSample, SampleFormat, SizedSample, Stream, StreamConfig, StreamInstant,
    SupportedBufferSize, SupportedStreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::{
    io,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering},
    },
    thread::{self, Thread},
    time::Duration,
};

const BLOCK_FRAMES: u32 = 128;
const FADE_FRAMES: u32 = 64;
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
                .ok_or_else(|| {
                    io::Error::other(Issue::Context(Text::AudioApiUnavailable, name.to_owned()))
                })?;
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
            .ok_or_else(|| {
                io::Error::other(Issue::Context(
                    Text::AsioDriverUnavailable,
                    driver.to_owned(),
                ))
            })?
    } else {
        host.default_output_device().ok_or_else(|| {
            io::Error::other(Issue::Context(Text::MissingDefaultDevice, api.into()))
        })?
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
    generation: u64,
    data: Box<[Mix]>,
    len: usize,
}

#[derive(Copy, Clone)]
struct Anchor {
    generation: u64,
    at: StreamInstant,
    first: u64,
    frames: u64,
}

// The slot holds one command. Keeping the request inline avoids a heap allocation on Seek.
#[expect(clippy::large_enum_variant)]
enum StreamCommand {
    Start {
        generation: u64,
        request: PlaybackRequest,
        clips: Arc<ClipCache>,
    },
    Stop {
        generation: u64,
    },
}

struct Buffers {
    start_blocks: usize,
    ready: ConcurrentQueue<Block>,
    free: ConcurrentQueue<Block>,
    anchors: ConcurrentQueue<Anchor>,
    producer: OnceLock<Thread>,
    generation: AtomicU64,
    command: Mutex<Option<StreamCommand>>,
    done_generation: AtomicU64,
    decode_error_generation: AtomicU64,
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
                generation: 0,
            });
        }
        Self {
            start_blocks: plan.start_blocks,
            ready: ConcurrentQueue::bounded(plan.blocks),
            free,
            anchors: ConcurrentQueue::bounded(256),
            producer: OnceLock::new(),
            generation: AtomicU64::new(0),
            command: Mutex::new(None),
            done_generation: AtomicU64::new(0),
            decode_error_generation: AtomicU64::new(0),
            stopped: AtomicBool::new(false),
            failed: AtomicBool::new(false),
            callback_frames: AtomicU32::new(0),
            latency_ns: AtomicU64::new(UNKNOWN_LATENCY),
            underruns: AtomicU32::new(0),
        }
    }

    fn send(&self, generation: u64, command: StreamCommand) {
        let replaced = {
            let mut slot = self.command.lock().unwrap();
            let replaced = slot.replace(command);
            self.generation.store(generation, Ordering::Release);
            replaced
        };
        self.wake_producer();
        drop(replaced);
    }

    fn produce(&self, hz: u32, channels: u16) {
        let _ = self.producer.set(thread::current());
        let mut generation = 0;
        let mut mixer = None;
        while !self.stopped.load(Ordering::Acquire) {
            if self.generation.load(Ordering::Acquire) != generation {
                let command = self.command.lock().unwrap().take().unwrap();
                match command {
                    StreamCommand::Start {
                        generation: next,
                        request,
                        clips,
                    } => {
                        generation = next;
                        let cancelled = || {
                            self.stopped.load(Ordering::Acquire)
                                || self.generation.load(Ordering::Acquire) != next
                        };
                        mixer = match PcmMixer::open(request, hz, channels, &clips, cancelled) {
                            Ok(mixer) => Some(mixer),
                            Err(error) => {
                                if !cancelled() {
                                    eprintln!("音频解码失败。{error}");
                                    self.decode_error_generation.store(next, Ordering::Release);
                                }
                                None
                            }
                        };
                        continue;
                    }
                    StreamCommand::Stop { generation: next } => {
                        generation = next;
                        mixer = None;
                    }
                }
            }
            let Some(mix) = mixer.as_mut() else {
                thread::park();
                continue;
            };
            let Ok(mut block) = self.free.pop() else {
                thread::park();
                continue;
            };
            block.len = mix.fill(&mut block.data);
            if block.len == 0 {
                self.done_generation.store(generation, Ordering::Release);
                mixer = None;
                let _ = self.free.push(block);
            } else if self.generation.load(Ordering::Acquire) == generation {
                block.generation = generation;
                let _ = self.ready.push(block);
            } else {
                let _ = self.free.push(block);
            }
        }
    }

    fn wake_producer(&self) {
        if let Some(producer) = self.producer.get() {
            producer.unpark();
        }
    }

    fn pop_anchor(&self, generation: u64) -> Option<Anchor> {
        std::iter::from_fn(|| self.anchors.pop().ok())
            .find(|anchor| anchor.generation == generation)
    }
}

struct Output {
    buffers: Arc<OnceLock<Buffers>>,
    current: Option<Block>,
    offset: usize,
    played: u64,
    active_gen: u64,
    last_frame: Vec<f32>,
    fade_from: Vec<f32>,
    fade_left: u32,
    fade_in_left: u32,
    channels: usize,
    volume: Arc<Volume>,
    started: bool,
    compensate: bool,
}

impl Output {
    fn new(
        buffers: Arc<OnceLock<Buffers>>,
        channels: usize,
        volume: Arc<Volume>,
        compensate: bool,
    ) -> Self {
        Self {
            buffers,
            current: None,
            offset: 0,
            played: 0,
            active_gen: 0,
            last_frame: vec![0.; channels],
            fade_from: vec![0.; channels],
            fade_left: 0,
            fade_in_left: 0,
            channels,
            volume,
            started: false,
            compensate,
        }
    }

    /// FIFO order lets us recycle old blocks and preserve a newer block that
    /// was published after this callback took its generation snapshot.
    fn next_block(
        buffers: &Buffers,
        current: &mut Option<Block>,
        offset: &mut usize,
        generation: u64,
        recycled: &mut bool,
    ) {
        loop {
            if current.is_none() {
                *current = buffers.ready.pop().ok();
                *offset = 0;
            }
            match current.as_ref() {
                Some(block) if block.generation < generation => {
                    let _ = buffers.free.push(current.take().unwrap());
                    *recycled = true;
                }
                _ => break,
            }
        }
    }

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
        let generation = buffers.generation.load(Ordering::Acquire);
        if self.active_gen != generation {
            self.active_gen = generation;
            self.started = false;
            self.played = 0;
            self.fade_from.copy_from_slice(&self.last_frame);
            self.fade_left = FADE_FRAMES;
            self.fade_in_left = FADE_FRAMES;
        }
        let mut recycled = false;
        Self::next_block(
            buffers,
            &mut self.current,
            &mut self.offset,
            generation,
            &mut recycled,
        );
        let done = buffers.done_generation.load(Ordering::Acquire) == generation;
        if !self.started
            && self
                .current
                .as_ref()
                .is_some_and(|block| block.generation == generation)
        {
            // Include the block reserved by the callback. Short previews can start at EOF.
            self.started = buffers.ready.len() + 1 >= buffers.start_blocks || done;
        }

        let music = f32::from(self.volume.music.load(Ordering::Relaxed)) / 100.0;
        let effects = f32::from(self.volume.effects.load(Ordering::Relaxed)) / 100.0;
        let mut filled = 0;
        let len = out.len() / self.channels * self.channels;
        while self.started && filled < len {
            Self::next_block(
                buffers,
                &mut self.current,
                &mut self.offset,
                generation,
                &mut recycled,
            );
            let Some(block) = self
                .current
                .as_ref()
                .filter(|block| block.generation == generation)
            else {
                break;
            };
            let count = (block.len - self.offset).min(len - filled);
            for (out_frame, input) in out[filled..filled + count]
                .chunks_exact_mut(self.channels)
                .zip(block.data[self.offset..self.offset + count].chunks_exact(self.channels))
            {
                self.fade_left = self.fade_left.saturating_sub(1);
                self.fade_in_left = self.fade_in_left.saturating_sub(1);
                let old_gain = self.fade_left as f32 / FADE_FRAMES as f32;
                let new_gain = (FADE_FRAMES - self.fade_in_left) as f32 / FADE_FRAMES as f32;
                for (channel, (dst, sample)) in out_frame.iter_mut().zip(input).enumerate() {
                    let sample = (sample.music * music + sample.effect * effects).clamp(-1., 1.);
                    let mixed = sample * new_gain + self.fade_from[channel] * old_gain;
                    self.last_frame[channel] = mixed;
                    *dst = T::from_sample(mixed);
                }
            }
            self.offset += count;
            filled += count;
            if self.offset == block.len {
                let _ = buffers.free.push(self.current.take().unwrap());
                recycled = true;
            }
        }
        let mut silent = filled;
        while silent < len && self.fade_left > 0 {
            self.fade_left -= 1;
            let old_gain = self.fade_left as f32 / FADE_FRAMES as f32;
            for (channel, dst) in out[silent..silent + self.channels].iter_mut().enumerate() {
                let mixed = self.fade_from[channel] * old_gain;
                self.last_frame[channel] = mixed;
                *dst = T::from_sample(mixed);
            }
            silent += self.channels;
        }
        if silent < len {
            self.last_frame.fill(0.);
        }
        out[silent..].fill(T::EQUILIBRIUM);
        if recycled {
            buffers.wake_producer();
        }
        if !self.started {
            return;
        }
        if filled < len && !done {
            buffers.underruns.fetch_add(1, Ordering::Relaxed);
            self.started = false;
        }
        let frames = (filled / self.channels) as u64;
        let at = if self.compensate {
            timestamp.playback.max(timestamp.callback)
        } else {
            timestamp.callback
        };
        let _ = buffers.anchors.force_push(Anchor {
            generation,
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

/// The device and PCM producer stay resident across playback generations.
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
    active_gen: u64,
    playing: bool,
}

impl MusicStream {
    pub fn open(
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
            let output = Output::new(buffers.clone(), channels, volume.clone(), compensate);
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
                format => {
                    return Err(io::Error::other(Issue::Context(
                        Text::UnsupportedFormat,
                        format.to_string(),
                    ))
                    .into());
                }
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
        let mut session = Self {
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
            active_gen: 0,
            playing: false,
        };
        thread::Builder::new()
            .name("arco-pcm".into())
            .spawn(move || buffers.get().unwrap().produce(hz, channels as u16))?;
        session.start(request, clips);
        session.stream.play()?;
        Ok(session)
    }

    pub fn start(&mut self, request: PlaybackRequest, clips: Arc<ClipCache>) {
        self.timing = OutputTiming::new(request.rate, request.source_ms);
        self.chart_ms = request.chart_ms;
        self.playing = true;
        let generation = self.next_generation();
        self.buffers().send(
            generation,
            StreamCommand::Start {
                generation,
                request,
                clips,
            },
        );
    }

    pub fn stop(&mut self) {
        if self.playing {
            self.playing = false;
            let generation = self.next_generation();
            self.buffers()
                .send(generation, StreamCommand::Stop { generation });
        }
    }

    fn next_generation(&mut self) -> u64 {
        self.active_gen += 1;
        self.pending = None;
        self.clock_anchor = None;
        self.active_gen
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    pub fn failed(&self) -> bool {
        let buffers = self.buffers();
        buffers.failed.load(Ordering::Acquire)
            || (self.playing
                && buffers.decode_error_generation.load(Ordering::Acquire) == self.active_gen)
    }
    fn buffers(&self) -> &Buffers {
        self.buffers.get().unwrap()
    }

    pub fn chart_time(&mut self, hold_underrun: bool) -> Option<i64> {
        if !self.playing {
            return None;
        }
        let now = self.stream.now();
        while let Some(anchor) = self
            .pending
            .take()
            .or_else(|| self.buffers().pop_anchor(self.active_gen))
        {
            if anchor.at > now {
                self.pending = Some(anchor);
                break;
            }
            self.clock_anchor = Some(anchor);
        }
        self.clock_anchor
            .filter(|anchor| {
                hold_underrun || anchor.frames_at(now, self.hz) < anchor.first + anchor.frames
            })
            .map(|anchor| {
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

    #[cfg(windows)]
    #[test]
    #[ignore = "requires an active WASAPI output device"]
    fn reuses_the_wasapi_stream_and_pcm_producer_across_seeks() {
        use crate::project::{AudioFile, PreviewAudio};
        use arco_playback::PlaybackRate;
        use std::{path::Path, time::Instant};

        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/skins/Arco/Sound/Tap.wav");
        let request = PlaybackRequest {
            music: AudioFile::open(path.clone()).unwrap(),
            analyzed: Some(Arc::new(super::super::AnalyzedAudio::open(&path).unwrap())),
            source_ms: 0,
            chart_ms: 500,
            end_ms: 4_000,
            rate: PlaybackRate::Full,
            cues: Arc::from([]),
            sounds: Default::default(),
            effects: Default::default(),
            include_start: true,
        };
        let wait_for_position = |audio: &mut PreviewAudio, chart_ms| {
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                if let Some(time) = audio.position(true) {
                    assert!((chart_ms..chart_ms + 300).contains(&time), "anchor: {time}");
                    break;
                }
                assert!(Instant::now() < deadline, "no WASAPI anchor for {chart_ms}");
                thread::sleep(Duration::from_millis(1));
            }
        };
        let mut audio = PreviewAudio::default();
        audio.configure(&AudioOutputSettings::default(), true);
        audio.start(request.clone()).unwrap();
        wait_for_position(&mut audio, 500);
        let session = audio.music.as_ref().unwrap().buffers.clone();
        let producer = session.get().unwrap().producer.get().unwrap().id();

        let mut seek = request.clone();
        seek.chart_ms = 100;
        seek.source_ms = 4;
        seek.rate = PlaybackRate::Half;
        let before = Instant::now();
        audio.start(seek).unwrap();
        let seek_submit = before.elapsed();
        wait_for_position(&mut audio, 100);
        audio.stop();
        assert_eq!(audio.position(true), None);
        assert!(!audio.has_stream());
        assert!(Arc::ptr_eq(
            &session,
            &audio.music.as_ref().unwrap().buffers
        ));

        audio.start(request).unwrap();
        wait_for_position(&mut audio, 500);
        let music = audio.music.as_ref().unwrap();
        assert!(Arc::ptr_eq(&session, &music.buffers));
        assert_eq!(music.buffers().producer.get().unwrap().id(), producer);
        println!("WASAPI resident seek command submitted in {seek_submit:?}");
    }

    #[test]
    fn callback_discards_old_blocks_and_fades_into_seeks_and_stops() {
        let state = Arc::new(OnceLock::new());
        let buffers = state.get_or_init(|| {
            Buffers::new(
                1,
                &BufferPlan {
                    blocks: 4,
                    start_blocks: 1,
                },
            )
        });
        let mut output = Output::new(state.clone(), 1, Arc::default(), true);
        let at = StreamInstant::new(1, 0);
        let timestamp = cpal::OutputStreamTimestamp {
            callback: at,
            playback: at,
        };
        let queue = |generation, music| {
            let mut block = buffers.free.pop().ok().unwrap();
            block.generation = generation;
            block.len = block.data.len();
            block.data.fill(Mix { music, effect: 0. });
            assert!(buffers.ready.push(block).is_ok());
        };
        let mut out = [0.; FADE_FRAMES as usize];
        buffers.generation.store(1, Ordering::Release);
        queue(1, 0.75);
        queue(1, 1.);
        output.write(&mut out, timestamp);
        assert_eq!(out[0], 0.75 / 64.);
        assert_eq!(out[63], 0.75);
        assert!(output.current.is_some());

        buffers.generation.store(2, Ordering::Release);
        queue(2, -0.5);
        output.write(&mut out, timestamp);
        assert_eq!(out[0], (0.75 * 63. - 0.5) / 64.);
        assert_eq!(out[63], -0.5);
        let anchor = buffers.pop_anchor(2).unwrap();
        assert_eq!((anchor.generation, anchor.first, anchor.frames), (2, 0, 64));
        assert_eq!(buffers.free.len(), 3);

        buffers.send(3, StreamCommand::Stop { generation: 3 });
        output.write(&mut out, timestamp);
        assert_eq!(out[0], -0.5 * 63. / 64.);
        assert_eq!(out[63], 0.);
        output.write(&mut out, timestamp);
        assert_eq!(out, [0.; 64]);
        assert!(buffers.anchors.is_empty());
        assert_eq!(buffers.free.len(), 4);

        buffers.generation.store(4, Ordering::Release);
        output.write(&mut out, timestamp); // Decoder hasn't published the new PCM yet.
        assert!(buffers.anchors.is_empty());
        queue(4, 1.);
        output.write(&mut out, timestamp);
        assert_eq!(out[0], 1. / 64.);
        assert_eq!(out[63], 1.);
        assert_eq!(buffers.anchors.pop().unwrap().generation, 4);
    }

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
            let mut output = Output::new(state.clone(), 1, Arc::default(), compensate);
            buffers.generation.store(1, Ordering::Release);
            output.active_gen = 1;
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
                block.generation = 1;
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
            block.generation = 1;
            block.len = 1;
            assert!(buffers.ready.push(block).is_ok());
            output.write(&mut out, time);
            assert_eq!(out, [0.0, 0.0]);
            assert!(buffers.anchors.is_empty());
        }
    }
}
