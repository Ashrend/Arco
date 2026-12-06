use arcade_playback::spectrum::Spectrum;
use rodio::{Decoder, Source};
use std::{
    fs::File,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
};

use crate::project::ProjectResult;

static GENERATION: AtomicU64 = AtomicU64::new(1);

pub(crate) struct AnalyzedAudio {
    pub generation: u64,
    pub spectrum: Arc<Spectrum>,
    pub pcm: Vec<f32>,
    pub channels: u16,
    pub sample_rate: u32,
    pub source_label: String,
}

impl AnalyzedAudio {
    pub fn open(path: &Path) -> ProjectResult<Self> {
        Self::load(path, &AtomicBool::new(false))?.ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, "音频没有可读 PCM 帧").into()
        })
    }

    fn load(path: &Path, cancelled: &AtomicBool) -> ProjectResult<Option<Self>> {
        let mut decoder = Decoder::try_from(File::open(path)?)?;
        let Some(first) = decoder.next() else {
            return Ok(None);
        };
        let channels = decoder.channels().get();
        let rate = decoder.sample_rate().get();
        let finite = |sample: f32| if sample.is_finite() { sample } else { 0. };
        let mut pcm = vec![finite(first)];
        loop {
            if cancelled.load(Ordering::Relaxed) {
                return Ok(None);
            }
            let before = pcm.len();
            pcm.extend(decoder.by_ref().take(16_384).map(finite));
            if pcm.len() - before < 16_384 {
                break;
            }
        }
        pcm.truncate(pcm.len() / usize::from(channels) * usize::from(channels));
        Ok(
            Spectrum::analyze(&pcm, channels, rate, || cancelled.load(Ordering::Relaxed)).map(
                |spectrum| Self {
                    generation: GENERATION.fetch_add(1, Ordering::Relaxed),
                    spectrum: Arc::new(spectrum),
                    pcm,
                    channels,
                    sample_rate: rate,
                    source_label: path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                },
            ),
        )
    }
}

pub(crate) struct AnalysisJob {
    receiver: Receiver<Option<Arc<AnalyzedAudio>>>,
    cancelled: Arc<AtomicBool>,
}

impl AnalysisJob {
    pub fn start(path: &Path) -> Self {
        let (sender, receiver) = mpsc::sync_channel(1);
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker = Arc::clone(&cancelled);
        let path = path.to_owned();
        let result = std::thread::Builder::new()
            .name("audio-analysis".into())
            .spawn(move || {
                let audio = AnalyzedAudio::load(&path, &worker).unwrap_or_else(|error| {
                    eprintln!("无法分析工程音频 {}。{error}", path.display());
                    None
                });
                let _ = sender.send(audio.map(Arc::new));
            });
        if let Err(error) = result {
            eprintln!("无法启动音频分析。{error}");
        }
        Self {
            receiver,
            cancelled,
        }
    }

    /// `None` means the worker is still running.
    pub fn poll(&self) -> Option<Option<Arc<AnalyzedAudio>>> {
        match self.receiver.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(None),
        }
    }
}

impl Drop for AnalysisJob {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}
