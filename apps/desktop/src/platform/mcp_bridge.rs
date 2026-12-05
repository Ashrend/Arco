use std::{
    error::Error,
    ffi::OsString,
    io::{BufRead, BufReader, Read, Write},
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

use arcade_protocol::{AgentPermissionMode, HeadlessSession};
use winit::event_loop::EventLoopProxy;

use crate::project::{Document, NEW_CHART, config_directory};

pub const DEFAULT_MCP_PORT: u16 = 31742;

/// User event dispatched from the local MCP listener thread onto the `winit` single-writer loop.
pub struct McpUserEvent {
    pub request_json: String,
    pub reply: mpsc::SyncSender<Option<String>>,
}

/// Localhost-only (`127.0.0.1`) HTTP+JSON-RPC bridge into a running desktop `ViewportWindow`.
pub struct LiveMcpBridge {
    port: u16,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl LiveMcpBridge {
    pub fn start(port: u16, proxy: EventLoopProxy<McpUserEvent>) -> Result<Self, String> {
        let listener = TcpListener::bind(("127.0.0.1", port))
            .map_err(|e| format!("无法在 127.0.0.1:{port} 启动 MCP 服务: {e}"))?;
        let actual_port = listener
            .local_addr()
            .map_err(|e| format!("读取本地监听端口失败: {e}"))?
            .port();
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("配置监听套接字失败: {e}"))?;

        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let worker = thread::Builder::new()
            .name("arcade-mcp-bridge".into())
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
            .map_err(|e| format!("无法创建 MCP 监听线程: {e}"))?;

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
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':')
            && k.eq_ignore_ascii_case("content-length")
            && let Ok(len) = v.trim().parse::<usize>()
        {
            content_length = len.min(8 * 1024 * 1024);
        }
    }

    if method.eq_ignore_ascii_case("GET") && path == "/health" {
        let body = r#"{"status":"ok","service":"arcade-go-mcp"}"#;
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

/// Runs headless stdio MCP mode (`arcade-go --mcp [path] [--mode readonly|propose|full] [--scripts <dir>]`).
pub fn run_headless_mcp(args: &[OsString]) -> Result<(), Box<dyn Error>> {
    let mut target_path: Option<PathBuf> = None;
    let mut mode = AgentPermissionMode::ProposeOnly;
    let mut extra_scripts: Vec<PathBuf> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].to_string_lossy();
        match arg.as_ref() {
            "--mcp" => {}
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

    let mut session = if let Some(path) = target_path {
        let (doc, decoded) = Document::open(&path)?;
        let mut s = HeadlessSession::new(decoded.chart, mode)?;
        if let Some(project) = &doc.project {
            s.base_bpm = project.base_bpm();
            s.load_scripts_dir(&project.root().join("ExternalTools"));
        }
        s.document_path = Some(doc.path().to_path_buf());
        s
    } else {
        let decoded = arcade_aff::decode(NEW_CHART)?;
        HeadlessSession::new(decoded.chart, mode)?
    };

    session.load_scripts_dir(&config_directory().join("ExternalTools"));
    for dir in extra_scripts {
        session.load_scripts_dir(&dir);
    }

    session.run_stdio()?;
    Ok(())
}
