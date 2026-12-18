mod ffmpeg;
mod scrub;

use ffmpeg::Decoder;
use std::{
    collections::VecDeque,
    io,
    path::PathBuf,
    sync::{Arc, Condvar, Mutex},
    thread::{self, JoinHandle},
};
use winit::window::Window;

const FORWARD_DECODE_LIMIT_US: i64 = 500_000;
const PLAYBACK_PREFETCH_FRAMES: usize = 2;
const BUFFER_BUDGET: usize = 48 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoInfo {
    pub width: u32,
    pub height: u32,
    pub duration_ms: Option<u64>,
    pub backend: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameLayout {
    pub size: [u32; 2],
    pub chroma: [u32; 2],
    pub matrix: i32,
    pub full: bool,
    pub turns: i32,
    pub chroma_location: i32,
}

impl FrameLayout {
    fn byte_len(self) -> Option<usize> {
        let [w, h] = self.size;
        let [cw, ch] = self.chroma;
        if !(1..=8192).contains(&w)
            || !(1..=8192).contains(&h)
            || !(1..=w).contains(&cw)
            || !(1..=h).contains(&ch)
            || w * h > 4096 * 2304
        {
            return None;
        }
        let len = (w * h + 2 * cw * ch) as usize;
        (len <= BUFFER_BUDGET / 3).then_some(len)
    }
}

#[derive(Clone)]
pub struct VideoFrame {
    pub layout: FrameLayout,
    pub aspect: f32,
    pub pts_us: i64,
    duration_us: i64,
    pub preview: bool,
    // Clones across the mailbox share a single packed Y/U/V allocation.
    pub pixels: Arc<Vec<u8>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum VideoStatus {
    #[default]
    Idle,
    Loading,
    Ready(VideoInfo),
    Error(String),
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
struct Request {
    source: Option<Arc<PathBuf>>,
    generation: u64,
    epoch: u64,
    target_us: Option<i64>,
    playing: bool,
    scrubbing: bool,
    settling: bool,
    window: Option<Arc<Window>>,
}

#[derive(Default)]
struct Mailbox {
    request: Option<Request>,
    epoch: u64,
    shutdown: bool,
    status: Option<VideoStatus>,
    frame: Option<Option<VideoFrame>>,
    // Latest picture decoded on this seek, even when too far from the
    // moving audio clock to count as a precise result.
    progress: Option<VideoFrame>,
    previews: scrub::Previews,
}

type Shared = Arc<(Mutex<Mailbox>, Condvar)>;

#[derive(Default)]
pub struct VideoPlayer {
    shared: Shared,
    worker: Option<JoinHandle<()>>,
    request: Request,
    cached_status: VideoStatus,
    current: Option<VideoFrame>,
    seek_pending: bool,
    scrubbing: bool,
    recovery: scrub::Recovery,
}

impl VideoPlayer {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn status(&self) -> &VideoStatus {
        &self.cached_status
    }
    pub fn current_frame(&self) -> Option<&VideoFrame> {
        self.current.as_ref()
    }

    pub fn invalidate_seek(&mut self) {
        self.seek_pending = true;
    }

    pub fn set_scrubbing(&mut self, active: bool) {
        self.scrubbing = active;
    }

    /// The UI owns transport time. Only discontinuities invalidate work in
    /// progress. Regular playback ticks coalesce while the decoder catches up.
    pub fn sync(
        &mut self,
        source: Option<PathBuf>,
        source_time_ms: i64,
        offset_ms: i32,
        loop_playback: bool,
        playing: bool,
        window: Option<&Arc<Window>>,
    ) -> bool {
        let changed = self.request.source.as_deref() != source.as_ref();
        if !changed && source.is_none() {
            return false;
        }
        let mut dirty = false;
        if changed {
            self.request.source = source.map(Arc::new);
            self.request.generation = self.request.generation.wrapping_add(1);
            self.request.window = window.cloned();
            dirty = self.current.take().is_some();
            self.cached_status = if self.request.source.is_some() {
                VideoStatus::Loading
            } else {
                VideoStatus::Idle
            };
            if self.worker.is_none() {
                let shared = Arc::clone(&self.shared);
                match thread::Builder::new()
                    .name("arco-video".into())
                    .spawn(move || decode_loop(shared))
                {
                    Ok(handle) => self.worker = Some(handle),
                    Err(e) => {
                        self.cached_status = VideoStatus::Error(e.to_string());
                        return dirty;
                    }
                }
            }
        }
        let (lock, cv) = &*self.shared;
        let mut mailbox = lock.lock().unwrap();
        if changed {
            mailbox.status = None;
            mailbox.frame = None;
            mailbox.previews = scrub::Previews::default();
        } else if let Some(status) = mailbox.status.take() {
            self.cached_status = status;
        }
        let duration = match &self.cached_status {
            VideoStatus::Ready(info) => info.duration_ms,
            _ => None,
        };
        let target = self
            .request
            .source
            .as_ref()
            .and_then(|_| {
                effective_video_time_ms(source_time_ms, offset_ms, duration, loop_playback)
            })
            .map(|t| t.saturating_mul(1000));
        let old = self.request.target_us;
        let advancing = matches!((old, target), (Some(a), Some(b))
            if playing && b >= a && b - a <= FORWARD_DECODE_LIMIT_US);
        let explicit_seek = std::mem::take(&mut self.seek_pending);
        // Audio resumes while the mouse can still be held down. Once time
        // advances without a pointer seek, let the decoder resume prefetch.
        let scrub = self.scrubbing
            && target.is_some()
            && (!playing || explicit_seek || (self.request.scrubbing && old == target));
        let mut settling = !scrub
            && target.is_some()
            && (self.request.scrubbing
                || explicit_seek
                || (self.request.settling && (advancing || old == target) && !changed));
        if settling
            && playing
            && (self.request.scrubbing || explicit_seek || !self.request.playing)
            && let Some(t) = target
        {
            self.recovery = scrub::Recovery::start(t, self.current.as_ref());
        }
        let cache_hit = scrub
            && target.is_some_and(|t| {
                mailbox.previews.covers(t)
                    || playing
                        && self.current.as_ref().is_some_and(|f| f.pts_us > t)
                        && mailbox.previews.starts_near(t)
            });
        // Dragging is one continuous operation. Expiring every packet on each
        // mouse move used to starve the worker, especially on reverse seeks.
        let discontinuity = changed
            || self.request.scrubbing != scrub
            || (!scrub
                && (explicit_seek
                    || self.request.playing != playing
                    || (old != target && !advancing)));
        if discontinuity || (cache_hit && old != target) {
            self.request.epoch = self.request.epoch.wrapping_add(1);
            mailbox.epoch = self.request.epoch;
            mailbox.frame = None;
            mailbox.progress = None;
        }
        if target.is_none() || matches!(self.cached_status, VideoStatus::Error(_)) {
            dirty |= self.current.take().is_some();
        } else if let Some(t) = target {
            let previous = self.current.as_ref().map(|f| f.pts_us);
            let showing_preview = self.current.as_ref().is_some_and(|f| f.preview);
            let ready = mailbox.frame.take().filter(|frame| {
                // While audio advances after release the first exact result
                // can already trail the preview. Let the worker catch up.
                !showing_preview
                    || !settling
                    || !playing
                    || !advancing
                    || previous.is_some_and(|p| p.saturating_sub(t) > scrub::MAX_LEAD_US)
                    || frame
                        .as_ref()
                        .is_none_or(|f| previous.is_none_or(|p| f.pts_us >= p))
            });
            if let Some(frame) = ready {
                settling = false;
                mailbox.progress = None;
                dirty |= showing_preview
                    || self.current.as_ref().map(|f| f.pts_us) != frame.as_ref().map(|f| f.pts_us);
                self.current = frame;
            } else if scrub || settling || showing_preview {
                let preview = if settling && playing {
                    self.recovery
                        .select(&mailbox.previews, t, previous, mailbox.progress.as_ref())
                } else {
                    mailbox.previews.at(t, previous)
                };
                if let Some(preview) = preview {
                    self.current = Some(preview.clone());
                    dirty = true;
                }
            }
        }
        self.request.settling = settling;
        if discontinuity || old != target {
            self.request.target_us = target;
            self.request.playing = playing;
            self.request.scrubbing = scrub;
            if cache_hit {
                // The display thread already has a preview. Cancel obsolete
                // work without waking a sleeping decoder on every mouse event.
                mailbox.request = None;
            } else {
                mailbox.request = Some(self.request.clone());
                cv.notify_one();
            }
        }
        dirty
    }
}

impl Drop for VideoPlayer {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            let (lock, cv) = &*self.shared;
            lock.lock().unwrap().shutdown = true;
            cv.notify_one();
            let _ = worker.join();
        }
    }
}

fn decode_loop(shared: Shared) {
    let (lock, cv) = &*shared;
    let mut active = None;
    let mut generation = 0;
    let mut published = None;
    loop {
        let request = {
            let mut m = lock.lock().unwrap();
            while !m.shutdown && m.request.is_none() {
                m = cv.wait(m).unwrap();
            }
            if m.shutdown {
                return;
            }
            m.request.take().unwrap()
        };
        let cancelled = || {
            let m = lock.lock().unwrap();
            m.shutdown || m.epoch != request.epoch
        };
        let redraw = || {
            if let Some(w) = &request.window {
                w.request_redraw();
            }
        };
        if request.generation != generation {
            generation = request.generation;
            active = None;
            published = None;
            let Some(path) = &request.source else {
                continue;
            };
            let status = match Decoder::open(path) {
                Ok(decoder) => {
                    let info = decoder.info.clone();
                    active = Some(Playback::new(decoder));
                    VideoStatus::Ready(info)
                }
                Err(err) => VideoStatus::Error(format!("{}: {err}", path.display())),
            };
            let mut m = lock.lock().unwrap();
            if m.request
                .as_ref()
                .is_none_or(|next| next.generation == generation)
            {
                m.status = Some(status);
            }
            drop(m);
            redraw();
        }
        let Some(state) = active.as_mut() else {
            continue;
        };
        let Some(target) = request.target_us else {
            published = None;
            continue;
        };
        // A newly opened stream can be shorter than the saved project time.
        // Let sync() apply hold/loop to the newly published duration first.
        if state
            .decoder
            .info
            .duration_ms
            .is_some_and(|d| target as u64 / 1000 >= d)
        {
            continue;
        }
        if request.scrubbing && lock.lock().unwrap().previews.covers(target) {
            continue;
        }
        let mut last_feedback = None;
        let mut observe = |frame: &VideoFrame| {
            // Preserve recently played pictures for scrubbing back through
            // the section just heard. Only sample on the decoder thread.
            if !request.playing && !request.scrubbing && !request.settling && !frame.preview {
                return None;
            }
            let mut m = lock.lock().unwrap();
            if m.epoch == request.epoch
                && (m.previews.needs(frame.pts_us) || request.settling && request.playing)
            {
                drop(m);
                let preview = scrub::reduce(frame);
                m = lock.lock().unwrap();
                if m.epoch == request.epoch {
                    if request.settling && request.playing {
                        m.progress = Some(preview.clone());
                    }
                    if m.previews.needs(preview.pts_us) {
                        m.previews.insert(preview);
                    }
                    if request.settling
                        && !request.playing
                        && last_feedback.is_none_or(|at: std::time::Instant| {
                            at.elapsed() >= std::time::Duration::from_millis(16)
                        })
                    {
                        drop(m);
                        redraw();
                        last_feedback = Some(std::time::Instant::now());
                        return None;
                    }
                }
            }
            m.request
                .as_ref()
                .filter(|_| request.scrubbing || request.settling && request.playing)
                .and_then(|r| r.target_us)
        };
        let cold_release =
            request.settling && request.playing && !lock.lock().unwrap().previews.covers(target);
        let result = state
            .position_observing(
                target,
                request.scrubbing,
                cold_release,
                &cancelled,
                &mut observe,
            )
            .and_then(|resolved| {
                let mut m = lock.lock().unwrap();
                if m.epoch != request.epoch || m.shutdown {
                    return Ok(());
                }
                let frame = state.current.as_ref().filter(|f| f.pts_us <= resolved);
                let id = (request.epoch, frame.map(|f| f.pts_us));
                let changed = published != Some(id);
                if changed && !request.scrubbing {
                    m.frame = Some(frame.cloned());
                    published = Some(id);
                }
                if state.eof
                    && state.decoder.info.duration_ms.is_none()
                    && let Some(last) = state.queue.back().or(state.current.as_ref())
                {
                    let end = last.pts_us.saturating_add(last.duration_us).max(1) as u64;
                    state.decoder.info.duration_ms = Some(end.div_ceil(1000));
                    m.status = Some(VideoStatus::Ready(state.decoder.info.clone()));
                }
                drop(m);
                if changed {
                    redraw();
                }
                // Publish first. Never make the current frame wait for lookahead.
                if request.playing && !request.scrubbing {
                    state.prefetch(&cancelled)?
                }
                Ok(())
            });
        if let Err(e) = result
            && e.kind() != io::ErrorKind::Interrupted
            && !cancelled()
        {
            let mut m = lock.lock().unwrap();
            if m.epoch != request.epoch {
                continue;
            }
            m.status = Some(VideoStatus::Error(e.to_string()));
            m.frame = Some(None);
            drop(m);
            active = None;
            redraw();
        }
    }
}

struct Playback {
    decoder: Decoder,
    current: Option<VideoFrame>,
    queue: VecDeque<VideoFrame>,
    eof: bool,
    start: bool,
}

impl Playback {
    fn new(decoder: Decoder) -> Self {
        Self {
            decoder,
            current: None,
            queue: VecDeque::with_capacity(2),
            eof: false,
            start: true,
        }
    }

    fn read(&mut self, cancelled: &impl Fn() -> bool) -> io::Result<()> {
        match self.decoder.next_frame(cancelled)? {
            Some(frame) => self.queue.push_back(frame),
            None => self.eof = true,
        }
        Ok(())
    }

    #[cfg(test)]
    fn position(&mut self, target: i64, cancelled: &impl Fn() -> bool) -> io::Result<()> {
        self.position_observing(target, false, false, cancelled, &mut |_| None)
            .map(|_| ())
    }

    fn seek(&mut self, target: i64) -> io::Result<()> {
        self.decoder.seek(target)?;
        self.current = None;
        self.queue.clear();
        self.eof = false;
        self.start = target == 0;
        Ok(())
    }

    // Near the end of a long GOP, the next keyframe can be much closer
    // than the preceding one. Prime a short preview run only on a cold
    // playback seek. The exact pass below still starts at the true target.
    fn prime_recovery(
        &mut self,
        target: i64,
        cancelled: &impl Fn() -> bool,
        observe: &mut impl FnMut(&VideoFrame) -> Option<i64>,
    ) -> io::Result<()> {
        let until = target.saturating_add(scrub::MAX_LEAD_US);
        self.seek(until)?;
        for _ in 0..6 {
            let Some(frame) = self.decoder.read_toward(Some(i64::MAX), cancelled)? else {
                break;
            };
            if frame.pts_us < target || frame.pts_us > until.saturating_add(100_000) {
                break;
            }
            observe(&frame);
        }
        Ok(())
    }

    fn position_observing(
        &mut self,
        mut target: i64,
        scrubbing: bool,
        cold_release: bool,
        cancelled: &impl Fn() -> bool,
        observe: &mut impl FnMut(&VideoFrame) -> Option<i64>,
    ) -> io::Result<i64> {
        let seek = match &self.current {
            // A prior request may have been cancelled between a successful
            // seek and its first decoded picture, including a preview probe.
            None => !self.start || self.eof || target > FORWARD_DECODE_LIMIT_US,
            Some(f) => {
                (target < f.pts_us && !self.start)
                    || (!self.eof
                        && target.saturating_sub(f.pts_us) > 100_000
                        && self.decoder.keyframe(target).map_or_else(
                            || target.saturating_sub(f.pts_us) > FORWARD_DECODE_LIMIT_US,
                            |key| key > f.pts_us,
                        ))
            }
        };
        let prime = cold_release
            && (seek
                || self
                    .current
                    .as_ref()
                    .is_some_and(|f| target.saturating_sub(f.pts_us) > FORWARD_DECODE_LIMIT_US))
            && self
                .decoder
                .keyframe(target)
                .is_some_and(|key| target.saturating_sub(key) > FORWARD_DECODE_LIMIT_US)
            && self
                .decoder
                .keyframe(target.saturating_add(scrub::MAX_LEAD_US))
                .is_some_and(|key| key > target);
        // The extra seek is speculative. A bad or sparse index must
        // not prevent the normal seek from resolving the actual frame.
        if prime
            && let Err(e) = self.prime_recovery(target, cancelled, observe)
            && e.kind() == io::ErrorKind::Interrupted
        {
            return Err(e);
        }
        if seek || prime {
            self.seek(target)?;
        }
        let mut last_key = None;
        let sample = scrubbing
            || prime
            || seek
            || self
                .current
                .as_ref()
                .is_some_and(|f| target.saturating_sub(f.pts_us) > 50_000);
        loop {
            if cancelled() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            if self.queue.is_empty() && !self.eof {
                if sample {
                    match self.decoder.read_toward(Some(target), cancelled)? {
                        Some(frame) => self.queue.push_back(frame),
                        None => self.eof = true,
                    }
                } else {
                    self.read(cancelled)?
                }
            }
            let Some(next) = self.queue.front() else {
                break;
            };
            if self.current.is_some() && next.pts_us > target {
                break;
            }
            if self.current.is_some() {
                self.start = false;
            }
            self.current = self.queue.pop_front();
            let frame = self.current.as_ref().unwrap();
            if let Some(latest) = observe(frame) {
                if !scrubbing {
                    // Playback is moving while we decode from a keyframe.
                    // Avoid restoring and uploading a known-stale full frame.
                    if latest > target {
                        target = latest;
                        // The MP4 index may use decode timestamps. Allow for
                        // B-frame reordering and try each hint at most once.
                        if target.saturating_sub(frame.pts_us) > 200_000
                            && let Some(key) = self.decoder.keyframe(target)
                            && key > frame.pts_us
                            && target.saturating_sub(key) >= 50_000
                            && last_key != Some(key)
                        {
                            self.seek(target)?;
                            last_key = Some(key);
                        }
                    }
                } else if latest < frame.pts_us
                    || (latest.saturating_sub(frame.pts_us) > 100_000
                        && self.decoder.keyframe(latest).map_or_else(
                            || latest.abs_diff(target) > FORWARD_DECODE_LIMIT_US as u64,
                            |key| key > frame.pts_us,
                        ))
                {
                    // Work on a different keyframe is now obsolete. At least one
                    // preview was saved, even when input outruns the decoder.
                    break;
                }
            }
        }
        let frame = self
            .current
            .as_mut()
            .ok_or_else(|| io::Error::other("No decodable video frames"))?;
        if !scrubbing && frame.preview {
            self.decoder.restore(frame)?;
        }
        Ok(target)
    }

    fn prefetch(&mut self, cancelled: &impl Fn() -> bool) -> io::Result<()> {
        let Some(current) = &self.current else {
            return Ok(());
        };
        let max =
            PLAYBACK_PREFETCH_FRAMES.min((BUFFER_BUDGET / current.pixels.len()).saturating_sub(2));
        while self.queue.len() < max && !self.eof {
            self.read(cancelled)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
    fn disabled_video_has_no_worker() {
        let mut player = VideoPlayer::new();
        assert!(!player.sync(None, 0, 0, false, false, None));
        assert!(player.worker.is_none());
    }

    #[test]
    #[ignore = "uses local Arco media library and packaging/media/fixtures.py"]
    fn portable_codec_matrix() {
        let dir = PathBuf::from(std::env::var_os("ARCO_VIDEO_FIXTURES").unwrap());
        for name in [
            "h264.mov",
            "h264.mkv",
            "vp8.webm",
            "vp9.webm",
            "hevc.mp4",
            "mpeg4.avi",
            "mjpeg.avi",
        ] {
            let mut decoder =
                Decoder::open(&dir.join(name)).unwrap_or_else(|err| panic!("{name}: {err}"));
            let mut count = 0;
            while let Some(frame) = decoder.next_frame(&|| false).unwrap() {
                assert_eq!(frame.layout.size, [320, 180]);
                count += 1;
            }
            assert_eq!(count, 24, "{name}");
        }
        assert!(Decoder::open(&dir.join("missing.mp4")).is_err());
        assert!(Decoder::open(&std::env::current_exe().unwrap()).is_err());
    }

    #[test]
    #[ignore = "uses local Arco media library and packaging/media/fixtures.py"]
    fn decoded_frames_match_the_timeline() {
        use std::time::Instant;
        let dir = PathBuf::from(std::env::var_os("ARCO_VIDEO_FIXTURES").unwrap());
        let path = dir.join("bench.mp4");
        let started = Instant::now();
        let mut decoder = Decoder::open(&path).unwrap();
        let first = decoder.next_frame(&|| false).unwrap().unwrap();
        let opening = started.elapsed();
        assert_eq!(first.layout.size, [1920, 1080]);
        assert_eq!(first.pixels.len(), 3110400);
        assert_eq!(first.pts_us, 0);
        let mut count = 1;
        while let Some(frame) = decoder.next_frame(&|| false).unwrap() {
            assert_eq!(frame.pts_us, (count * 1_000_000 + 30) / 60);
            count += 1;
        }
        assert_eq!(count, 300);
        eprintln!(
            "1080p60 frames={count} first={opening:?} total={:?}",
            started.elapsed()
        );
        let mut state = Playback::new(Decoder::open(&dir.join("vfr.mp4")).unwrap());
        let mut stamps = Vec::new();
        while let Some(frame) = state.decoder.next_frame(&|| false).unwrap() {
            use sha2::Digest;
            stamps.push((frame.pts_us, sha2::Sha256::digest(frame.pixels.as_slice())));
        }
        assert_eq!(stamps.len(), 150);
        assert_eq!(stamps[30].0, 2_000_000);
        assert_eq!(stamps.last().unwrap().0, 3_983_333);
        state.eof = true;
        for target in [
            3050, 550, 100, 2210, 3950, 1350, 1850, 2500, 0, 1, 2000, 1999, 2001, 1989, 3999,
        ] {
            let t = target * 1000;
            state.position(t, &|| false).unwrap();
            let expected = stamps.iter().rev().find(|(p, _)| *p <= t).unwrap();
            let frame = state.current.as_ref().unwrap();
            assert_eq!(frame.pts_us, expected.0, "seeking to {t}");
            use sha2::Digest;
            assert_eq!(sha2::Sha256::digest(frame.pixels.as_slice()), expected.1);
        }
    }

    #[test]
    #[ignore = "uses local Arco media library and packaging/media/fixtures.py"]
    fn playback_seek_crosses_a_keyframe_without_publishing_future_frames() {
        let dir = PathBuf::from(std::env::var_os("ARCO_VIDEO_FIXTURES").unwrap());
        let mut playback = Playback::new(Decoder::open(&dir.join("bench.mp4")).unwrap());
        // Cancel after repositioning, before receiving the first picture.
        playback.seek(3_000_000).unwrap();
        playback.position(0, &|| false).unwrap();
        assert_eq!(playback.current.as_ref().unwrap().pts_us, 0);
        let mut previews = Vec::new();
        let resolved = playback
            .position_observing(1_900_000, false, true, &|| false, &mut |frame| {
                previews.push(frame.pts_us);
                (frame.pts_us < 1_900_000).then_some(2_052_000)
            })
            .unwrap();
        assert_eq!(resolved, 2_052_000);
        let frame = playback.current.as_ref().unwrap();
        assert_eq!(frame.pts_us, 2_050_000);
        assert!(!frame.preview);
        assert!(previews.len() < 30, "decoded {} frames", previews.len());
        // A stationary target immediately preceding the keyframe still
        // resolves to the exact earlier frame, regardless of priming.
        playback
            .position_observing(1_900_000, false, true, &|| false, &mut |_| None)
            .unwrap();
        let frame = playback.current.as_ref().unwrap();
        assert_eq!(frame.pts_us, 1_900_000);
        assert!(!frame.preview);
    }

    #[test]
    #[ignore = "uses local Arco media library and packaging/media/fixtures.py"]
    fn scrub_cache_follows_drag_and_release_restores_exact_pixels() {
        use std::time::{Duration, Instant};
        let dir = PathBuf::from(std::env::var_os("ARCO_VIDEO_FIXTURES").unwrap());
        let src = dir.join("bench.mp4");
        let mut p = VideoPlayer::new();
        p.set_scrubbing(true);
        let start = Instant::now();
        // Decode one long GOP. Scrub back through it without waiting for a
        // second decode or needing another pointer event to accept a frame.
        loop {
            p.sync(Some(src.clone()), 1800, 0, false, false, None);
            if p.current_frame()
                .is_some_and(|f| f.preview && f.pts_us == 1_800_000)
            {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(5), "{:?}", p.status());
            thread::sleep(Duration::from_millis(1));
        }
        for n in (1..=100).rev() {
            let t = (n * 1000 + 59) / 60;
            p.invalidate_seek();
            assert!(p.sync(Some(src.clone()), t, 0, false, false, None));
            let f = p.current_frame().unwrap();
            assert!(f.preview);
            assert_eq!(f.pts_us, (n * 1_000_000 + 30) / 60);
            assert_eq!(f.layout.size, [240, 135]);
            assert!(p.shared.0.lock().unwrap().request.is_none());
        }
        // While dragging, the nearest preview can be a frame ahead. After
        // release we require the exact preceding frame even for a fixed clock.
        p.invalidate_seek();
        p.sync(Some(src.clone()), 499, 0, false, false, None);
        assert_eq!(p.current_frame().unwrap().pts_us, 500_000);
        p.set_scrubbing(false);
        let start = Instant::now();
        loop {
            p.sync(Some(src.clone()), 499, 0, false, false, None);
            if p.current_frame().is_some_and(|f| !f.preview) {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(3), "{:?}", p.status());
            thread::sleep(Duration::from_millis(1));
        }
        let f = p.current_frame().unwrap();
        assert_eq!(f.pts_us, 483_333);
        let mut decoder = Decoder::open(&src).unwrap();
        for _ in 0..29 {
            decoder.next_frame(&|| false).unwrap().unwrap();
        }
        let expected = decoder.next_frame(&|| false).unwrap().unwrap();
        assert!(expected.pixels == f.pixels);
        for _ in 0..10 {
            assert!(!p.sync(Some(src.clone()), 499, 0, false, false, None));
        }
        p.set_scrubbing(true);
        p.sync(Some(dir.join("vfr.mp4")), 499, 0, false, false, None);
        assert!(p.current_frame().is_none());
    }

    #[test]
    #[ignore = "uses local Arco media library and packaging/media/fixtures.py"]
    fn latest_scrub_and_loop_win() {
        use std::time::{Duration, Instant};
        let dir = PathBuf::from(std::env::var_os("ARCO_VIDEO_FIXTURES").unwrap());
        let path = dir.join("vfr.mp4");
        let mut player = VideoPlayer::new();
        for t in [2200, 3600, 3900, 300, 3200] {
            player.sync(Some(path.clone()), t, 0, false, false, None);
        }
        for (t, playing, repeat, expected) in [
            (2000, false, false, 2_000_000),
            (1999, false, false, 1_933_333),
            (8000, true, false, 3_983_333),
            (8000, true, true, 0),
        ] {
            let start = Instant::now();
            loop {
                player.sync(Some(path.clone()), t, 0, repeat, playing, None);
                if player.current_frame().is_some_and(|f| f.pts_us == expected) {
                    break;
                }
                assert!(
                    start.elapsed() < Duration::from_secs(3),
                    "t={t} status={:?} frame={:?}",
                    player.status(),
                    player.current_frame().map(|f| f.pts_us)
                );
                thread::sleep(Duration::from_millis(1));
            }
        }
        assert!(player.sync(None, 0, 0, false, false, None));
        assert!(player.current_frame().is_none());
        // Restore a saved time beyond EOF before duration metadata is known.
        let start = Instant::now();
        while !player.sync(Some(path.clone()), 9000, 0, true, false, None) {
            assert!(
                start.elapsed() < Duration::from_secs(3),
                "{:?}",
                player.status()
            );
            thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(player.current_frame().unwrap().pts_us, 1_000_000);
        assert!(!player.sync(Some(path.clone()), 9000, 0, true, false, None));
        assert!(player.sync(Some(path), 0, 1, false, false, None));
        assert!(player.current_frame().is_none());
    }

    #[test]
    fn validates_odd_and_oversized_planes() {
        let mut layout = FrameLayout {
            size: [641, 361],
            chroma: [321, 181],
            matrix: 601,
            full: false,
            turns: 0,
            chroma_location: 1,
        };
        assert_eq!(layout.byte_len(), Some(641 * 361 + 2 * 321 * 181));
        layout.size = [u32::MAX, 9999];
        assert_eq!(layout.byte_len(), None);
    }
}
