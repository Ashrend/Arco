use super::super::{AudioFile, ProjectResult, SkinSounds};
use super::{resample, stretch::Stretch};
use arcade_playback::{HitSound, OutputTiming, PlaybackRate, SoundCue};
use rodio::{Decoder, Source};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::File,
    io::Cursor,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

#[derive(Clone)]
pub(crate) struct PlaybackRequest {
    pub music: AudioFile,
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
        stopped: &AtomicBool,
    ) -> ProjectResult<Self> {
        let mut source = Decoder::try_from(File::open(&request.music.path)?)?;
        let duration = request.music.duration.as_millis() as i64;
        let music: Box<dyn Iterator<Item = f32> + Send> = if request.source_ms >= duration {
            Box::new(std::iter::empty())
        } else {
            if request.source_ms > 0 {
                source.try_seek(Duration::from_millis(request.source_ms as u64))?;
            }
            Box::new(Stretch::new(
                resample::convert(source, channels, hz),
                usize::from(channels),
                hz,
                request.rate,
            ))
        };
        let cue = request.cues.partition_point(|cue| {
            cue.time.0 < request.chart_ms
                || (!request.include_start && cue.time.0 == request.chart_ms)
        });
        let timing = OutputTiming::new(request.rate, request.source_ms);
        let mut clips = HashMap::new();
        let unique: HashSet<_> = request.cues[cue..].iter().map(|cue| &cue.sound).collect();
        for sound in unique {
            if stopped.load(Ordering::Acquire) {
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
