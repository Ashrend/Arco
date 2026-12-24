//! Only the small versioned interface in packaging/media/arco_video.c crosses
//! this boundary. All FFmpeg objects and the library live on the video worker.
use std::{
    ffi::{c_char, c_void},
    io,
    path::{Path, PathBuf},
    ptr,
    sync::Arc,
};

use libloading::Library;

use super::{FrameLayout, VideoFrame, VideoInfo};

#[repr(C)]
#[derive(Default)]
struct FrameInfo {
    pts_us: i64,
    duration_us: i64,
    width: i32,
    height: i32,
    chroma_width: i32,
    chroma_height: i32,
    matrix: i32,
    full: i32,
    quarter_turns: i32,
    chroma_location: i32,
    aspect: f32,
}

impl FrameInfo {
    fn layout(&self) -> FrameLayout {
        FrameLayout {
            size: [self.width as u32, self.height as u32],
            chroma: [self.chroma_width as u32, self.chroma_height as u32],
            matrix: self.matrix,
            full: self.full != 0,
            turns: self.quarter_turns,
            chroma_location: self.chroma_location,
        }
    }
}

type Handle = *mut c_void;
type Open = unsafe extern "C" fn(*const c_void, *mut Handle, *mut FrameInfo, usize) -> i32;
type Close = unsafe extern "C" fn(Handle);
type Seek = unsafe extern "C" fn(Handle, i64) -> i32;
type Keyframe = unsafe extern "C" fn(Handle, i64) -> i64;
type Step = unsafe extern "C" fn(Handle, *mut FrameInfo) -> i32;
type CopyFrame = unsafe extern "C" fn(Handle, *mut u8, usize) -> i32;
type Sample = unsafe extern "C" fn(Handle, *mut u8, usize, i32) -> i32;
type Error = unsafe extern "C" fn(i32, *mut c_char, usize);

pub(super) struct Decoder {
    handle: Handle,
    close: Close,
    seek: Seek,
    keyframe: Keyframe,
    step: Step,
    copy: CopyFrame,
    sample: Sample,
    copy_held: CopyFrame,
    held: Option<FrameInfo>,
    error: Error,
    _library: Library,
    pub info: VideoInfo,
    // One tightly packed copy from decoder planes. Reuse only slots which the
    // presentation thread and the lookahead queue have both released.
    buffers: Vec<Arc<Vec<u8>>>,
}

fn library_path() -> io::Result<PathBuf> {
    #[cfg(windows)]
    let name = "arco_video.dll";
    #[cfg(target_os = "linux")]
    let name = "libarco_video.so";
    #[cfg(target_os = "macos")]
    let name = "libarco_video.dylib";
    let exe = std::env::current_exe()?;
    let dir = exe
        .parent()
        .ok_or_else(|| io::Error::other("Missing executable directory"))?;
    #[cfg(target_os = "macos")]
    if dir.ends_with("Contents/MacOS") {
        return Ok(dir.parent().unwrap().join("Frameworks").join(name));
    }
    let shipped = dir.join("Arco_Data/media").join(name);
    if shipped.is_file() || dir.join("Arco_Data").exists() {
        return Ok(shipped);
    }
    // A local cargo run/test uses target/media. Never load code from an
    // opened project, the user's skin directory, PATH or ARCO_DATA_DIR.
    let profile = if dir.ends_with("deps") {
        dir.parent().unwrap_or(dir)
    } else {
        dir
    };
    if matches!(
        profile.file_name().and_then(|s| s.to_str()),
        Some("debug" | "release")
    ) && let Some(target) = profile.parent().filter(|p| p.ends_with("target"))
    {
        return Ok(target.join("media").join(name));
    }
    Ok(shipped)
}

fn check(code: i32, error: Error) -> io::Result<i32> {
    if code >= 0 {
        return Ok(code);
    }
    let mut msg = [0u8; 192];
    // SAFETY: the loaded function writes at most msg.len() bytes synchronously.
    unsafe { error(code, msg.as_mut_ptr().cast(), msg.len()) };
    let len = msg.iter().position(|b| *b == 0).unwrap_or(msg.len());
    Err(io::Error::other(format!(
        "FFmpeg ({code}): {}",
        String::from_utf8_lossy(&msg[..len])
    )))
}

impl Decoder {
    pub fn open(path: &Path) -> io::Result<Self> {
        if !path.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                path.display().to_string(),
            ));
        }
        let file = library_path()?;
        // SAFETY: resolve only our private versioned ABI from the application
        // directory. The Library field outlives every call, including Drop.
        let lib = unsafe { Library::new(&file) }
            .map_err(|e| io::Error::other(format!("{}: {e}", file.display())))?;
        // SAFETY: declarations mirror the exported C signatures. Resolve all
        // symbols before allocating an owned decoder, so errors cannot leak it.
        let (open, close, seek, step, copy, sample, copy_held, error) = unsafe {
            (
                *lib.get::<Open>(b"arco_video_open_v1\0")
                    .map_err(io::Error::other)?,
                *lib.get::<Close>(b"arco_video_close\0")
                    .map_err(io::Error::other)?,
                *lib.get::<Seek>(b"arco_video_seek\0")
                    .map_err(io::Error::other)?,
                *lib.get::<Step>(b"arco_video_step\0")
                    .map_err(io::Error::other)?,
                *lib.get::<CopyFrame>(b"arco_video_copy\0")
                    .map_err(io::Error::other)?,
                *lib.get::<Sample>(b"arco_video_sample\0")
                    .map_err(io::Error::other)?,
                *lib.get::<CopyFrame>(b"arco_video_copy_held\0")
                    .map_err(io::Error::other)?,
                *lib.get::<Error>(b"arco_video_error\0")
                    .map_err(io::Error::other)?,
            )
        };
        // SAFETY: never retain an AVIndexEntry pointer across demuxer calls.
        let keyframe = unsafe {
            *lib.get::<Keyframe>(b"arco_video_keyframe\0")
                .map_err(io::Error::other)?
        };
        #[cfg(windows)]
        let native = {
            use std::os::windows::ffi::OsStrExt;
            path.as_os_str()
                .encode_wide()
                .chain([0])
                .collect::<Vec<_>>()
        };
        #[cfg(unix)]
        let native = {
            use std::os::unix::ffi::OsStrExt;
            std::ffi::CString::new(path.as_os_str().as_bytes())?.into_bytes_with_nul()
        };
        let mut handle = ptr::null_mut();
        let mut meta = FrameInfo::default();
        // SAFETY: native is a NUL-terminated native string. Both outputs are
        // writable and the C function checks the ABI size before filling them.
        check(
            unsafe {
                open(
                    native.as_ptr().cast(),
                    &mut handle,
                    &mut meta,
                    size_of::<FrameInfo>(),
                )
            },
            error,
        )?;
        let info = VideoInfo {
            width: meta.width as u32,
            height: meta.height as u32,
            duration_ms: (meta.duration_us > 0).then(|| (meta.duration_us as u64).div_ceil(1000)),
            backend: "Arco · FFmpeg",
        };
        Ok(Self {
            handle,
            close,
            seek,
            keyframe,
            step,
            copy,
            sample,
            copy_held,
            held: None,
            error,
            _library: lib,
            info,
            buffers: Vec::new(),
        })
    }

    pub fn seek(&mut self, target_us: i64) -> io::Result<()> {
        self.held = None;
        // SAFETY: this worker exclusively owns the live decoder.
        check(unsafe { (self.seek)(self.handle, target_us) }, self.error).map(|_| ())
    }

    pub fn keyframe(&self, target_us: i64) -> Option<i64> {
        // SAFETY: this is a live worker-local handle, and the hint is copied.
        let t = unsafe { (self.keyframe)(self.handle, target_us) };
        (t != i64::MIN).then_some(t)
    }

    pub fn next_frame(&mut self, cancelled: &impl Fn() -> bool) -> io::Result<Option<VideoFrame>> {
        self.read_toward(None, cancelled)
    }

    // Only sample frames at or before the requested PTS. The first later
    // frame stays full size for ordinary playback and exact VFR lookahead.
    pub fn read_toward(
        &mut self,
        target: Option<i64>,
        cancelled: &impl Fn() -> bool,
    ) -> io::Result<Option<VideoFrame>> {
        let mut frame = FrameInfo::default();
        loop {
            if cancelled() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            // SAFETY: the handle is live and frame is writable for this call.
            match check(unsafe { (self.step)(self.handle, &mut frame) }, self.error)? {
                0 => return Ok(None),
                1 => break,
                2 => continue,
                _ => return Err(io::Error::other("Invalid media library response")),
            }
        }
        if target.is_some_and(|t| frame.pts_us <= t) {
            let layout = frame.layout();
            if layout.byte_len().is_none() || !frame.aspect.is_finite() || frame.aspect <= 0.0 {
                return Err(io::Error::other("Invalid video dimensions"));
            }
            let (reduced, stride) = super::scrub::dimensions(layout);
            let bytes = reduced
                .byte_len()
                .ok_or_else(|| io::Error::other("Invalid preview dimensions"))?;
            let mut pixels = vec![0; bytes];
            // SAFETY: step() just returned this planar frame. sample() checks
            // output capacity and moves the decoder's reference to its held slot.
            let bytes = check(
                unsafe {
                    (self.sample)(
                        self.handle,
                        pixels.as_mut_ptr(),
                        pixels.len(),
                        stride as i32,
                    )
                },
                self.error,
            )?;
            if bytes as usize != pixels.len() {
                return Err(io::Error::other("Invalid preview planes"));
            }
            let preview = VideoFrame {
                layout: reduced,
                pts_us: frame.pts_us,
                duration_us: frame.duration_us,
                aspect: frame.aspect,
                pixels: Arc::new(pixels),
                preview: true,
            };
            self.held = Some(frame);
            return Ok(Some(preview));
        }
        self.unpack(frame, self.copy).map(Some)
    }

    pub fn restore(&mut self, frame: &mut VideoFrame) -> io::Result<()> {
        let meta = self
            .held
            .take()
            .filter(|held| held.pts_us == frame.pts_us)
            .ok_or_else(|| io::Error::other("Missing retained video frame"))?;
        *frame = self.unpack(meta, self.copy_held)?;
        Ok(())
    }

    fn unpack(&mut self, frame: FrameInfo, copy: CopyFrame) -> io::Result<VideoFrame> {
        let layout = frame.layout();
        let len = layout
            .byte_len()
            .ok_or_else(|| io::Error::other("Invalid video dimensions"))?;
        if !frame.aspect.is_finite() || frame.aspect <= 0.0 {
            return Err(io::Error::other("Invalid video aspect ratio"));
        }
        // Discard idle buffers from previous resolutions. At steady state
        // retain at most the UI frame, current frame and two future frames.
        self.buffers
            .retain(|slot| slot.len() == len || Arc::strong_count(slot) > 1);
        let index = if let Some(i) = self
            .buffers
            .iter()
            .position(|slot| Arc::strong_count(slot) == 1)
        {
            i
        } else {
            let used: usize = self.buffers.iter().map(|slot| slot.len()).sum();
            if self.buffers.len() >= 4 || used + len > super::BUFFER_BUDGET {
                return Err(io::Error::other("Video frame memory limit exceeded"));
            }
            self.buffers.push(Arc::new(Vec::new()));
            self.buffers.len() - 1
        };
        let buffer = &mut self.buffers[index];
        let data = Arc::get_mut(buffer).expect("exclusive pool buffer");
        data.resize(len, 0);
        // SAFETY: the decoder still holds this frame. The bounded copy skips
        // padding and the output length must match all three initialized planes.
        let bytes = check(
            unsafe { copy(self.handle, data.as_mut_ptr(), len) },
            self.error,
        )?;
        if bytes as usize != len {
            return Err(io::Error::other("Invalid video plane lengths"));
        }
        Ok(VideoFrame {
            layout,
            pts_us: frame.pts_us,
            duration_us: frame.duration_us,
            aspect: frame.aspect,
            pixels: Arc::clone(buffer),
            preview: false,
        })
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: unique handle returned by a successful open, closed once
        // before the library is unloaded. Published frames own Rust memory.
        unsafe { (self.close)(self.handle) };
    }
}
