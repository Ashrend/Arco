mod analysis;
mod device;
mod pcm;
mod provider;
mod resample;
mod stretch;

use super::{AudioFile, AudioOutputSettings, ProjectResult};
pub(crate) use analysis::{AnalysisJob, AnalyzedAudio};
pub use device::{AudioApiChoice, AudioStatus, audio_api_choices, available_audio_apis};
use device::{MusicStream, Volume, device_buffer, output_device};
pub(crate) use pcm::PlaybackRequest;
pub(crate) use provider::CachedAudioProvider;
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Source};
use std::{
    fs::File,
    io::Cursor,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct PreviewAudio {
    music: Option<MusicStream>,
    volume: Arc<Volume>,
    stream: Option<MixerDeviceSink>,
    failed: Arc<AtomicBool>,
    retry_at: Option<Instant>,
    settings: AudioOutputSettings,
    compensate: bool,
    clips: Arc<pcm::ClipCache>,
    last_status: Option<AudioStatus>,
    last_error: Option<super::Issue>,
}
impl PreviewAudio {
    pub fn analysis_provider(&self, mut provider: CachedAudioProvider) -> CachedAudioProvider {
        provider.clips = Arc::clone(&self.clips);
        provider
    }
    pub fn configure(&mut self, settings: &AudioOutputSettings, compensate: bool) {
        if self.settings != *settings || self.compensate != compensate {
            self.music = None;
            self.retry_at = None;
            self.last_error = None;
        }
        if self.settings != *settings {
            self.settings.clone_from(settings);
            self.stream = None;
            self.failed = Arc::default();
            self.last_status = None;
            self.last_error = None;
        }
        self.compensate = compensate;
    }

    pub fn invalidate_clips(&mut self) {
        self.clips = Arc::default();
    }

    pub fn start(&mut self, request: PlaybackRequest) -> ProjectResult<()> {
        self.retry_at = None;
        if let Some(music) = self.music.as_mut().filter(|music| !music.failed()) {
            music.start(request, self.clips.clone());
            return Ok(());
        }
        self.music = None;
        self.last_status = None;
        match MusicStream::open(
            request,
            &self.settings,
            self.compensate,
            self.volume.clone(),
            self.clips.clone(),
        ) {
            Ok(stream) => {
                self.music = Some(stream);
                self.last_error = None;
                Ok(())
            }
            Err(err) => {
                self.retry_at = Some(Instant::now() + Duration::from_secs(1));
                self.last_error = Some(super::Issue::from_error(err.as_ref()));
                Err(err)
            }
        }
    }
    pub fn stop(&mut self) {
        if let Some(music) = &mut self.music {
            if music.failed() {
                self.last_status = Some(music.status());
                self.music = None;
            } else {
                music.stop();
            }
        }
        self.retry_at = None;
    }
    pub fn should_resume(&mut self, now: Instant) -> bool {
        if self.music.as_ref().is_some_and(MusicStream::failed) {
            self.stop();
            self.retry_at = Some(now + Duration::from_secs(1));
            self.last_error = Some(super::Issue::Detail(
                "音频输出中断，正在等待设备恢复".into(),
            ));
        }
        self.retry_at.is_some_and(|at| now >= at)
    }
    pub fn position(&mut self, hold_underrun: bool) -> Option<i64> {
        self.music
            .as_mut()
            .filter(|stream| !stream.failed())
            .and_then(|stream| stream.chart_time(hold_underrun))
    }
    pub fn has_stream(&self) -> bool {
        self.music.as_ref().is_some_and(MusicStream::is_playing)
    }
    pub fn status(&self) -> Option<AudioStatus> {
        self.music
            .as_ref()
            .map(MusicStream::status)
            .or(self.last_status)
    }
    pub fn output_error(&self, locale: arco_presentation::ui::FontLocale) -> Option<String> {
        self.last_error
            .as_ref()
            .map(|error| error.localized(locale))
    }
    pub fn set_volumes(&self, music: u8, effects: u8) {
        self.volume.music.store(music, Ordering::Relaxed);
        self.volume.effects.store(effects, Ordering::Relaxed);
    }
    pub fn interface_sound(
        &mut self,
        sound: Option<&AudioFile>,
        fallback: &'static [u8],
    ) -> ProjectResult<()> {
        let volume = f32::from(self.volume.music.load(Ordering::Relaxed)) / 100.;
        if volume == 0. {
            return Ok(());
        }
        if let Some(sound) = sound {
            let source = Decoder::try_from(File::open(&sound.path)?)?;
            self.output()?.mixer().add(source.amplify(volume));
        } else {
            let source = Decoder::try_from(Cursor::new(fallback))?;
            self.output()?.mixer().add(source.amplify(volume));
        }
        Ok(())
    }

    fn output(&mut self) -> ProjectResult<&MixerDeviceSink> {
        if self.failed.swap(false, Ordering::AcqRel) {
            self.stream = None;
            self.failed = Arc::default();
        }
        if self.stream.is_none() {
            let failed = Arc::clone(&self.failed);
            let (_, device) = output_device(&self.settings)?;
            let default = device.default_output_config()?;
            use cpal::traits::DeviceTrait;
            let frames = device_buffer(&default, self.settings.device_frames);
            let mut stream = DeviceSinkBuilder::from_device(device)?
                .with_buffer_size(cpal::BufferSize::Fixed(frames))
                .with_error_callback(move |_| failed.store(true, Ordering::Release))
                .open_sink_or_fallback()?;
            stream.log_on_drop(false);
            self.stream = Some(stream);
        }
        Ok(self.stream.as_ref().unwrap())
    }
}
