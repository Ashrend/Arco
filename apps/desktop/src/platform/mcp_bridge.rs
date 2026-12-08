use arco_presentation::ui::{FontLocale, i18n::Text};
use std::{
    error::Error,
    ffi::OsString,
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use arco_protocol::{AgentPermissionMode, HeadlessSession, McpVersion};
use winit::event_loop::EventLoopProxy;

use crate::project::{
    AnalyzedAudio, CachedAudioProvider, Document, NEW_CHART, Preferences, SkinAssets,
    config_directory,
};

/// User event dispatched from the local MCP listener thread onto the `winit` single-writer loop.
pub struct McpUserEvent {
    pub request_json: String,
    pub version: McpVersion,
    pub reply: mpsc::SyncSender<Option<String>>,
}

/// Localhost-only (`127.0.0.1`) HTTP+JSON-RPC bridge into a running desktop `ViewportWindow`.
pub struct LiveMcpBridge {
    port: u16,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl LiveMcpBridge {
    pub fn start(
        port: u16,
        proxy: EventLoopProxy<McpUserEvent>,
        locale: FontLocale,
    ) -> Result<Self, String> {
        let listener = TcpListener::bind(("127.0.0.1", port))
            .map_err(|e| format!("{} (127.0.0.1:{port}): {e}", Text::McpBind.get(locale)))?;
        let actual_port = listener
            .local_addr()
            .map_err(|e| format!("{}: {e}", Text::McpLocalPort.get(locale)))?
            .port();
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("{}: {e}", Text::McpSocket.get(locale)))?;

        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let worker = thread::Builder::new()
            .name("arco-mcp-bridge".into())
            .spawn(move || {
                while !stop_flag.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            if stop_flag.load(Ordering::Relaxed) {
                                break;
                            }
                            let _ = handle_http_connection(stream, &proxy);
                        }
                        Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(15));
                        }
                        Err(_) => break,
                    }
                }
            })
            .map_err(|e| format!("{}: {e}", Text::McpWorker.get(locale)))?;

        Ok(Self {
            port: actual_port,
            stop,
            worker: Some(worker),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn endpoint(&self) -> String {
        format!("http://127.0.0.1:{}/mcp", self.port)
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for LiveMcpBridge {
    fn drop(&mut self) {
        self.stop();
    }
}

fn handle_http_connection(
    mut stream: TcpStream,
    proxy: &EventLoopProxy<McpUserEvent>,
) -> std::io::Result<()> {
    // A request body can arrive in a later packet than its headers.
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut reader = BufReader::new(stream.try_clone()?);

    let mut request_line = String::new();
    if reader.read_line(&mut request_line)? == 0 {
        return Ok(());
    }
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("/");

    let mut content_length = 0usize;
    let mut version = McpVersion::default();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((key, value)) = trimmed.split_once(':') {
            if key.eq_ignore_ascii_case("content-length")
                && let Ok(len) = value.trim().parse::<usize>()
            {
                content_length = len.min(8 * 1024 * 1024);
            } else if key.eq_ignore_ascii_case("mcp-protocol-version") {
                let Some(selected) = McpVersion::parse(value.trim()) else {
                    return write_http_response(
                        &mut stream,
                        "400 Bad Request",
                        "application/json",
                        br#"{"error":"unsupported MCP protocol version"}"#,
                    );
                };
                version = selected;
            }
        }
    }

    if method.eq_ignore_ascii_case("GET") && path == "/health" {
        let body = r#"{"status":"ok","service":"arco-mcp"}"#;
        return write_http_response(&mut stream, "200 OK", "application/json", body.as_bytes());
    }
    if !method.eq_ignore_ascii_case("POST") {
        return write_http_response(
            &mut stream,
            "405 Method Not Allowed",
            "text/plain; charset=utf-8",
            b"Use POST /mcp with JSON-RPC 2.0 payload",
        );
    }

    let mut body = vec![0u8; content_length];
    reader.read_exact(&mut body)?;
    let request_json = String::from_utf8_lossy(&body).into_owned();

    let (tx, rx) = mpsc::sync_channel(1);
    if proxy
        .send_event(McpUserEvent {
            request_json,
            version,
            reply: tx,
        })
        .is_err()
    {
        return write_http_response(
            &mut stream,
            "503 Service Unavailable",
            "application/json",
            br#"{"error":"desktop event loop closed"}"#,
        );
    }

    match rx.recv_timeout(Duration::from_secs(15)) {
        Ok(Some(reply_json)) => write_http_response(
            &mut stream,
            "200 OK",
            "application/json",
            reply_json.as_bytes(),
        ),
        Ok(None) => write_http_response(&mut stream, "204 No Content", "application/json", b""),
        Err(_) => write_http_response(
            &mut stream,
            "504 Gateway Timeout",
            "application/json",
            br#"{"error":"timed out waiting for desktop main loop"}"#,
        ),
    }
}

fn write_http_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body)?;
    stream.flush()
}

/// Runs headless stdio MCP mode with optional AFF/project, audio, permissions, and script paths.
pub fn run_headless_mcp(args: &[OsString]) -> Result<(), Box<dyn Error>> {
    let mut target_path: Option<PathBuf> = None;
    let mut audio_path: Option<PathBuf> = None;
    let mut mode = AgentPermissionMode::ProposeOnly;
    let mut extra_scripts: Vec<PathBuf> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].to_string_lossy();
        match arg.as_ref() {
            "--mcp" => {}
            "--audio" => {
                i += 1;
                let value = args
                    .get(i)
                    .filter(|value| !value.to_string_lossy().starts_with("--"))
                    .ok_or_else(|| {
                        io::Error::new(io::ErrorKind::InvalidInput, "--audio 需要音频文件路径")
                    })?;
                audio_path = Some(PathBuf::from(value));
            }
            "--mode" => {
                i += 1;
                if let Some(val) = args.get(i) {
                    mode = val.to_string_lossy().parse()?;
                }
            }
            "--scripts" => {
                i += 1;
                if let Some(val) = args.get(i) {
                    extra_scripts.push(PathBuf::from(val));
                }
            }
            other if other.starts_with("--mode=") => {
                mode = other.trim_start_matches("--mode=").parse()?;
            }
            other if other.starts_with("--audio=") => {
                audio_path = Some(PathBuf::from(other.trim_start_matches("--audio=")));
            }
            other if other.starts_with("--scripts=") => {
                extra_scripts.push(PathBuf::from(other.trim_start_matches("--scripts=")));
            }
            other if !other.starts_with("--") && target_path.is_none() => {
                target_path = Some(PathBuf::from(other));
            }
            _ => {}
        }
        i += 1;
    }

    let config = config_directory();
    let settings = Preferences::load(&config.join("Preferences.json")).unwrap_or_default();
    let mut project_audio = None;
    let mut session = if let Some(path) = target_path {
        let (doc, decoded) = Document::open_mode(&path, settings.arcade_compat_mode)?;
        let mut s = HeadlessSession::new(decoded.chart, mode)?;
        if let Some(project) = &doc.project {
            s.base_bpm = project.base_bpm();
            s.timeline =
                arco_playback::Timeline::new(s.editor.chart(), s.base_bpm, s.speed_setting);
            s.load_scripts_dir(&project.root().join("ExternalTools"));
            project_audio = Some(project.media.audio.path.clone());
        }
        s.document_path = Some(doc.path().to_path_buf());
        s
    } else {
        let decoded = arco_aff::decode(NEW_CHART)?;
        HeadlessSession::new(decoded.chart, mode)?
    };

    let effect_root = session
        .document_path
        .as_deref()
        .and_then(std::path::Path::parent);
    let audio =
        if let Some(path) = audio_path.or(project_audio) {
            Some(AnalyzedAudio::open(&path).map_err(|err| {
                io::Error::other(format!("无法加载音频 {}: {err}", path.display()))
            })?)
        } else {
            effect_root.and_then(|dir| {
                ["base.ogg", "base.wav", "base.mp3"]
                    .into_iter()
                    .find_map(|name| {
                        let path = dir.join(name);
                        if !path.is_file() {
                            return None;
                        }
                        AnalyzedAudio::open(&path)
                            .map_err(|err| eprintln!("无法加载音频 {}: {err}", path.display()))
                            .ok()
                    })
            })
        };
    if let Some(audio) = audio {
        let sounds = SkinAssets::load(&settings).sounds;
        let mut provider = CachedAudioProvider::new(
            Arc::new(audio),
            settings.global_audio_offset,
            sounds,
            effect_root.map(std::path::Path::to_owned),
        );
        provider.spectrum_style = settings.spectrum.style();
        session.audio = Some(Box::new(provider));
    }

    session.load_scripts_dir(&crate::project::config_read_path(
        &config.join("ExternalTools"),
    ));
    for dir in extra_scripts {
        session.load_scripts_dir(&dir);
    }

    session.run_stdio()?;
    Ok(())
}
