use super::super::{AudioFile, ProjectResult, SkinSounds};
use super::stretch::Stretch;
use arcade_playback::{HitSound, OutputTiming, PlaybackRate, SoundCue};
use rodio::{Decoder, Source, source::UniformSourceIterator};
use std::{
    collections::{BTreeMap, HashMap},
    fs::File,
    io::Cursor,
    sync::Arc,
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
    request: PlaybackRequest,
    voices: Vec<Voice>,
    clips: HashMap<HitSound, Arc<[f32]>>,
}

impl PcmMixer {
    pub fn open(request: PlaybackRequest, hz: u32, channels: u16) -> ProjectResult<Self> {
        let mut source = Decoder::try_from(File::open(&request.music.path)?)?;
        let duration = request.music.duration.as_millis() as i64;
        let music: Box<dyn Iterator<Item = f32> + Send> = if request.source_ms >= duration {
            Box::new(std::iter::empty())
        } else {
            if request.source_ms > 0 {
                source.try_seek(Duration::from_millis(request.source_ms as u64))?;
            }
            let uniform = UniformSourceIterator::new(source, channels.try_into()?, hz.try_into()?);
            Box::new(Stretch::new(
                uniform,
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
        Ok(Self {
            timing,
            first_music_frame: timing.first_music_frame(hz),
            end: timing.frames_until(request.end_ms - request.chart_ms, hz),
            music,
            channels: usize::from(channels),
            hz,
            frame: 0,
            cue,
            request,
            voices: Vec::new(),
            clips: HashMap::new(),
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
                let sound = cue.sound.clone();
                self.cue += 1;
                if !self.clips.contains_key(&sound) {
                    let clip = self.load_sound(&sound).unwrap_or_else(|error| {
                        eprintln!("谱面音效解码失败。{error}");
                        Arc::from([])
                    });
                    self.clips.insert(sound.clone(), clip);
                }
                let samples = &self.clips[&sound];
                if !samples.is_empty() {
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
    fn load_sound(&self, sound: &HitSound) -> ProjectResult<Arc<[f32]>> {
        let (file, fallback) = match sound {
            HitSound::Tap => (self.request.sounds.tap.as_ref(), TAP),
            HitSound::Arc => (self.request.sounds.arc.as_ref(), ARC),
            HitSound::ArcTap(key) => (
                self.request
                    .effects
                    .get(key)
                    .or(self.request.sounds.arc.as_ref()),
                ARC,
            ),
        };
        let channels = (self.channels as u16).try_into()?;
        let hz = self.hz.try_into()?;
        if let Some(file) = file
            && let Ok(input) = File::open(&file.path)
            && let Ok(source) = Decoder::try_from(input)
        {
            return Ok(UniformSourceIterator::new(source, channels, hz).collect());
        }
        Ok(
            UniformSourceIterator::new(Decoder::try_from(Cursor::new(fallback))?, channels, hz)
                .collect(),
        )
    }
}
