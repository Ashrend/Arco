use std::{
    ffi::{CStr, CString, c_char, c_int, c_uint, c_void},
    io,
    path::Path,
    ptr,
    sync::Arc,
};

use libloading::Library;

use super::{VideoDecoder, VideoFrame, VideoInfo};

const GST_STATE_NULL: c_int = 1;
const GST_STATE_PAUSED: c_int = 3;
const GST_STATE_PLAYING: c_int = 4;
const GST_FORMAT_TIME: c_int = 3;
const GST_SEEK_FLAG_FLUSH: c_int = 1;
const GST_SEEK_FLAG_KEY_UNIT: c_int = 1 << 2;
const GST_MAP_READ: c_int = 1;
const GST_CLOCK_TIME_NONE: u64 = u64::MAX;

#[repr(C)]
struct GstMapInfo {
    memory: *mut c_void,
    flags: c_int,
    data: *mut u8,
    size: usize,
    maxsize: usize,
    user_data: [*mut c_void; 4],
    _gst_reserved: [*mut c_void; 4],
}

#[repr(C)]
struct GError {
    domain: u32,
    code: c_int,
    message: *mut c_char,
}

struct GstApi {
    _gst: Library,
    _app: Library,
    _glib: Library,
    _gobject: Library,
    gst_init: unsafe extern "C" fn(*mut c_int, *mut *mut *mut c_char),
    gst_parse_launch: unsafe extern "C" fn(*const c_char, *mut *mut GError) -> *mut c_void,
    gst_bin_get_by_name: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    gst_element_set_state: unsafe extern "C" fn(*mut c_void, c_int) -> c_int,
    gst_element_get_state: unsafe extern "C" fn(*mut c_void, *mut c_int, *mut c_int, u64) -> c_int,
    gst_element_query_duration: unsafe extern "C" fn(*mut c_void, c_int, *mut i64) -> c_int,
    gst_element_seek_simple: unsafe extern "C" fn(*mut c_void, c_int, c_int, i64) -> c_int,
    gst_app_sink_pull_sample: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    gst_sample_get_buffer: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    gst_sample_get_caps: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    gst_caps_get_structure: unsafe extern "C" fn(*mut c_void, c_uint) -> *mut c_void,
    gst_structure_get_int: unsafe extern "C" fn(*mut c_void, *const c_char, *mut c_int) -> c_int,
    gst_structure_get_fraction:
        unsafe extern "C" fn(*mut c_void, *const c_char, *mut c_int, *mut c_int) -> c_int,
    gst_buffer_map: unsafe extern "C" fn(*mut c_void, *mut GstMapInfo, c_int) -> c_int,
    gst_buffer_unmap: unsafe extern "C" fn(*mut c_void, *mut GstMapInfo),
    gst_mini_object_unref: unsafe extern "C" fn(*mut c_void),
    gst_object_unref: unsafe extern "C" fn(*mut c_void),
    g_error_free: unsafe extern "C" fn(*mut GError),
}

impl GstApi {
    fn load() -> io::Result<Arc<Self>> {
        // SAFETY: Loading standard system GStreamer shared libraries at runtime.
        unsafe {
            let gst = Library::new("libgstreamer-1.0.so.0")
                .map_err(|e| io::Error::new(io::ErrorKind::NotFound, e))?;
            let app = Library::new("libgstapp-1.0.so.0")
                .map_err(|e| io::Error::new(io::ErrorKind::NotFound, e))?;
            let glib = Library::new("libglib-2.0.so.0")
                .map_err(|e| io::Error::new(io::ErrorKind::NotFound, e))?;
            let gobject = Library::new("libgobject-2.0.so.0")
                .map_err(|e| io::Error::new(io::ErrorKind::NotFound, e))?;

            macro_rules! sym {
                ($lib:expr, $name:literal) => {
                    *$lib
                        .get($name)
                        .map_err(|e| io::Error::new(io::ErrorKind::NotFound, e))?
                };
            }

            let api = Self {
                gst_init: sym!(gst, b"gst_init\0"),
                gst_parse_launch: sym!(gst, b"gst_parse_launch\0"),
                gst_bin_get_by_name: sym!(gst, b"gst_bin_get_by_name\0"),
                gst_element_set_state: sym!(gst, b"gst_element_set_state\0"),
                gst_element_get_state: sym!(gst, b"gst_element_get_state\0"),
                gst_element_query_duration: sym!(gst, b"gst_element_query_duration\0"),
                gst_element_seek_simple: sym!(gst, b"gst_element_seek_simple\0"),
                gst_app_sink_pull_sample: sym!(app, b"gst_app_sink_pull_sample\0"),
                gst_sample_get_buffer: sym!(gst, b"gst_sample_get_buffer\0"),
                gst_sample_get_caps: sym!(gst, b"gst_sample_get_caps\0"),
                gst_caps_get_structure: sym!(gst, b"gst_caps_get_structure\0"),
                gst_structure_get_int: sym!(gst, b"gst_structure_get_int\0"),
                gst_structure_get_fraction: sym!(gst, b"gst_structure_get_fraction\0"),
                gst_buffer_map: sym!(gst, b"gst_buffer_map\0"),
                gst_buffer_unmap: sym!(gst, b"gst_buffer_unmap\0"),
                gst_mini_object_unref: sym!(gst, b"gst_mini_object_unref\0"),
                gst_object_unref: sym!(gst, b"gst_object_unref\0"),
                g_error_free: sym!(glib, b"g_error_free\0"),
                _gst: gst,
                _app: app,
                _glib: glib,
                _gobject: gobject,
            };
            (api.gst_init)(ptr::null_mut(), ptr::null_mut());
            let _ = &api._gobject;
            Ok(Arc::new(api))
        }
    }
}

pub struct GStreamerDecoder {
    api: Arc<GstApi>,
    pipeline: *mut c_void,
    sink: *mut c_void,
    info: VideoInfo,
    fps: f64,
    base_pts_ms: i64,
    frame_index: u64,
    pending_first: Option<VideoFrame>,
}

// SAFETY: GStreamer pipeline and appsink pointers are owned by a single video worker thread.
unsafe impl Send for GStreamerDecoder {}

impl GStreamerDecoder {
    pub fn open(path: &Path) -> io::Result<Self> {
        let api = GstApi::load()?;
        let escaped = path.to_string_lossy().replace('"', "\\\"");
        let desc = CString::new(format!(
            "filesrc location=\"{escaped}\" ! decodebin ! videoconvert ! video/x-raw,format=RGBA ! appsink name=sink sync=false max-buffers=2 drop=false"
        ))
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid path"))?;

        let mut err: *mut GError = ptr::null_mut();
        // SAFETY: `desc` is a valid NUL-terminated GStreamer pipeline description.
        let pipeline = unsafe { (api.gst_parse_launch)(desc.as_ptr(), &mut err) };
        if !err.is_null() {
            // SAFETY: `err` is populated by gst_parse_launch and freed with g_error_free.
            let msg = unsafe { CStr::from_ptr((*err).message) }
                .to_string_lossy()
                .into_owned();
            unsafe { (api.g_error_free)(err) };
            if !pipeline.is_null() {
                unsafe { (api.gst_object_unref)(pipeline) };
            }
            return Err(io::Error::other(format!("GStreamer: {msg}")));
        }
        if pipeline.is_null() {
            return Err(io::Error::other("GStreamer pipeline creation failed"));
        }

        // SAFETY: `sink` is named inside the pipeline above.
        let sink = unsafe { (api.gst_bin_get_by_name)(pipeline, c"sink".as_ptr()) };
        if sink.is_null() {
            unsafe { (api.gst_object_unref)(pipeline) };
            return Err(io::Error::other("GStreamer appsink missing"));
        }

        // SAFETY: Transition pipeline to PLAYING and wait up to 5 s for preroll.
        unsafe {
            (api.gst_element_set_state)(pipeline, GST_STATE_PLAYING);
            let mut state = 0;
            (api.gst_element_get_state)(pipeline, &mut state, ptr::null_mut(), 5_000_000_000);
        }

        let mut decoder = Self {
            api,
            pipeline,
            sink,
            info: VideoInfo {
                width: 0,
                height: 0,
                duration_ms: None,
                backend: "GStreamer",
            },
            fps: 30.0,
            base_pts_ms: 0,
            frame_index: 0,
            pending_first: None,
        };
        decoder.pending_first = decoder.pull_sample()?;
        let mut duration_ns = 0i64;
        // SAFETY: Query duration after pipeline preroll.
        if unsafe {
            (decoder.api.gst_element_query_duration)(
                decoder.pipeline,
                GST_FORMAT_TIME,
                &mut duration_ns,
            )
        } != 0
            && duration_ns > 0
        {
            decoder.info.duration_ms = Some((duration_ns / 1_000_000) as u64);
        }
        if decoder.info.width == 0 || decoder.info.height == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "could not decode video dimensions via GStreamer",
            ));
        }
        Ok(decoder)
    }

    fn pull_sample(&mut self) -> io::Result<Option<VideoFrame>> {
        // SAFETY: `gst_app_sink_pull_sample` returns an owned GstSample or null on EOS.
        let sample = unsafe { (self.api.gst_app_sink_pull_sample)(self.sink) };
        if sample.is_null() {
            return Ok(None);
        }
        struct SampleGuard<'a>(&'a GstApi, *mut c_void);
        impl Drop for SampleGuard<'_> {
            fn drop(&mut self) {
                unsafe { (self.0.gst_mini_object_unref)(self.1) };
            }
        }
        let _guard = SampleGuard(&self.api, sample);

        // SAFETY: Borrowed buffer and caps owned by `sample`.
        let buffer = unsafe { (self.api.gst_sample_get_buffer)(sample) };
        let caps = unsafe { (self.api.gst_sample_get_caps)(sample) };
        if buffer.is_null() || caps.is_null() {
            return Ok(None);
        }

        let structure = unsafe { (self.api.gst_caps_get_structure)(caps, 0) };
        if structure.is_null() {
            return Ok(None);
        }
        let mut width = 0;
        let mut height = 0;
        let mut fps_num = 0;
        let mut fps_den = 1;
        unsafe {
            (self.api.gst_structure_get_int)(structure, c"width".as_ptr(), &mut width);
            (self.api.gst_structure_get_int)(structure, c"height".as_ptr(), &mut height);
            if (self.api.gst_structure_get_fraction)(
                structure,
                c"framerate".as_ptr(),
                &mut fps_num,
                &mut fps_den,
            ) != 0
                && fps_num > 0
                && fps_den > 0
            {
                self.fps = f64::from(fps_num) / f64::from(fps_den);
            }
        }
        if width <= 0 || height <= 0 {
            return Ok(None);
        }
        self.info.width = width as u32;
        self.info.height = height as u32;

        let mut map = std::mem::MaybeUninit::<GstMapInfo>::zeroed();
        // SAFETY: Map GstBuffer for read access and unmap immediately after copying.
        if unsafe { (self.api.gst_buffer_map)(buffer, map.as_mut_ptr(), GST_MAP_READ) } == 0 {
            return Err(io::Error::other("gst_buffer_map failed"));
        }
        let mut map = unsafe { map.assume_init() };
        let expected = width as usize * height as usize * 4;
        let rgba = if map.size >= expected && !map.data.is_null() {
            // SAFETY: `map.data` is valid for `map.size >= expected` bytes while mapped.
            unsafe { std::slice::from_raw_parts(map.data, expected) }.to_vec()
        } else {
            unsafe { (self.api.gst_buffer_unmap)(buffer, &mut map) };
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "GStreamer frame buffer size mismatch",
            ));
        };
        unsafe { (self.api.gst_buffer_unmap)(buffer, &mut map) };

        let pts_ms =
            self.base_pts_ms + ((self.frame_index as f64 * 1000.0) / self.fps).round() as i64;
        self.frame_index += 1;
        let _ = (GST_STATE_PAUSED, GST_CLOCK_TIME_NONE);
        Ok(Some(VideoFrame {
            width: width as u32,
            height: height as u32,
            pts_ms,
            rgba,
        }))
    }
}

impl VideoDecoder for GStreamerDecoder {
    fn info(&self) -> &VideoInfo {
        &self.info
    }

    fn seek(&mut self, target_ms: i64) -> io::Result<()> {
        self.pending_first = None;
        let target_ms = target_ms.max(0);
        let ns = target_ms.saturating_mul(1_000_000);
        // SAFETY: Flushing key-unit seek in nanoseconds.
        let ok = unsafe {
            (self.api.gst_element_seek_simple)(
                self.pipeline,
                GST_FORMAT_TIME,
                GST_SEEK_FLAG_FLUSH | GST_SEEK_FLAG_KEY_UNIT,
                ns,
            )
        };
        if ok == 0 {
            Err(io::Error::other("GStreamer seek failed"))
        } else {
            self.base_pts_ms = target_ms;
            self.frame_index = 0;
            Ok(())
        }
    }

    fn next_frame(&mut self) -> io::Result<Option<VideoFrame>> {
        if let Some(frame) = self.pending_first.take() {
            return Ok(Some(frame));
        }
        self.pull_sample()
    }
}

impl Drop for GStreamerDecoder {
    fn drop(&mut self) {
        // SAFETY: Stop pipeline and release GStreamer references in reverse order.
        unsafe {
            (self.api.gst_element_set_state)(self.pipeline, GST_STATE_NULL);
            (self.api.gst_object_unref)(self.sink);
            (self.api.gst_object_unref)(self.pipeline);
        }
    }
}
