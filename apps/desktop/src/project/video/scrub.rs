//! Bounded, in-memory previews from playback and slider gestures.
//! No indexing job, second decoder, writes to the project or work while idle.
use super::VideoFrame;
use std::{
    collections::{BTreeMap, VecDeque},
    sync::Arc,
};

const MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_FRAMES: usize = 384;
const SAMPLE_US: i64 = 15_000;
const EDGE: u32 = 256;
pub(super) const MAX_LEAD_US: i64 = 150_000;

#[derive(Default)]
pub(super) struct Previews {
    frames: BTreeMap<i64, VideoFrame>,
    order: VecDeque<i64>,
    bytes: usize,
}

// A backwards drag can land just before the first cached picture of a GOP.
// While decoding catches up, consume that short preview run at a reduced
// rate so its existing lead shrinks. Do not jump back to the previous GOP.
// This never changes the actual seek target, audio or the full-size result.
#[derive(Default)]
pub(super) struct Recovery {
    start: i64,
    lead: i64,
}
impl Recovery {
    pub fn start(t: i64, current: Option<&VideoFrame>) -> Self {
        let lead = current
            .filter(|f| f.preview)
            .map_or(0, |f| f.pts_us.saturating_sub(t));
        Self {
            start: t,
            // During a fast reverse sweep the pointer may already be
            // farther ahead of the decoder. Reuse only that existing lead,
            // and let the first accurate frame correct large discrepancies.
            lead: if (1..=super::FORWARD_DECODE_LIMIT_US).contains(&lead) {
                lead
            } else {
                0
            },
        }
    }
    pub fn select<'a>(
        &mut self,
        previews: &'a Previews,
        t: i64,
        previous: Option<i64>,
        progress: Option<&'a VideoFrame>,
    ) -> Option<&'a VideoFrame> {
        // Only bridge a cold gap if the first actual PTS is closer than
        // both the displayed picture and the current decode position.
        if self.lead == 0
            && !previews.covers(t)
            && let Some((&next, _)) = previews.frames.range(t..).next()
            && (1..=MAX_LEAD_US).contains(&(next - t))
            && previous.is_none_or(|p| p.abs_diff(t) > (next - t) as u64)
            && progress.is_none_or(|f| f.pts_us > t || f.pts_us.abs_diff(t) > (next - t) as u64)
        {
            self.start = t;
            self.lead = next - t;
        }
        let elapsed = t.saturating_sub(self.start).max(0);
        let remaining = self.lead.saturating_sub(elapsed - elapsed / 3).max(0);
        let ceiling = t.saturating_add(remaining);
        let cached = previews
            .frames
            .range(..=ceiling)
            .next_back()
            .map(|(_, f)| f)
            .filter(|f| t.saturating_sub(f.pts_us) <= f.duration_us.clamp(50_000, 100_000));
        let candidate = cached
            .into_iter()
            .chain(progress.filter(|f| f.pts_us <= t))
            .max_by_key(|f| f.pts_us)?;
        if let Some(p) = previous {
            if p == candidate.pts_us || (p <= t && candidate.pts_us < p) {
                return None;
            }
            if p > t
                && candidate.pts_us < p
                && (t.abs_diff(candidate.pts_us) > t.abs_diff(p) || p <= ceiling)
            {
                return None;
            }
        }
        Some(candidate)
    }
}

impl Previews {
    // If decoding has not caught up, show the closest frame between the
    // last displayed time and the pointer. Never rewind a forward gesture.
    pub fn at(&self, t: i64, previous: Option<i64>) -> Option<&VideoFrame> {
        let before = self.frames.range(..=t).next_back().map(|(_, f)| f);
        let after = self.frames.range(t..).next().map(|(_, f)| f);
        before
            .into_iter()
            .chain(after)
            .filter(|f| {
                let error = f.pts_us.abs_diff(t);
                match previous {
                    None => error <= 50_000,
                    Some(p) => {
                        error < p.abs_diff(t)
                            && (error <= 16_667
                                || (p < t && f.pts_us <= t)
                                || (p > t && f.pts_us >= t))
                    }
                }
            })
            .min_by_key(|f| f.pts_us.abs_diff(t))
    }
    pub fn covers(&self, t: i64) -> bool {
        self.frames
            .range(..=t)
            .next_back()
            .is_some_and(|(_, f)| t.saturating_sub(f.pts_us) < f.duration_us.clamp(16_667, 100_000))
    }
    // A tiny gap before a cached run is common when changing direction.
    // Don't throw away the decoder's current position for a single pointer
    // sample. Hold and release will still request exact positioning.
    pub fn starts_near(&self, t: i64) -> bool {
        self.frames
            .range(t..=t.saturating_add(75_000))
            .next()
            .is_some()
    }
    pub fn needs(&self, pts: i64) -> bool {
        self.frames
            .range(pts.saturating_sub(SAMPLE_US)..=pts.saturating_add(SAMPLE_US))
            .next()
            .is_none()
    }
    pub fn insert(&mut self, frame: VideoFrame) {
        let size = frame.pixels.len();
        debug_assert!(frame.preview && size <= MAX_BYTES);
        if self.frames.contains_key(&frame.pts_us) {
            return;
        }
        while self.frames.len() >= MAX_FRAMES || self.bytes + size > MAX_BYTES {
            let oldest = self.order.pop_front().unwrap();
            let f = self.frames.remove(&oldest).unwrap();
            self.bytes -= f.pixels.len();
        }
        self.order.push_back(frame.pts_us);
        self.bytes += frame.pixels.len();
        self.frames.insert(frame.pts_us, frame);
    }
}

pub(super) fn dimensions(mut reduced: super::FrameLayout) -> (super::FrameLayout, u32) {
    let [w, h] = reduced.size;
    let stride = w.max(h).div_ceil(EDGE);
    reduced.size = reduced.size.map(|d| d.div_ceil(stride));
    reduced.chroma = reduced.chroma.map(|d| d.div_ceil(stride));
    (reduced, stride)
}

// Sample the centre of each cell directly in the Y/U/V planes. Preserve
// range, matrix, display aspect and orientation, including odd final rows.
pub(super) fn reduce(frame: &VideoFrame) -> VideoFrame {
    let (format, step) = dimensions(frame.layout);
    let step = step as usize;
    if frame.preview {
        return frame.clone();
    }
    let mut pixels = Vec::with_capacity(format.byte_len().unwrap());
    let mut input = frame.pixels.as_slice();
    for [w, h] in [frame.layout.size, frame.layout.chroma, frame.layout.chroma] {
        let (plane, rest) = input.split_at((w * h) as usize);
        input = rest;
        for rows in plane.chunks(w as usize * step) {
            let y = (step / 2).min(rows.len() / w as usize - 1) * w as usize;
            let row = &rows[y..y + w as usize];
            let mut cells = row.chunks_exact(step);
            pixels.extend(cells.by_ref().map(|cell| cell[step / 2]));
            let tail = cells.remainder();
            if !tail.is_empty() {
                pixels.push(tail[(step / 2).min(tail.len() - 1)]);
            }
        }
    }
    VideoFrame {
        layout: format,
        pixels: Arc::new(pixels),
        preview: true,
        ..frame.clone()
    }
}
