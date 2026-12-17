use std::{
    ffi::OsStr,
    io,
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr,
    sync::atomic::{AtomicBool, Ordering},
};

use windows::{
    Win32::{
        Foundation::{E_NOINTERFACE, RPC_E_CHANGED_MODE, S_FALSE, S_OK},
        Media::MediaFoundation::{
            IMF2DBuffer, IMFAttributes, IMFMediaBuffer, IMFSourceReader, MF_MT_DEFAULT_STRIDE,
            MF_MT_FRAME_SIZE, MF_PD_DURATION, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING,
            MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READER_MEDIASOURCE,
            MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED, MF_SOURCE_READERF_ENDOFSTREAM,
            MF_SOURCE_READERF_ERROR, MFCreateAttributes, MFCreateMediaType,
            MFCreateSourceReaderFromURL, MFSTARTUP_NOSOCKET, MFShutdown, MFStartup,
            MFVideoFormat_RGB32,
        },
        System::{
            Com::{
                COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize,
                StructuredStorage::{
                    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
                },
            },
            Variant::{VT_I8, VT_UI8},
        },
    },
    core::{GUID, Interface, PCWSTR},
};

use super::{VideoDecoder, VideoFrame, VideoInfo};

const MF_MT_MAJOR_TYPE: GUID = GUID::from_u128(0x48eba18e_f8c9_4687_bf11_0a74c9f96a8f);
const MF_MT_SUBTYPE: GUID = GUID::from_u128(0xf7e34c9a_42e8_4714_b74b_cb29d72c35e5);
const MF_MEDIA_TYPE_VIDEO: GUID = GUID::from_u128(0x73646976_0000_0010_8000_00aa00389b71);
const MF_VERSION: u32 = 0x0002_0070;

struct ComGuard {
    uninit: bool,
}

impl ComGuard {
    fn enter() -> io::Result<Self> {
        // SAFETY: Called once per decoder instance on the dedicated video worker thread.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr == S_OK || hr == S_FALSE {
            Ok(Self { uninit: true })
        } else if hr == RPC_E_CHANGED_MODE {
            Ok(Self { uninit: false })
        } else {
            Err(io::Error::other(format!("CoInitializeEx failed: {hr:?}")))
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.uninit {
            // SAFETY: Paired with a successful CoInitializeEx on this thread.
            unsafe { CoUninitialize() };
        }
    }
}

struct MfGuard {
    active: AtomicBool,
}

impl MfGuard {
    fn enter() -> io::Result<Self> {
        // SAFETY: Balanced with MFShutdown in Drop.
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET) }.map_err(mf_error)?;
        Ok(Self {
            active: AtomicBool::new(true),
        })
    }
}

impl Drop for MfGuard {
    fn drop(&mut self) {
        if self.active.swap(false, Ordering::Relaxed) {
            // SAFETY: Paired with a successful MFStartup call.
            let _ = unsafe { MFShutdown() };
        }
    }
}

pub struct WindowsMediaDecoder {
    _com: ComGuard,
    _mf: MfGuard,
    reader: IMFSourceReader,
    info: VideoInfo,
    stride: i32,
}

// SAFETY: WindowsMediaDecoder initializes COM in COINIT_MULTITHREADED mode and is owned
// exclusively by the dedicated video decoder worker thread.
unsafe impl Send for WindowsMediaDecoder {}

impl WindowsMediaDecoder {
    pub fn open(path: &Path) -> io::Result<Self> {
        let com = ComGuard::enter()?;
        let mf = MfGuard::enter()?;

        let mut attrs: Option<IMFAttributes> = None;
        // SAFETY: Valid output pointer for attribute store creation.
        unsafe { MFCreateAttributes(&mut attrs, 1) }.map_err(mf_error)?;
        let attrs = attrs.ok_or_else(|| io::Error::other("MFCreateAttributes returned null"))?;
        // SAFETY: Enable video color-space conversion to RGB32 in IMFSourceReader.
        unsafe { attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1) }
            .map_err(mf_error)?;

        let wide: Vec<u16> = OsStr::new(path)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: `wide` is NUL-terminated and outlives the synchronous call.
        let reader = unsafe { MFCreateSourceReaderFromURL(PCWSTR(wide.as_ptr()), &attrs) }
            .map_err(mf_error)?;

        // SAFETY: Configure output of the first video stream to 32-bit RGB (BGRX).
        let output_type = unsafe { MFCreateMediaType() }.map_err(mf_error)?;
        // SAFETY: Standard Media Foundation video type GUIDs.
        unsafe { output_type.SetGUID(&MF_MT_MAJOR_TYPE, &MF_MEDIA_TYPE_VIDEO) }
            .map_err(mf_error)?;
        // SAFETY: Request RGB32 output so MF handles YUV->RGB conversion.
        unsafe { output_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32) }.map_err(mf_error)?;
        // SAFETY: Select first video stream and apply RGB32 output media type.
        unsafe { reader.SetStreamSelection(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, true) }
            .map_err(mf_error)?;
        // SAFETY: Apply RGB32 media type to the first video stream.
        unsafe {
            reader.SetCurrentMediaType(
                MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                None,
                &output_type,
            )
        }
        .map_err(mf_error)?;

        let (width, height, stride) = read_format(&reader)?;
        let duration_ms = read_duration_ms(&reader);

        Ok(Self {
            _com: com,
            _mf: mf,
            reader,
            info: VideoInfo {
                width,
                height,
                duration_ms,
                backend: "Media Foundation",
            },
            stride,
        })
    }
}

impl VideoDecoder for WindowsMediaDecoder {
    fn info(&self) -> &VideoInfo {
        &self.info
    }

    fn seek(&mut self, target_ms: i64) -> io::Result<()> {
        let ticks = target_ms.max(0).saturating_mul(10_000);
        let pos = PROPVARIANT {
            Anonymous: PROPVARIANT_0 {
                Anonymous: std::mem::ManuallyDrop::new(PROPVARIANT_0_0 {
                    vt: VT_I8,
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: PROPVARIANT_0_0_0 { hVal: ticks },
                }),
            },
        };
        // SAFETY: `GUID_NULL` (all zeros) denotes 100-ns time format; `pos` is a valid VT_I8 PROPVARIANT.
        unsafe { self.reader.SetCurrentPosition(&GUID::zeroed(), &pos) }.map_err(mf_error)
    }

    fn next_frame(&mut self) -> io::Result<Option<VideoFrame>> {
        loop {
            let mut flags = 0u32;
            let mut timestamp_100ns = 0i64;
            let mut sample = None;
            // SAFETY: Valid output pointers for synchronous ReadSample on first video stream.
            unsafe {
                self.reader.ReadSample(
                    MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                    0,
                    None,
                    Some(&mut flags),
                    Some(&mut timestamp_100ns),
                    Some(&mut sample),
                )
            }
            .map_err(mf_error)?;

            if (flags & MF_SOURCE_READERF_ERROR.0 as u32) != 0 {
                return Err(io::Error::other("Media Foundation stream read error"));
            }
            if (flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32) != 0 {
                let (w, h, stride) = read_format(&self.reader)?;
                self.info.width = w;
                self.info.height = h;
                self.stride = stride;
            }
            if (flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                return Ok(None);
            }
            let Some(sample) = sample else {
                continue;
            };

            // SAFETY: Convert potentially multi-buffer sample into one contiguous buffer.
            let buffer: IMFMediaBuffer =
                unsafe { sample.ConvertToContiguousBuffer() }.map_err(mf_error)?;
            let rgba = copy_rgb32_to_rgba(&buffer, self.info.width, self.info.height, self.stride)?;
            let pts_ms = (timestamp_100ns / 10_000).max(0);
            return Ok(Some(VideoFrame {
                width: self.info.width,
                height: self.info.height,
                pts_ms,
                rgba,
            }));
        }
    }
}

fn read_format(reader: &IMFSourceReader) -> io::Result<(u32, u32, i32)> {
    // SAFETY: Query the active media type after RGB32 negotiation.
    let media_type =
        unsafe { reader.GetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32) }
            .map_err(mf_error)?;
    // SAFETY: `MF_MT_FRAME_SIZE` packs width in high 32 bits and height in low 32 bits.
    let packed = unsafe { media_type.GetUINT64(&MF_MT_FRAME_SIZE) }.map_err(mf_error)?;
    let width = (packed >> 32) as u32;
    let height = packed as u32;
    if width == 0 || height == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid video frame size",
        ));
    }
    // SAFETY: `MF_MT_DEFAULT_STRIDE` may be absent; default tightly packed 4-byte RGB32 stride.
    let stride = unsafe { media_type.GetUINT32(&MF_MT_DEFAULT_STRIDE) }
        .map(|s| s as i32)
        .unwrap_or((width * 4) as i32);
    Ok((width, height, stride))
}

fn read_duration_ms(reader: &IMFSourceReader) -> Option<u64> {
    // SAFETY: Query presentation duration in 100-ns units from the media source.
    let prop = unsafe {
        reader.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
    }
    .ok()?;
    // SAFETY: Inspect `vt` and `uhVal` only when `vt == VT_UI8`.
    let raw = unsafe {
        let inner = &*prop.Anonymous.Anonymous;
        (inner.vt == VT_UI8).then_some(inner.Anonymous.uhVal)
    }?;
    Some(raw / 10_000)
}

fn copy_rgb32_to_rgba(
    buffer: &IMFMediaBuffer,
    width: u32,
    height: u32,
    default_stride: i32,
) -> io::Result<Vec<u8>> {
    let width_usize = width as usize;
    let height_usize = height as usize;
    let mut rgba = vec![0u8; width_usize * height_usize * 4];

    match buffer.cast::<IMF2DBuffer>() {
        Ok(buf2d) => {
            let mut scanline0 = ptr::null_mut();
            let mut pitch = 0i32;
            // SAFETY: Locks 2D buffer for read and always unlocks before returning.
            unsafe { buf2d.Lock2D(&mut scanline0, &mut pitch) }.map_err(mf_error)?;
            let row_bytes = width_usize * 4;
            for y in 0..height_usize {
                // SAFETY: `scanline0` points to row 0 and each subsequent row is `pitch` bytes away.
                let src = unsafe {
                    std::slice::from_raw_parts(
                        scanline0.offset(y as isize * pitch as isize),
                        row_bytes,
                    )
                };
                bgrx_row_to_rgba(src, &mut rgba[y * row_bytes..(y + 1) * row_bytes]);
            }
            // SAFETY: Paired with Lock2D above.
            let _ = unsafe { buf2d.Unlock2D() };
            Ok(rgba)
        }
        Err(err) if err.code() == E_NOINTERFACE || err.code() != S_OK => {
            let mut data = ptr::null_mut();
            let mut current_len = 0u32;
            // SAFETY: Locks linear media buffer for read and always unlocks before returning.
            unsafe { buffer.Lock(&mut data, None, Some(&mut current_len)) }.map_err(mf_error)?;
            let stride = if default_stride == 0 {
                (width_usize * 4) as isize
            } else {
                default_stride as isize
            };
            let abs_stride = stride.unsigned_abs();
            let row_bytes = width_usize * 4;
            let needed = abs_stride * height_usize;
            if (current_len as usize) < needed || abs_stride < row_bytes {
                // SAFETY: Paired with Lock above.
                let _ = unsafe { buffer.Unlock() };
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Media Foundation buffer smaller than frame dimensions",
                ));
            }
            // SAFETY: `current_len` >= `needed`, so the slice is in bounds for reading.
            let bytes = unsafe { std::slice::from_raw_parts(data, current_len as usize) };
            for y in 0..height_usize {
                let src_y = if stride < 0 { height_usize - 1 - y } else { y };
                let src_start = src_y * abs_stride;
                let src = &bytes[src_start..src_start + row_bytes];
                bgrx_row_to_rgba(src, &mut rgba[y * row_bytes..(y + 1) * row_bytes]);
            }
            // SAFETY: Paired with Lock above.
            let _ = unsafe { buffer.Unlock() };
            Ok(rgba)
        }
        Err(err) => Err(mf_error(err)),
    }
}

fn bgrx_row_to_rgba(src: &[u8], dst: &mut [u8]) {
    for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
        d[0] = s[2];
        d[1] = s[1];
        d[2] = s[0];
        d[3] = 255;
    }
}

fn mf_error(err: windows::core::Error) -> io::Error {
    io::Error::other(format!("Media Foundation: {err}"))
}
