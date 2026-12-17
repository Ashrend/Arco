#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

mod ffmpeg;

use std::{
    collections::VecDeque,
    io,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};

use winit::window::Window;

const SEEK_BACKWARD_TOLERANCE_MS: i64 = 40;
const FORWARD_DECODE_LIMIT_MS: i64 = 1_500;
const PLAYBACK_PREFETCH_FRAMES: usize = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoInfo {
    pub width: u32,
    pub height: u32,
    pub duration_ms: Option<u64>,
    pub backend: &'static str,
}

#[derive(Clone)]
pub struct VideoFrame {
    pub width: u32,
    pub height: u32,
    pub pts_ms: i64,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum VideoStatus {
    #[default]
    Idle,
    Loading,
    Ready(VideoInfo),
    Error(String),
}

pub trait VideoDecoder: Send {
    fn info(&self) -> &VideoInfo;
    fn seek(&mut self, target_ms: i64) -> io::Result<()>;
    fn next_frame(&mut self) -> io::Result<Option<VideoFrame>>;
}

pub fn open_decoder(path: &Path) -> io::Result<Box<dyn VideoDecoder>> {
    if !path.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("{} not found", path.display()),
        ));
    }

    #[cfg(windows)]
    let native_err = match windows::WindowsMediaDecoder::open(path) {
        Ok(decoder) => return Ok(Box::new(decoder)),
        Err(err) => Some(err),
    };

    #[cfg(target_os = "macos")]
    let native_err = match macos::AvFoundationDecoder::open(path) {
        Ok(decoder) => return Ok(Box::new(decoder)),
        Err(err) => Some(err),
    };

    #[cfg(target_os = "linux")]
    let native_err = match linux::GStreamerDecoder::open(path) {
        Ok(decoder) => return Ok(Box::new(decoder)),
        Err(err) => Some(err),
    };

    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    let native_err: Option<io::Error> = None;

    match ffmpeg::FfmpegDecoder::open(path) {
        Ok(decoder) => Ok(Box::new(decoder)),
        Err(ffmpeg_err) => Err(native_err.unwrap_or(ffmpeg_err)),
    }
}

/// Maps source audio time (`source_time_ms`) and video offset (`offset_ms`) to video timestamp.
/// Returns `None` before the video start time (`source_time_ms < offset_ms`).
pub fn effective_video_time_ms(
    source_time_ms: i64,
    offset_ms: i32,
    duration_ms: Option<u64>,
    loop_playback: bool,
) -> Option<i64> {
    let raw = source_time_ms.saturating_sub(i64::from(offset_ms));
    if raw < 0 {
        return None;
    }
    match duration_ms {
        Some(duration) if duration > 0 => {
            let duration = duration.min(i64::MAX as u64) as i64;
            if raw >= duration {
                if loop_playback {
                    Some(raw % duration)
                } else {
                    Some(duration.saturating_sub(1))
                }
            } else {
                Some(raw)
            }
        }
        _ => Some(raw),
    }
}

#[derive(Clone, Default)]
struct WorkerRequest {
    source: Option<PathBuf>,
    source_gen: u64,
    target_ms: Option<i64>,
    playing: bool,
    window: Option<Arc<Window>>,
}

#[derive(Default)]
struct SharedState {
    request: WorkerRequest,
    shutdown: bool,
}

#[derive(Default)]
struct PublishedState {
    source_gen: u64,
    frame_seq: u64,
    frame: Option<VideoFrame>,
    status: VideoStatus,
}

pub struct VideoFrameUpdate {
    pub frame: Option<VideoFrame>,
}

pub struct VideoPlayer {
    shared: Arc<(Mutex<SharedState>, Condvar)>,
    published: Arc<Mutex<PublishedState>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    source: Option<PathBuf>,
    source_gen: u64,
    last_target_ms: Option<i64>,
    last_playing: bool,
    last_consumed_seq: u64,
    cached_status: VideoStatus,
    current_frame: Option<VideoFrame>,
    visible: bool,
}

impl Default for VideoPlayer {
    fn default() -> Self {
        Self::new()
    }
}

impl VideoPlayer {
    pub fn new() -> Self {
        let shared = Arc::new((Mutex::new(SharedState::default()), Condvar::new()));
        let published = Arc::new(Mutex::new(PublishedState::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let worker_shared = Arc::clone(&shared);
        let worker_published = Arc::clone(&published);
        let worker_stop = Arc::clone(&stop);
        let worker = thread::Builder::new()
            .name("arco-video".into())
            .spawn(move || decode_loop(worker_shared, worker_published, worker_stop))
            .ok();
        Self {
            shared,
            published,
            stop,
            worker,
            source: None,
            source_gen: 0,
            last_target_ms: None,
            last_playing: false,
            last_consumed_seq: 0,
            cached_status: VideoStatus::Idle,
            current_frame: None,
            visible: false,
        }
    }

    pub fn status(&self) -> &VideoStatus {
        &self.cached_status
    }

    pub fn info(&self) -> Option<&VideoInfo> {
        match &self.cached_status {
            VideoStatus::Ready(info) => Some(info),
            _ => None,
        }
    }

    pub fn visible(&self) -> bool {
        self.visible && self.current_frame.is_some()
    }

    pub fn current_frame(&self) -> Option<&VideoFrame> {
        self.visible
            .then_some(self.current_frame.as_ref())
            .flatten()
    }

    pub fn sync(
        &mut self,
        source: Option<PathBuf>,
        source_time_ms: i64,
        offset_ms: i32,
        loop_playback: bool,
        playing: bool,
        window: Option<&Arc<Window>>,
    ) -> Option<VideoFrameUpdate> {
        let source_changed = self.source != source;
        if source_changed {
            self.source = source.clone();
            self.source_gen = self.source_gen.wrapping_add(1);
            self.current_frame = None;
            self.visible = false;
            self.cached_status = if source.is_some() {
                VideoStatus::Loading
            } else {
                VideoStatus::Idle
            };
        }

        // First poll worker updates so `duration_ms` is up to date before computing loop target.
        let mut frame_changed = self.poll_worker();
        let duration_ms = self.info().and_then(|info| info.duration_ms);
        let target_ms = if self.source.is_some() {
            effective_video_time_ms(source_time_ms, offset_ms, duration_ms, loop_playback)
        } else {
            None
        };
        let new_visible = target_ms.is_some() && self.current_frame.is_some();
        let visibility_changed = self.visible != new_visible;
        self.visible = new_visible;

        if source_changed || self.last_target_ms != target_ms || self.last_playing != playing {
            self.last_target_ms = target_ms;
            self.last_playing = playing;
            let (lock, cv) = &*self.shared;
            let mut state = lock.lock().unwrap();
            state.request = WorkerRequest {
                source,
                source_gen: self.source_gen,
                target_ms,
                playing,
                window: window.map(Arc::clone),
            };
            cv.notify_one();
        }

        if source_changed && self.source.is_none() {
            frame_changed = true;
        }
        if frame_changed || visibility_changed {
            Some(VideoFrameUpdate {
                frame: if self.visible {
                    self.current_frame.clone()
                } else {
                    None
                },
            })
        } else {
            None
        }
    }

    fn poll_worker(&mut self) -> bool {
        let mut published = self.published.lock().unwrap();
        if published.source_gen != self.source_gen {
            return false;
        }
        self.cached_status = published.status.clone();
        if published.frame_seq != self.last_consumed_seq {
            self.last_consumed_seq = published.frame_seq;
            self.current_frame = published.frame.take();
            return true;
        }
        false
    }
}

impl Drop for VideoPlayer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        {
            let (lock, cv) = &*self.shared;
            let mut state = lock.lock().unwrap();
            state.shutdown = true;
            cv.notify_all();
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

struct ActiveDecoder {
    source_gen: u64,
    decoder: Box<dyn VideoDecoder>,
    current: Option<VideoFrame>,
    queue: VecDeque<VideoFrame>,
    eof: bool,
    last_published_pts: Option<i64>,
}

fn decode_loop(
    shared: Arc<(Mutex<SharedState>, Condvar)>,
    published: Arc<Mutex<PublishedState>>,
    stop: Arc<AtomicBool>,
) {
    let mut active: Option<ActiveDecoder> = None;
    let mut opened_gen = 0u64;

    loop {
        let request = {
            let (lock, cv) = &*shared;
            let mut guard = lock.lock().unwrap();
            loop {
                if guard.shutdown || stop.load(Ordering::Relaxed) {
                    return;
                }
                let req = &guard.request;
                let source_needs_open = req.source_gen != opened_gen;
                let needs_frame = active.as_ref().is_some_and(|state| {
                    state.source_gen == req.source_gen
                        && req
                            .target_ms
                            .is_some_and(|target| state.needs_work(target, req.playing))
                });
                if source_needs_open || needs_frame {
                    break req.clone();
                }
                guard = cv.wait(guard).unwrap();
            }
        };

        if request.source_gen != opened_gen {
            opened_gen = request.source_gen;
            active = None;
            match request.source {
                None => {
                    let mut pub_state = published.lock().unwrap();
                    pub_state.source_gen = request.source_gen;
                    pub_state.status = VideoStatus::Idle;
                    pub_state.frame = None;
                    pub_state.frame_seq = pub_state.frame_seq.wrapping_add(1);
                }
                Some(ref path) => {
                    {
                        let mut pub_state = published.lock().unwrap();
                        pub_state.source_gen = request.source_gen;
                        pub_state.status = VideoStatus::Loading;
                    }
                    match open_decoder(path) {
                        Ok(decoder) => {
                            let info = decoder.info().clone();
                            {
                                let mut pub_state = published.lock().unwrap();
                                if pub_state.source_gen == request.source_gen {
                                    pub_state.status = VideoStatus::Ready(info);
                                }
                            }
                            active = Some(ActiveDecoder {
                                source_gen: request.source_gen,
                                decoder,
                                current: None,
                                queue: VecDeque::new(),
                                eof: false,
                                last_published_pts: None,
                            });
                            if let Some(window) = &request.window {
                                window.request_redraw();
                            }
                        }
                        Err(err) => {
                            let mut pub_state = published.lock().unwrap();
                            pub_state.source_gen = request.source_gen;
                            pub_state.status = VideoStatus::Error(err.to_string());
                            pub_state.frame = None;
                            pub_state.frame_seq = pub_state.frame_seq.wrapping_add(1);
                            if let Some(window) = &request.window {
                                window.request_redraw();
                            }
                        }
                    }
                }
            }
            continue;
        }

        let Some(state) = active.as_mut() else {
            continue;
        };
        let Some(target_ms) = request.target_ms else {
            continue;
        };

        let state_gen = state.source_gen;
        if let Err(err) = state.advance_to(target_ms, request.playing, || {
            let (lock, _) = &*shared;
            let guard = lock.lock().unwrap();
            guard.shutdown || guard.request.source_gen != state_gen
        }) {
            let mut pub_state = published.lock().unwrap();
            if pub_state.source_gen == state.source_gen {
                pub_state.status = VideoStatus::Error(err.to_string());
            }
            active = None;
            if let Some(window) = &request.window {
                window.request_redraw();
            }
            continue;
        }

        if let Some(frame) = state.frame_to_publish() {
            let mut pub_state = published.lock().unwrap();
            if pub_state.source_gen == state.source_gen {
                pub_state.frame = Some(frame);
                pub_state.frame_seq = pub_state.frame_seq.wrapping_add(1);
            }
            if let Some(window) = &request.window {
                window.request_redraw();
            }
        }
    }
}

impl ActiveDecoder {
    fn needs_work(&self, target_ms: i64, playing: bool) -> bool {
        let current_pts = self.current.as_ref().map(|f| f.pts_ms);
        let next_pts = self.queue.front().map(|f| f.pts_ms);
        if self.current.is_none() {
            return !self.eof;
        }
        if let Some(curr) = current_pts {
            if target_ms < curr - SEEK_BACKWARD_TOLERANCE_MS {
                return true;
            }
            if next_pts.is_some_and(|next| target_ms >= next) {
                return true;
            }
            if next_pts.is_none() && !self.eof && target_ms >= curr {
                return true;
            }
            if playing && !self.eof && self.queue.len() < PLAYBACK_PREFETCH_FRAMES {
                return true;
            }
        }
        false
    }

    fn advance_to(
        &mut self,
        target_ms: i64,
        playing: bool,
        mut cancelled: impl FnMut() -> bool,
    ) -> io::Result<()> {
        let should_seek = match self.current.as_ref() {
            None => target_ms > FORWARD_DECODE_LIMIT_MS,
            Some(curr) => {
                target_ms < curr.pts_ms - SEEK_BACKWARD_TOLERANCE_MS
                    || target_ms > curr.pts_ms + FORWARD_DECODE_LIMIT_MS
            }
        };

        if should_seek {
            self.decoder.seek(target_ms)?;
            self.current = None;
            self.queue.clear();
            self.eof = false;
        }

        if self.current.is_none() && !self.eof {
            match self.decoder.next_frame()? {
                Some(frame) => self.current = Some(frame),
                None => self.eof = true,
            }
        }

        // Advance forward while the next frame is at or before `target_ms`.
        loop {
            if cancelled() {
                return Ok(());
            }
            if let Some(front) = self.queue.front() {
                if front.pts_ms <= target_ms {
                    self.current = self.queue.pop_front();
                    continue;
                }
                break;
            }
            if self.eof {
                break;
            }
            match self.decoder.next_frame()? {
                Some(frame) => {
                    if self
                        .current
                        .as_ref()
                        .is_none_or(|curr| frame.pts_ms <= target_ms || curr.pts_ms > target_ms)
                        && frame.pts_ms <= target_ms
                    {
                        self.current = Some(frame);
                    } else {
                        self.queue.push_back(frame);
                        break;
                    }
                }
                None => {
                    self.eof = true;
                    break;
                }
            }
        }

        // Prefetch upcoming frames during playback so the next redraw does not wait for decode.
        if playing {
            while !self.eof && self.queue.len() < PLAYBACK_PREFETCH_FRAMES && !cancelled() {
                match self.decoder.next_frame()? {
                    Some(frame) => self.queue.push_back(frame),
                    None => {
                        self.eof = true;
                        break;
                    }
                }
            }
        }
        Ok(())
    }

    fn frame_to_publish(&mut self) -> Option<VideoFrame> {
        let frame = self.current.as_ref()?;
        if self.last_published_pts == Some(frame.pts_ms) {
            return None;
        }
        self.last_published_pts = Some(frame.pts_ms);
        Some(frame.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeDecoder {
        info: VideoInfo,
        frames: Vec<i64>,
        cursor: usize,
        seeks: Vec<i64>,
    }

    impl VideoDecoder for FakeDecoder {
        fn info(&self) -> &VideoInfo {
            &self.info
        }

        fn seek(&mut self, target_ms: i64) -> io::Result<()> {
            self.seeks.push(target_ms);
            self.cursor = self
                .frames
                .partition_point(|&pts| pts < target_ms)
                .min(self.frames.len());
            Ok(())
        }

        fn next_frame(&mut self) -> io::Result<Option<VideoFrame>> {
            let Some(&pts_ms) = self.frames.get(self.cursor) else {
                return Ok(None);
            };
            self.cursor += 1;
            Ok(Some(VideoFrame {
                width: 2,
                height: 2,
                pts_ms,
                rgba: vec![pts_ms as u8; 16],
            }))
        }
    }

    #[test]
    fn maps_video_time_with_offset_loop_and_end_hold() {
        assert_eq!(effective_video_time_ms(500, 1000, Some(5000), false), None);
        assert_eq!(
            effective_video_time_ms(1000, 1000, Some(5000), false),
            Some(0)
        );
        assert_eq!(
            effective_video_time_ms(2500, -500, Some(5000), false),
            Some(3000)
        );
        assert_eq!(
            effective_video_time_ms(7500, 0, Some(5000), false),
            Some(4999)
        );
        assert_eq!(
            effective_video_time_ms(7500, 0, Some(5000), true),
            Some(2500)
        );
    }

    #[test]
    fn active_decoder_advances_linearly_and_seeks_on_jumps() {
        let mut active = ActiveDecoder {
            source_gen: 1,
            decoder: Box::new(FakeDecoder {
                info: VideoInfo {
                    width: 2,
                    height: 2,
                    duration_ms: Some(10_000),
                    backend: "fake",
                },
                frames: (0..100).map(|i| i * 100).collect(),
                cursor: 0,
                seeks: Vec::new(),
            }),
            current: None,
            queue: VecDeque::new(),
            eof: false,
            last_published_pts: None,
        };

        active.advance_to(250, true, || false).unwrap();
        assert_eq!(active.frame_to_publish().unwrap().pts_ms, 200);
        assert!(!active.queue.is_empty());

        active.advance_to(350, true, || false).unwrap();
        assert_eq!(active.frame_to_publish().unwrap().pts_ms, 300);

        active.advance_to(5_000, false, || false).unwrap();
        assert_eq!(active.frame_to_publish().unwrap().pts_ms, 5_000);

        active.advance_to(1_200, false, || false).unwrap();
        assert_eq!(active.frame_to_publish().unwrap().pts_ms, 1_200);
    }

    #[test]
    fn decodes_and_seeks_real_mp4_when_ffmpeg_generates_sample() {
        let Ok(status) = std::process::Command::new("ffmpeg")
            .arg("-version")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
        else {
            return;
        };
        if !status.success() {
            return;
        }
        let sample =
            std::env::temp_dir().join(format!("arco-video-test-{}.mp4", std::process::id()));
        let _ = std::fs::remove_file(&sample);
        let generated = std::process::Command::new("ffmpeg")
            .args([
                "-y",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=red:s=64x64:d=1.0:r=30",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&sample)
            .status()
            .unwrap();
        assert!(generated.success());

        let mut decoder = open_decoder(&sample).unwrap();
        assert_eq!(decoder.info().width, 64);
        assert_eq!(decoder.info().height, 64);
        let first = decoder.next_frame().unwrap().unwrap();
        assert_eq!(first.width, 64);
        assert_eq!(first.height, 64);
        assert_eq!(first.rgba.len(), 64 * 64 * 4);
        // Red pixel in yuv420p -> RGB ~(255, 0, 0), alpha must be 255.
        assert!(first.rgba[0] > 200 && first.rgba[1] < 40 && first.rgba[3] == 255);

        decoder.seek(400).unwrap();
        let sought = decoder.next_frame().unwrap().unwrap();
        assert_eq!(sought.rgba.len(), 64 * 64 * 4);
        let _ = std::fs::remove_file(&sample);
    }
}
