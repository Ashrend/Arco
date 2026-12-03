mod device;
mod pcm;
mod stretch;

use super::{AudioFile, ProjectResult};
use device::{MusicStream, Volume};
pub(crate) use pcm::PlaybackRequest;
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
}
impl PreviewAudio {
    pub fn start(&mut self, request: PlaybackRequest) -> ProjectResult<()> {
        self.stop();
        match MusicStream::start(request, self.volume.clone()) {
            Ok(stream) => {
                self.music = Some(stream);
                Ok(())
            }
            Err(err) => {
                self.retry_at = Some(Instant::now() + Duration::from_secs(1));
                Err(err)
            }
        }
    }
    pub fn stop(&mut self) {
        self.music = None;
        self.retry_at = None;
    }
    pub fn should_resume(&mut self, now: Instant) -> bool {
        if self.music.as_ref().is_some_and(MusicStream::failed) {
            self.music = None;
            self.retry_at = Some(now + Duration::from_secs(1));
        }
        self.retry_at.is_some_and(|at| now >= at)
    }
    pub fn position(&mut self) -> Option<i64> {
        self.music
            .as_mut()
            .filter(|stream| !stream.failed())
            .map(MusicStream::chart_time)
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
            let mut stream = DeviceSinkBuilder::from_default_device()?
                .with_error_callback(move |_| failed.store(true, Ordering::Release))
                .open_sink_or_fallback()?;
            stream.log_on_drop(false);
            self.stream = Some(stream);
        }
        Ok(self.stream.as_ref().unwrap())
    }
}
