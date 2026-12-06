use std::{path::PathBuf, sync::Arc};

use arcade_chart::Chart;
use arcade_playback::{PlaybackRate, Timeline};
use arcade_presentation::playfield::SpectrumStyle;
use arcade_protocol::{AudioInfo, AudioProvider, ClipRequest, PcmClip};
use rodio::buffer::SamplesBuffer;

use super::{
    AnalyzedAudio,
    pcm::{ClipCache, sound_asset, suppress_repeat},
    resample,
    stretch::Stretch,
};
use crate::project::{SkinSounds, media::find_effects};

pub(crate) struct CachedAudioProvider {
    pub audio: Arc<AnalyzedAudio>,
    pub global_offset_ms: i32,
    pub sounds: SkinSounds,
    pub effect_root: Option<PathBuf>,
    pub(super) clips: Arc<ClipCache>,
    pub spectrum_style: SpectrumStyle,
}

impl CachedAudioProvider {
    pub fn new(
        audio: Arc<AnalyzedAudio>,
        global_offset_ms: i32,
        sounds: SkinSounds,
        effect_root: Option<PathBuf>,
    ) -> Self {
        Self {
            audio,
            global_offset_ms,
            sounds,
            effect_root,
            clips: Arc::default(),
            spectrum_style: SpectrumStyle::default(),
        }
    }

    fn music(
        &self,
        output: &mut [f32],
        start: i64,
        end: i64,
        request: ClipRequest,
        rate: PlaybackRate,
        channels: u16,
    ) {
        let audio = &self.audio;
        let stride = usize::from(audio.channels);
        let frame_at = |ms: i64| {
            ((i128::from(ms) * i128::from(audio.sample_rate)) / 1000)
                .clamp(0, (audio.pcm.len() / stride) as i128) as usize
        };
        let from = frame_at(start);
        let to = frame_at(end);
        if from >= to {
            return;
        }
        let input = &audio.pcm[from * stride..to * stride];
        let input_channels = if request.mono { 1 } else { audio.channels };
        let input: Vec<_> = if request.mono && audio.channels > 1 {
            input
                .chunks_exact(stride)
                .map(|frame| frame.iter().sum::<f32>() / stride as f32)
                .collect()
        } else {
            input.to_vec()
        };
        let source = SamplesBuffer::new(
            input_channels.try_into().unwrap(),
            audio.sample_rate.try_into().unwrap(),
            input,
        );
        let hz = request.sample_rate;
        let width = usize::from(channels);
        let stretched = Stretch::new(resample::convert(source, channels, hz), width, hz, rate);
        let leading = rate.frames_until(start.saturating_neg(), hz) as usize;
        let audible = ((to - from) as u128 * u128::from(hz) * 100)
            .div_ceil(u128::from(audio.sample_rate) * u128::from(rate.percent()))
            as usize;
        let begin = leading.saturating_mul(width).min(output.len());
        let stop = begin.saturating_add(audible * width).min(output.len());
        for (dst, sample) in output[begin..stop].iter_mut().zip(stretched) {
            *dst = sample * request.music_gain;
        }
    }

    fn mix_hitsounds(
        &self,
        output: &mut [f32],
        chart: &Chart,
        timeline: &Timeline,
        request: ClipRequest,
        rate: PlaybackRate,
        channels: u16,
    ) -> usize {
        let (start, end) = (i64::from(request.start_ms), i64::from(request.end_ms));
        let cues = timeline.sounds();
        let cues = &cues[cues.partition_point(|cue| cue.time.0 < start)
            ..cues.partition_point(|cue| cue.time.0 < end)];
        if cues.is_empty() || request.hitsound_gain == 0. {
            return 0;
        }
        let effects = self
            .effect_root
            .as_deref()
            .map_or_else(Default::default, |root| find_effects(root, chart));
        let mut last_hit = [None; 2];
        let mut mixed = 0;
        for cue in cues {
            let (asset, group) = sound_asset(&cue.sound, &effects);
            let sample =
                self.clips
                    .load(asset, &self.sounds, &effects, request.sample_rate, channels);
            if sample.is_empty() || suppress_repeat(&mut last_hit, group, cue.time.0) {
                continue;
            }
            let index = rate.frames_until(cue.time.0 - start, request.sample_rate) as usize
                * usize::from(channels);
            if let Some(tail) = output.get_mut(index..)
                && !tail.is_empty()
            {
                for (out, hit) in tail.iter_mut().zip(sample.iter()) {
                    *out += hit * request.hitsound_gain;
                }
                mixed += 1;
            }
        }
        mixed
    }
}

impl AudioProvider for CachedAudioProvider {
    fn info(&self, chart: &Chart) -> AudioInfo {
        AudioInfo {
            sample_rate: self.audio.sample_rate,
            channels: self.audio.channels,
            duration_ms: self.audio.spectrum.duration_ms().round() as u64,
            source_label: self.audio.source_label.clone(),
            audio_offset_ms: chart.audio_offset.0,
            global_offset_ms: self.global_offset_ms,
            has_hitsounds: true,
            has_spectrum: true,
        }
    }

    fn clip(
        &self,
        chart: &Chart,
        timeline: &Timeline,
        request: ClipRequest,
    ) -> Result<PcmClip, String> {
        let rate = request.playback_rate()?;
        let (start, end) = (i64::from(request.start_ms), i64::from(request.end_ms));
        let frames = rate.frames_until(end - start, request.sample_rate) as usize;
        let channels = if request.mono {
            1
        } else {
            self.audio.channels.min(2)
        };
        let mut samples = vec![0.; frames * usize::from(channels)];
        let offset = self.info(chart).source_offset_ms();
        self.music(
            &mut samples,
            start.saturating_add(offset),
            end.saturating_add(offset),
            request,
            rate,
            channels,
        );
        let mixed_hitsounds = if request.mix_hitsounds {
            self.mix_hitsounds(&mut samples, chart, timeline, request, rate, channels)
        } else {
            0
        };
        Ok(PcmClip {
            sample_rate: request.sample_rate,
            channels,
            samples,
            mixed_hitsounds,
        })
    }

    fn spectrum(&self) -> Option<&arcade_playback::spectrum::Spectrum> {
        Some(&self.audio.spectrum)
    }

    fn spectrum_style(&self) -> SpectrumStyle {
        self.spectrum_style
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arcade_playback::spectrum::Spectrum;

    #[test]
    fn cached_clip_uses_both_offsets_resamples_downmixes_and_zero_fills() {
        let chart = arcade_aff::decode(b"AudioOffset:50\n-\ntiming(0,120,4);\n(200,1);\n")
            .unwrap()
            .chart;
        let timeline = Timeline::for_aff(&chart);
        let pcm: Vec<f32> = (0..16_000).flat_map(|_| [0.50, -0.25]).collect();
        let spectrum = Spectrum::analyze(&pcm, 2, 16_000, || false).unwrap();
        let audio = Arc::new(AnalyzedAudio {
            generation: 1,
            spectrum: Arc::new(spectrum),
            pcm,
            channels: 2,
            sample_rate: 16_000,
            source_label: "stereo.wav".into(),
        });
        let provider = CachedAudioProvider::new(audio, -10, SkinSounds::default(), None);
        let request = ClipRequest {
            start_ms: -60,
            end_ms: 1000,
            mix_hitsounds: false,
            include_staging: true,
            music_gain: 1.,
            hitsound_gain: 0.8,
            rate: 0.5,
            sample_rate: 8_000,
            mono: true,
            include_spectrogram_png: false,
        };
        let clip = provider.clip(&chart, &timeline, request).unwrap();
        assert_eq!(clip.samples.len(), 16_960);
        assert!(clip.samples[..320].iter().all(|&x| x == 0.));
        assert!((clip.samples[2000] - 0.125).abs() < 0.001);
        assert!(clip.samples[16_320..].iter().all(|&x| x == 0.));
        let mixed = provider
            .clip(
                &chart,
                &timeline,
                ClipRequest {
                    mix_hitsounds: true,
                    ..request
                },
            )
            .unwrap();
        assert_eq!(mixed.mixed_hitsounds, 1);
        let hit = 4160;
        assert_eq!(&clip.samples[..hit], &mixed.samples[..hit]);
        assert!(
            mixed.samples[hit..hit + 800]
                .iter()
                .zip(&clip.samples[hit..])
                .any(|(a, b)| (a - b).abs() > 0.01)
        );
        let stereo = provider
            .clip(
                &chart,
                &timeline,
                ClipRequest {
                    mono: false,
                    ..request
                },
            )
            .unwrap();
        assert_eq!(stereo.samples.len(), clip.samples.len() * 2);
        assert!((stereo.samples[4000] - 0.5).abs() < 0.001);
        assert!((stereo.samples[4001] + 0.25).abs() < 0.001);
    }
}
