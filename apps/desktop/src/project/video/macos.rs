use std::{
    ffi::c_void,
    io,
    path::Path,
    ptr::{self, NonNull},
};

use objc2::{
    msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject},
};
use objc2_core_foundation::{CFRelease, CFString};
use objc2_foundation::{NSDictionary, NSNumber, NSString};

use super::{VideoDecoder, VideoFrame, VideoInfo};

const K_CV_PIXEL_FORMAT_TYPE_32_BGRA: u32 = 0x4247_5241;
const K_CM_TIME_FLAGS_VALID: u32 = 1;
const K_CM_TIME_FLAGS_POSITIVE_INFINITY: u32 = 1 << 2;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct CMTime {
    value: i64,
    timescale: i32,
    flags: u32,
    epoch: i64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct CMTimeRange {
    start: CMTime,
    duration: CMTime,
}

#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {
    static AVMediaTypeVideo: *const AnyObject;
}

#[link(name = "CoreMedia", kind = "framework")]
unsafe extern "C" {
    fn CMTimeMakeWithSeconds(seconds: f64, preferred_timescale: i32) -> CMTime;
    fn CMTimeGetSeconds(time: CMTime) -> f64;
    fn CMTimeRangeMake(start: CMTime, duration: CMTime) -> CMTimeRange;
    fn CMSampleBufferGetImageBuffer(sbuf: *const c_void) -> *mut c_void;
    fn CMSampleBufferGetPresentationTimeStamp(sbuf: *const c_void) -> CMTime;
}

#[link(name = "CoreVideo", kind = "framework")]
unsafe extern "C" {
    static kCVPixelBufferPixelFormatTypeKey: *const CFString;
    fn CVPixelBufferLockBaseAddress(pixel_buffer: *mut c_void, lock_flags: u64) -> i32;
    fn CVPixelBufferUnlockBaseAddress(pixel_buffer: *mut c_void, unlock_flags: u64) -> i32;
    fn CVPixelBufferGetWidth(pixel_buffer: *mut c_void) -> usize;
    fn CVPixelBufferGetHeight(pixel_buffer: *mut c_void) -> usize;
    fn CVPixelBufferGetBytesPerRow(pixel_buffer: *mut c_void) -> usize;
    fn CVPixelBufferGetBaseAddress(pixel_buffer: *mut c_void) -> *const u8;
}

pub struct AvFoundationDecoder {
    asset: Retained<AnyObject>,
    track: Retained<AnyObject>,
    reader: Option<Retained<AnyObject>>,
    output: Option<Retained<AnyObject>>,
    info: VideoInfo,
}

// SAFETY: AVURLAsset / AVAssetTrack / AVAssetReader are owned exclusively by the dedicated
// single video worker thread and never shared across threads concurrently.
unsafe impl Send for AvFoundationDecoder {}

impl AvFoundationDecoder {
    pub fn open(path: &Path) -> io::Result<Self> {
        let path_str = path
            .to_str()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "non-UTF8 video path"))?;
        let ns_path = NSString::from_str(path_str);
        let nsurl_cls =
            AnyClass::get(c"NSURL").ok_or_else(|| io::Error::other("NSURL class not found"))?;
        // SAFETY: Valid NSString argument passed to +[NSURL fileURLWithPath:].
        let url: Option<Retained<AnyObject>> =
            unsafe { msg_send![nsurl_cls, fileURLWithPath: &*ns_path] };
        let url = url.ok_or_else(|| io::Error::other("NSURL fileURLWithPath returned nil"))?;

        let asset_cls = AnyClass::get(c"AVURLAsset")
            .ok_or_else(|| io::Error::other("AVURLAsset class not found"))?;
        // SAFETY: Valid NSURL passed to +[AVURLAsset URLAssetWithURL:options:].
        let asset: Option<Retained<AnyObject>> = unsafe {
            msg_send![asset_cls, URLAssetWithURL: &*url, options: ptr::null::<AnyObject>()]
        };
        let asset = asset.ok_or_else(|| io::Error::other("failed to open AVURLAsset"))?;

        // SAFETY: `AVMediaTypeVideo` is an immutable framework constant NSString.
        let media_type = unsafe { AVMediaTypeVideo };
        // SAFETY: Queries video tracks on the opened AVURLAsset.
        let tracks: Retained<AnyObject> =
            unsafe { msg_send![&*asset, tracksWithMediaType: media_type] };
        let count: usize = unsafe { msg_send![&*tracks, count] };
        if count == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "no video track in asset",
            ));
        }
        // SAFETY: Index 0 is valid because `count > 0`.
        let track: Retained<AnyObject> = unsafe { msg_send![&*tracks, objectAtIndex: 0usize] };

        // SAFETY: Queries asset duration in CMTime and converts to milliseconds.
        let duration: CMTime = unsafe { msg_send![&*asset, duration] };
        let duration_secs = unsafe { CMTimeGetSeconds(duration) };
        let duration_ms = (duration_secs.is_finite() && duration_secs > 0.0)
            .then(|| (duration_secs * 1000.0).round() as u64);

        // SAFETY: Natural size of the video track in pixels (adjusted for preferredTransform below).
        let natural: objc2_core_foundation::CGSize = unsafe { msg_send![&*track, naturalSize] };
        let width = natural.width.round().max(1.0) as u32;
        let height = natural.height.round().max(1.0) as u32;

        let mut decoder = Self {
            asset,
            track,
            reader: None,
            output: None,
            info: VideoInfo {
                width,
                height,
                duration_ms,
                backend: "AVFoundation",
            },
        };
        decoder.start_reader_at(0)?;
        Ok(decoder)
    }

    fn start_reader_at(&mut self, target_ms: i64) -> io::Result<()> {
        if let Some(reader) = self.reader.take() {
            // SAFETY: Cancel any previous AVAssetReader before replacing it.
            let _: () = unsafe { msg_send![&*reader, cancelReading] };
        }
        self.output = None;

        let reader_cls = AnyClass::get(c"AVAssetReader")
            .ok_or_else(|| io::Error::other("AVAssetReader class not found"))?;
        let mut err_ptr: *mut AnyObject = ptr::null_mut();
        // SAFETY: Allocates and initializes AVAssetReader with our retained AVURLAsset.
        let reader_alloc: Retained<AnyObject> = unsafe { msg_send![reader_cls, alloc] };
        let reader: Option<Retained<AnyObject>> =
            unsafe { msg_send![reader_alloc, initWithAsset: &*self.asset, error: &mut err_ptr] };
        let reader =
            reader.ok_or_else(|| io::Error::other("AVAssetReader initWithAsset failed"))?;

        // SAFETY: Build output settings dictionary requesting 32-bit BGRA frames.
        let key = unsafe { &*(kCVPixelBufferPixelFormatTypeKey as *const NSString) };
        let fmt = NSNumber::new_u32(K_CV_PIXEL_FORMAT_TYPE_32_BGRA);
        let settings = NSDictionary::from_slices(&[key], &[&*fmt as &objc2::runtime::AnyObject]);

        let out_cls = AnyClass::get(c"AVAssetReaderTrackOutput")
            .ok_or_else(|| io::Error::other("AVAssetReaderTrackOutput class not found"))?;
        let out_alloc: Retained<AnyObject> = unsafe { msg_send![out_cls, alloc] };
        let output: Option<Retained<AnyObject>> = unsafe {
            msg_send![out_alloc, initWithTrack: &*self.track, outputSettings: &*settings]
        };
        let output = output
            .ok_or_else(|| io::Error::other("AVAssetReaderTrackOutput initWithTrack failed"))?;
        // SAFETY: Disable copy-data requirement for faster reading.
        let _: () = unsafe { msg_send![&*output, setAlwaysCopiesSampleData: false] };

        let start = unsafe { CMTimeMakeWithSeconds((target_ms.max(0) as f64) / 1000.0, 1000) };
        let positive_infinity = CMTime {
            value: 0,
            timescale: 0,
            flags: K_CM_TIME_FLAGS_VALID | K_CM_TIME_FLAGS_POSITIVE_INFINITY,
            epoch: 0,
        };
        let range = unsafe { CMTimeRangeMake(start, positive_infinity) };
        // SAFETY: Sets seek range and attaches output before starting reading.
        let _: () = unsafe { msg_send![&*reader, setTimeRange: range] };
        let _: () = unsafe { msg_send![&*reader, addOutput: &*output] };
        let started: bool = unsafe { msg_send![&*reader, startReading] };
        if !started {
            return Err(io::Error::other("AVAssetReader startReading failed"));
        }

        self.reader = Some(reader);
        self.output = Some(output);
        Ok(())
    }
}

impl Drop for AvFoundationDecoder {
    fn drop(&mut self) {
        if let Some(reader) = self.reader.take() {
            // SAFETY: Cancel active reader on drop.
            let _: () = unsafe { msg_send![&*reader, cancelReading] };
        }
    }
}

impl VideoDecoder for AvFoundationDecoder {
    fn info(&self) -> &VideoInfo {
        &self.info
    }

    fn seek(&mut self, target_ms: i64) -> io::Result<()> {
        self.start_reader_at(target_ms)
    }

    fn next_frame(&mut self) -> io::Result<Option<VideoFrame>> {
        let Some(output) = self.output.as_ref() else {
            return Ok(None);
        };
        // SAFETY: Returns a +1 retained CMSampleBufferRef or null at EOF.
        let sample: *const c_void = unsafe { msg_send![&**output, copyNextSampleBuffer] };
        if sample.is_null() {
            return Ok(None);
        }
        struct SampleGuard(*const c_void);
        impl Drop for SampleGuard {
            fn drop(&mut self) {
                if let Some(ptr) = NonNull::new(self.0 as *mut c_void) {
                    // SAFETY: Paired with +1 returned by copyNextSampleBuffer.
                    unsafe { CFRelease(ptr.cast()) };
                }
            }
        }
        let _guard = SampleGuard(sample);

        // SAFETY: Sample buffer is non-null and retained for this scope.
        let pts = unsafe { CMSampleBufferGetPresentationTimeStamp(sample) };
        let pts_secs = unsafe { CMTimeGetSeconds(pts) };
        let pts_ms = if pts_secs.is_finite() {
            (pts_secs * 1000.0).round().max(0.0) as i64
        } else {
            0
        };

        // SAFETY: Borrowed CVImageBufferRef valid for the lifetime of `sample`.
        let pixel_buffer = unsafe { CMSampleBufferGetImageBuffer(sample) };
        if pixel_buffer.is_null() {
            return Ok(None);
        }

        // SAFETY: Lock base address read-only (`kCVPixelBufferLock_ReadOnly = 1`).
        if unsafe { CVPixelBufferLockBaseAddress(pixel_buffer, 1) } != 0 {
            return Err(io::Error::other("CVPixelBufferLockBaseAddress failed"));
        }
        let width = unsafe { CVPixelBufferGetWidth(pixel_buffer) };
        let height = unsafe { CVPixelBufferGetHeight(pixel_buffer) };
        let bytes_per_row = unsafe { CVPixelBufferGetBytesPerRow(pixel_buffer) };
        let base = unsafe { CVPixelBufferGetBaseAddress(pixel_buffer) };

        let mut rgba = vec![0u8; width * height * 4];
        let row_bytes = width * 4;
        if !base.is_null() && bytes_per_row >= row_bytes {
            for y in 0..height {
                // SAFETY: `y * bytes_per_row + row_bytes` is within the locked pixel buffer.
                let src =
                    unsafe { std::slice::from_raw_parts(base.add(y * bytes_per_row), row_bytes) };
                let dst = &mut rgba[y * row_bytes..(y + 1) * row_bytes];
                for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
                    d[0] = s[2];
                    d[1] = s[1];
                    d[2] = s[0];
                    d[3] = 255;
                }
            }
        }
        // SAFETY: Paired with CVPixelBufferLockBaseAddress above.
        unsafe { CVPixelBufferUnlockBaseAddress(pixel_buffer, 1) };

        self.info.width = width as u32;
        self.info.height = height as u32;
        Ok(Some(VideoFrame {
            width: width as u32,
            height: height as u32,
            pts_ms,
            rgba,
        }))
    }
}
