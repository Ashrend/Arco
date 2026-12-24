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
