use std::{
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Child, ChildStdout, Command, Stdio},
};

use serde::Deserialize;

use super::{VideoDecoder, VideoFrame, VideoInfo};

#[derive(Deserialize)]
struct ProbeOutput {
    #[serde(default)]
    streams: Vec<ProbeStream>,
    #[serde(default)]
    format: Option<ProbeFormat>,
}

#[derive(Deserialize)]
struct ProbeStream {
    #[serde(default)]
    width: u32,
    #[serde(default)]
    height: u32,
    #[serde(default)]
    avg_frame_rate: Option<String>,
    #[serde(default)]
    r_frame_rate: Option<String>,
    #[serde(default)]
    duration: Option<String>,
}

#[derive(Deserialize)]
struct ProbeFormat {
    #[serde(default)]
    duration: Option<String>,
}

pub struct FfmpegDecoder {
    path: PathBuf,
    info: VideoInfo,
    fps: f64,
    frame_bytes: usize,
    child: Option<Child>,
    stdout: Option<ChildStdout>,
    base_pts_ms: i64,
    frame_index: u64,
}

impl FfmpegDecoder {
    pub fn open(path: &Path) -> io::Result<Self> {
        let ffprobe = find_binary("ffprobe")?;
        let mut cmd = Command::new(ffprobe);
        hide_console(&mut cmd);
        let output = cmd
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=width,height,avg_frame_rate,r_frame_rate,duration:format=duration",
                "-of",
                "json",
            ])
            .arg(path)
            .output()?;
        if !output.status.success() {
            return Err(io::Error::other(format!(
                "ffprobe failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        let parsed: ProbeOutput = serde_json::from_slice(&output.stdout)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        let stream = parsed
            .streams
            .into_iter()
            .next()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "no video stream"))?;
        if stream.width == 0 || stream.height == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid video dimensions",
            ));
        }
        let fps = stream
            .avg_frame_rate
            .as_deref()
            .and_then(parse_rate)
            .or_else(|| stream.r_frame_rate.as_deref().and_then(parse_rate))
            .unwrap_or(30.0);
        let duration_ms = stream
            .duration
            .as_deref()
            .or_else(|| {
                parsed
                    .format
                    .as_ref()
                    .and_then(|format| format.duration.as_deref())
            })
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|s| s.is_finite() && *s > 0.0)
            .map(|s| (s * 1000.0).round() as u64);
        let frame_bytes = (stream.width as usize)
            .checked_mul(stream.height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "video frame too large"))?;
        let mut decoder = Self {
            path: path.to_path_buf(),
            info: VideoInfo {
                width: stream.width,
                height: stream.height,
                duration_ms,
                backend: "FFmpeg",
            },
            fps,
            frame_bytes,
            child: None,
            stdout: None,
            base_pts_ms: 0,
            frame_index: 0,
        };
        decoder.spawn_at(0)?;
        Ok(decoder)
    }

    fn spawn_at(&mut self, target_ms: i64) -> io::Result<()> {
        self.stop_child();
        let ffmpeg = find_binary("ffmpeg")?;
        let target_ms = target_ms.max(0);
        let mut cmd = Command::new(ffmpeg);
        hide_console(&mut cmd);
        let secs = format!("{:.3}", target_ms as f64 / 1000.0);
        let mut child = cmd
            .args(["-v", "error", "-ss", &secs, "-i"])
            .arg(&self.path)
            .args([
                "-an", "-sn", "-dn", "-f", "rawvideo", "-pix_fmt", "rgba", "-",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        self.stdout = child.stdout.take();
        self.child = Some(child);
        self.base_pts_ms = target_ms;
        self.frame_index = 0;
        Ok(())
    }

    fn stop_child(&mut self) {
        self.stdout = None;
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl VideoDecoder for FfmpegDecoder {
    fn info(&self) -> &VideoInfo {
        &self.info
    }

    fn seek(&mut self, target_ms: i64) -> io::Result<()> {
        self.spawn_at(target_ms)
    }

    fn next_frame(&mut self) -> io::Result<Option<VideoFrame>> {
        let Some(stdout) = self.stdout.as_mut() else {
            return Ok(None);
        };
        let mut rgba = vec![0u8; self.frame_bytes];
        let mut read = 0usize;
        while read < self.frame_bytes {
            match stdout.read(&mut rgba[read..]) {
                Ok(0) => {
                    self.stop_child();
                    return Ok(None);
                }
                Ok(n) => read += n,
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(err) => {
                    self.stop_child();
                    return Err(err);
                }
            }
        }
        let pts_ms =
            self.base_pts_ms + ((self.frame_index as f64 * 1000.0) / self.fps).round() as i64;
        self.frame_index += 1;
        Ok(Some(VideoFrame {
            width: self.info.width,
            height: self.info.height,
            pts_ms,
            rgba,
        }))
    }
}

impl Drop for FfmpegDecoder {
    fn drop(&mut self) {
        self.stop_child();
    }
}

fn find_binary(name: &str) -> io::Result<PathBuf> {
    let file = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    };
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        for candidate in [dir.join(&file), dir.join("Tool").join(&file)] {
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(&file);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        format!("{name} binary not found"),
    ))
}

fn parse_rate(raw: &str) -> Option<f64> {
    let (num, den) = raw.split_once('/')?;
    let num: f64 = num.trim().parse().ok()?;
    let den: f64 = den.trim().parse().ok()?;
    (den > 0.0 && num > 0.0).then_some(num / den)
}

fn hide_console(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}
