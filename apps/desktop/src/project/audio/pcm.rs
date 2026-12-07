use super::super::{AudioFile, ProjectResult, SkinSounds};
use super::{AnalyzedAudio, resample, stretch::Stretch};
use arcade_playback::{HitSound, OutputTiming, PlaybackRate, SoundCue};
use rodio::{Decoder, Source};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::File,
    io::Cursor,
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Clone)]
pub(crate) struct PlaybackRequest {
    pub music: AudioFile,
    pub analyzed: Option<Arc<AnalyzedAudio>>,
    pub source_ms: i64,
    pub chart_ms: i64,
    pub end_ms: i64,
    pub rate: PlaybackRate,
    pub cues: Arc<[SoundCue]>,
    pub sounds: SkinSounds,
    pub effects: BTreeMap<String, AudioFile>,
    pub include_start: bool,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Mix {
    pub music: f32,
    pub effect: f32,
}

const TAP: &[u8] = include_bytes!("../../../../../assets/skins/Arcade-Go/Sound/Tap.wav");
const ARC: &[u8] = include_bytes!("../../../../../assets/skins/Arcade-Go/Sound/Arc.wav");

type Clip = Arc<[f32]>;
type ClipKey = (u32, u16, HitSound);

#[derive(Default)]
pub(super) struct ClipCache(Mutex<HashMap<ClipKey, Clip>>);

impl ClipCache {
    pub(super) fn load(
        &self,
        sound: HitSound,
        sounds: &SkinSounds,
        effects: &BTreeMap<String, AudioFile>,
        hz: u32,
        channels: u16,
    ) -> Clip {
        let key = (hz, channels, sound);
        if let Some(clip) = self.0.lock().unwrap().get(&key).cloned() {
            return clip;
        }
        let clip = load_sound(&key.2, sounds, effects, hz, channels).unwrap_or_else(|error| {
            eprintln!("谱面音效解码失败。{error}");
            Arc::from([])
        });
        self.0.lock().unwrap().insert(key, clip.clone());
        clip
    }
}

pub(super) fn sound_asset(
    sound: &HitSound,
    effects: &BTreeMap<String, AudioFile>,
) -> (HitSound, Option<usize>) {
    match sound {
        HitSound::Arc => (HitSound::Arc, Some(0)),
        HitSound::Tap => (HitSound::Tap, Some(1)),
        HitSound::ArcTap => (HitSound::Arc, Some(1)),
        HitSound::Custom(name) if effects.contains_key(name) => (sound.clone(), None),
        HitSound::Custom(_) => (HitSound::Arc, Some(1)),
    }
}

pub(super) fn suppress_repeat(
    last_hit_ms: &mut [Option<i64>; 2],
    group: Option<usize>,
    ms: i64,
) -> bool {
    let Some(group) = group else {
        return false;
    };
    let last = &mut last_hit_ms[group];
    if last.is_some_and(|previous| ms.saturating_sub(previous) <= 9) {
        return true;
    }
    *last = Some(ms);
    false
}

struct Voice {
    samples: Arc<[f32]>,
    index: usize,
}

struct MemoryPcm {
    audio: Arc<AnalyzedAudio>,
    sample: usize,
}

impl MemoryPcm {
    fn new(audio: Arc<AnalyzedAudio>, source_ms: i64) -> Self {
        let frame = source_ms.max(0) as u128 * u128::from(audio.sample_rate) / 1000;
        let sample = (frame * u128::from(audio.channels)).min(audio.pcm.len() as u128) as usize;
        Self { audio, sample }
    }
}

impl Iterator for MemoryPcm {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        let sample = *self.audio.pcm.get(self.sample)?;
        self.sample += 1;
        Some(sample)
    }
}

impl Source for MemoryPcm {
    fn current_span_len(&self) -> Option<usize> {
        None // The channel count and rate stay fixed until EOF.
    }

    fn channels(&self) -> rodio::ChannelCount {
        rodio::ChannelCount::new(self.audio.channels).unwrap()
    }

    fn sample_rate(&self) -> rodio::SampleRate {
        rodio::SampleRate::new(self.audio.sample_rate).unwrap()
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

pub(super) struct PcmMixer {
    music: Box<dyn Iterator<Item = f32> + Send>,
    channels: usize,
    hz: u32,
    timing: OutputTiming,
    first_music_frame: u64,
    frame: u64,
    end: u64,
    cue: usize,
    last_hit_ms: [Option<i64>; 2],
    request: PlaybackRequest,
    voices: Vec<Voice>,
    clips: HashMap<HitSound, (Clip, Option<usize>)>,
}

impl PcmMixer {
    pub fn open(
        request: PlaybackRequest,
        hz: u32,
        channels: u16,
        cache: &ClipCache,
        cancelled: impl Fn() -> bool,
    ) -> ProjectResult<Self> {
        let source: Box<dyn Iterator<Item = f32> + Send> =
            if let Some(audio) = request.analyzed.as_ref().filter(|audio| {
                audio.sample_rate > 0 && audio.channels > 0 && !audio.pcm.is_empty()
            }) {
                let input = MemoryPcm::new(audio.clone(), request.source_ms);
                if input.sample == audio.pcm.len()
                    || (audio.sample_rate == hz && audio.channels == channels)
                {
                    Box::new(input)
                } else {
                    resample::convert(input, channels, hz)
                }
            } else {
                let mut input = Decoder::try_from(File::open(&request.music.path)?)?;
                if request.source_ms >= request.music.duration.as_millis() as i64 {
                    Box::new(std::iter::empty())
                } else {
                    if request.source_ms > 0 {
                        input.try_seek(Duration::from_millis(request.source_ms as u64))?;
                    }
                    resample::convert(input, channels, hz)
                }
            };
        let music = Box::new(Stretch::new(
            source,
            usize::from(channels),
            hz,
            request.rate,
        ));
        let cue = request.cues.partition_point(|cue| {
            cue.time.0 < request.chart_ms
                || (!request.include_start && cue.time.0 == request.chart_ms)
        });
        let timing = OutputTiming::new(request.rate, request.source_ms);
        let mut clips = HashMap::new();
        let mut unique = HashSet::new();
        for batch in request.cues[cue..].chunks(256) {
            if cancelled() {
                break;
            }
            unique.extend(batch.iter().map(|cue| &cue.sound));
        }
        for sound in unique {
            if cancelled() {
                break;
            }
            let (asset, group) = sound_asset(sound, &request.effects);
            clips.insert(
                sound.clone(),
                (
                    cache.load(asset, &request.sounds, &request.effects, hz, channels),
                    group,
                ),
            );
        }
        Ok(Self {
            timing,
            first_music_frame: timing.first_music_frame(hz),
            end: timing.frames_until(request.end_ms - request.chart_ms, hz),
            music,
            channels: usize::from(channels),
            hz,
            frame: 0,
            cue,
            last_hit_ms: [None; 2],
            request,
            voices: Vec::new(),
            clips,
        })
    }
    /// Runs on the decoder thread. Returns whole interleaved frames, bounded by chart end.
    pub fn fill(&mut self, block: &mut [Mix]) -> usize {
        let frames =
            (block.len() / self.channels).min(self.end.saturating_sub(self.frame) as usize);
        for output in block.chunks_exact_mut(self.channels).take(frames) {
            while let Some(cue) = self.request.cues.get(self.cue) {
                if self
                    .timing
                    .frames_until(cue.time.0 - self.request.chart_ms, self.hz)
                    > self.frame
                {
                    break;
                }
                self.cue += 1;
                if let Some((samples, group)) = self.clips.get(&cue.sound)
                    && !samples.is_empty()
                {
                    // Cues are chronological. Of the last six accepted time keys, only
                    // the newest can be closest. Seeking starts a fresh mixer and history.
                    if suppress_repeat(&mut self.last_hit_ms, *group, cue.time.0) {
                        continue;
                    }
                    self.voices.push(Voice {
                        samples: samples.clone(),
                        index: 0,
                    });
                }
            }
            for sample in output {
                sample.music = if self.frame < self.first_music_frame {
                    0.
                } else {
                    self.music.next().unwrap_or(0.)
                };
                sample.effect = 0.;
                for voice in &mut self.voices {
                    sample.effect += voice.samples.get(voice.index).copied().unwrap_or(0.);
                    voice.index += 1;
                }
            }
            self.voices.retain(|v| v.index < v.samples.len());
            self.frame += 1;
        }
        frames * self.channels
    }
}

fn load_sound(
    sound: &HitSound,
    sounds: &SkinSounds,
    effects: &BTreeMap<String, AudioFile>,
    hz: u32,
    channels: u16,
) -> ProjectResult<Arc<[f32]>> {
    let (files, fallback) = match sound {
        HitSound::Tap => ([sounds.tap.as_ref(), None], TAP),
        HitSound::Arc | HitSound::ArcTap => ([sounds.arc.as_ref(), None], ARC),
        HitSound::Custom(key) => ([effects.get(key), sounds.arc.as_ref()], ARC),
    };
    for file in files.into_iter().flatten() {
        if let Ok(input) = File::open(&file.path)
            && let Ok(source) = Decoder::try_from(input)
        {
            return Ok(resample::convert(source, channels, hz).collect());
        }
    }
    Ok(resample::convert(Decoder::try_from(Cursor::new(fallback))?, channels, hz).collect())
}

#[cfg(test)]
#[path = "pcm_checks.rs"]
mod checks;
