use std::{
    fs, io,
    net::{TcpStream, ToSocketAddrs},
    path::Path,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tungstenite::{Message, WebSocket, client::IntoClientRequest};

use super::{ProjectResult, write_atomic};

#[derive(Clone, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ObsSettings {
    pub ip: String,
    pub port: u16,
    pub use_password: bool,
    pub password: String,
}

impl Default for ObsSettings {
    fn default() -> Self {
        Self {
            ip: "127.0.0.1".into(),
            port: 4455,
            use_password: false,
            password: String::new(),
        }
    }
}

impl ObsSettings {
    pub fn load(path: &Path) -> ProjectResult<Self> {
        match fs::read(super::settings::config_read_path(path)) {
            Ok(bytes) => Ok(serde_json::from_slice(
                bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes),
            )?),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error.into()),
        }
    }

    pub fn save(&self, path: &Path) -> ProjectResult<()> {
        let folder = path
            .parent()
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        fs::create_dir_all(folder)?;
        write_atomic(path, &serde_json::to_vec_pretty(self)?)?;
        Ok(())
    }
}

pub enum ObsCommand {
    Connect(ObsSettings),
    Disconnect,
    Start,
    Stop,
    Shutdown,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ObsEvent {
    Online(bool),
    Offline,
    Status(bool),
    Started,
    Stopped,
    Error(arco_presentation::ui::i18n::Text, String),
}

pub struct ObsWorker {
    commands: Sender<ObsCommand>,
    events: Receiver<ObsEvent>,
}

impl ObsWorker {
    pub fn spawn() -> Self {
        let (commands, incoming) = mpsc::channel();
        let (outgoing, events) = mpsc::channel();
        thread::spawn(move || run(&incoming, &outgoing));
        Self { commands, events }
    }

    pub fn send(&self, command: ObsCommand) {
        let _ = self.commands.send(command);
    }

    pub fn next(&self) -> Option<ObsEvent> {
        self.events.try_recv().ok()
    }
}

impl Drop for ObsWorker {
    fn drop(&mut self) {
        self.send(ObsCommand::Shutdown);
    }
}

struct Connection {
    socket: WebSocket<TcpStream>,
    next_id: u64,
    active: bool,
    owned: bool,
}

#[derive(Debug)]
struct RejectedRequest {
    request: String,
    code: u64,
    comment: String,
}

impl std::fmt::Display for RejectedRequest {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(out, "{} · {} · {}", self.request, self.code, self.comment)
    }
}

impl std::error::Error for RejectedRequest {}

fn run(incoming: &Receiver<ObsCommand>, outgoing: &Sender<ObsEvent>) {
    let mut connection = None::<Connection>;
    loop {
        match incoming.recv_timeout(Duration::from_millis(30)) {
            Ok(ObsCommand::Connect(settings)) if connection.is_none() => {
                match Connection::connect(&settings, outgoing) {
                    Ok(connected) => {
                        let _ = outgoing.send(ObsEvent::Online(connected.active));
                        connection = Some(connected);
                    }
                    Err(error) => {
                        let _ = outgoing.send(ObsEvent::Error(
                            arco_presentation::ui::i18n::Text::ObsConnectFailed,
                            error.to_string(),
                        ));
                        let _ = outgoing.send(ObsEvent::Offline);
                    }
                }
            }
            Ok(ObsCommand::Disconnect) => {
                if let Some(mut socket) = connection.take() {
                    socket.finish(outgoing);
                }
                let _ = outgoing.send(ObsEvent::Offline);
            }
            Ok(ObsCommand::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                if let Some(mut socket) = connection.take() {
                    socket.finish(outgoing);
                }
                break;
            }
            Ok(ObsCommand::Start) => {
                if let Some(socket) = &mut connection {
                    match socket.start(outgoing) {
                        Ok(()) => {
                            let _ = outgoing.send(ObsEvent::Started);
                        }
                        Err(error) => {
                            let _ = outgoing.send(ObsEvent::Error(
                                arco_presentation::ui::i18n::Text::ObsStartFailed,
                                error.to_string(),
                            ));
                        }
                    }
                }
            }
            Ok(ObsCommand::Stop) => {
                if let Some(socket) = &mut connection {
                    match socket.stop(outgoing) {
                        Ok(()) => {
                            let _ = outgoing.send(ObsEvent::Stopped);
                        }
                        Err(error) => {
                            let _ = outgoing.send(ObsEvent::Error(
                                arco_presentation::ui::i18n::Text::ObsStopFailed,
                                error.to_string(),
                            ));
                        }
                    }
                } else {
                    let _ = outgoing.send(ObsEvent::Stopped);
                }
            }
            _ => {}
        }
        if let Some(socket) = &mut connection {
            match read_json(&mut socket.socket) {
                Ok(Some(value)) => socket.observe(&value, outgoing),
                Ok(None) => {}
                Err(_) => {
                    connection = None;
                    let _ = outgoing.send(ObsEvent::Offline);
                }
            }
        }
    }
}

impl Connection {
    fn connect(settings: &ObsSettings, events: &Sender<ObsEvent>) -> ProjectResult<Self> {
        let host = settings
            .ip
            .trim()
            .trim_start_matches('[')
            .trim_end_matches(']');
        if host.is_empty() || settings.port == 0 {
            return Err(io::Error::other("OBS 地址无效").into());
        }
        let mut last_error = io::Error::other("OBS 地址不可用");
        let mut socket = None;
        for addr in (host, settings.port).to_socket_addrs()? {
            match TcpStream::connect_timeout(&addr, Duration::from_secs(2)) {
                Ok(stream) => {
                    socket = Some(stream);
                    break;
                }
                Err(error) => last_error = error,
            }
        }
        let socket = socket.ok_or(last_error)?;
        socket.set_read_timeout(Some(Duration::from_secs(2)))?;
        socket.set_write_timeout(Some(Duration::from_secs(2)))?;
        let url_host = if host.contains(':') {
            format!("[{host}]")
        } else {
            host.to_string()
        };
        let mut request = format!("ws://{url_host}:{}/", settings.port).into_client_request()?;
        request
            .headers_mut()
            .insert("Sec-WebSocket-Protocol", "obswebsocket.json".parse()?);
        let (mut socket, _) = tungstenite::client(request, socket)
            .map_err(|error| io::Error::other(error.to_string()))?;
        socket
            .get_mut()
            .set_read_timeout(Some(Duration::from_millis(50)))?;
        let hello = await_message(&mut socket, |message| message["op"] == 0)?;
        let mut identification = json!({ "rpcVersion": 1, "eventSubscriptions": 64 });
        if let Some(auth) = hello["d"]["authentication"].as_object() {
            let salt = auth
                .get("salt")
                .and_then(Value::as_str)
                .ok_or_else(|| io::Error::other("OBS 认证盐缺失"))?;
            let challenge = auth
                .get("challenge")
                .and_then(Value::as_str)
                .ok_or_else(|| io::Error::other("OBS 认证挑战缺失"))?;
            if !settings.use_password {
                return Err(io::Error::other("OBS 要求密码，启用 obs-auth").into());
            }
            identification["authentication"] =
                json!(authenticate(&settings.password, salt, challenge));
        }
        send_json(&mut socket, json!({ "op": 1, "d": identification }))?;
        await_message(&mut socket, |message| message["op"] == 2)?;
        let mut obs = Self {
            socket,
            next_id: 0,
            active: false,
            owned: false,
        };
        let status = obs.wait_until_ready(events)?;
        obs.active = status["outputActive"].as_bool().unwrap_or(false);
        Ok(obs)
    }

    fn wait_until_ready(&mut self, events: &Sender<ObsEvent>) -> ProjectResult<Value> {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            match self.request("GetRecordStatus", events) {
                Err(error)
                    if Instant::now() < deadline
                        && error
                            .downcast_ref::<RejectedRequest>()
                            .is_some_and(|error| error.code == 207) =>
                {
                    thread::sleep(Duration::from_millis(100));
                }
                result => return result,
            }
        }
    }

    fn request(&mut self, name: &str, events: &Sender<ObsEvent>) -> ProjectResult<Value> {
        let id = self.next_id.to_string();
        self.next_id += 1;
        send_json(
            &mut self.socket,
            json!({"op":6,"d":{"requestType":name,"requestId":id}}),
        )?;
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if let Some(value) = read_json(&mut self.socket)? {
                let data = &value["d"];
                if value["op"] == 7 && data["requestId"] == id {
                    if data["requestStatus"]["result"] != true {
                        return Err(RejectedRequest {
                            request: name.to_string(),
                            code: data["requestStatus"]["code"].as_u64().unwrap_or_default(),
                            comment: data["requestStatus"]["comment"]
                                .as_str()
                                .unwrap_or("请求失败")
                                .to_string(),
                        }
                        .into());
                    }
                    return Ok(data["responseData"].clone());
                }
                self.observe(&value, events);
            }
        }
        Err(io::Error::new(io::ErrorKind::TimedOut, name.to_string()).into())
    }

    fn observe(&mut self, value: &Value, events: &Sender<ObsEvent>) {
        if value["op"] != 5 || value["d"]["eventType"] != "RecordStateChanged" {
            return;
        }
        let data = &value["d"]["eventData"];
        self.active = match data["outputState"].as_str() {
            Some(
                "OBS_WEBSOCKET_OUTPUT_STARTING"
                | "OBS_WEBSOCKET_OUTPUT_STARTED"
                | "OBS_WEBSOCKET_OUTPUT_PAUSED"
                | "OBS_WEBSOCKET_OUTPUT_RESUMED"
                | "OBS_WEBSOCKET_OUTPUT_STOPPING",
            ) => true,
            Some("OBS_WEBSOCKET_OUTPUT_STOPPED") => false,
            _ => data["outputActive"].as_bool().unwrap_or(self.active),
        };
        if !self.active {
            self.owned = false;
        }
        let _ = events.send(ObsEvent::Status(self.active));
    }

    fn start(&mut self, events: &Sender<ObsEvent>) -> ProjectResult<()> {
        if self.active {
            return Err(io::Error::other("OBS 已在录制").into());
        }
        self.request("StartRecord", events)?;
        self.wait_for_activity(true, events)?;
        self.owned = true;
        Ok(())
    }

    fn stop(&mut self, events: &Sender<ObsEvent>) -> ProjectResult<()> {
        if self.owned {
            if let Err(error) = self.request("StopRecord", events) {
                let status = self.request("GetRecordStatus", events)?;
                if status["outputActive"] != false {
                    return Err(error);
                }
                self.active = false;
            }
            self.wait_for_activity(false, events)?;
            self.owned = false;
        }
        Ok(())
    }

    fn wait_for_activity(&mut self, active: bool, events: &Sender<ObsEvent>) -> ProjectResult<()> {
        let deadline = Instant::now() + Duration::from_secs(8);
        while self.active != active {
            if Instant::now() >= deadline {
                let message = if active {
                    "OBS 未确认开始录制"
                } else {
                    "OBS 录制文件仍在写入"
                };
                return Err(io::Error::new(io::ErrorKind::TimedOut, message).into());
            }
            if let Some(message) = read_json(&mut self.socket)? {
                self.observe(&message, events);
            }
        }
        Ok(())
    }

    fn finish(&mut self, events: &Sender<ObsEvent>) {
        let _ = self.stop(events);
        let _ = self.socket.close(None);
    }
}

fn authenticate(password: &str, salt: &str, challenge: &str) -> String {
    let secret = STANDARD.encode(Sha256::digest(format!("{password}{salt}")));
    STANDARD.encode(Sha256::digest(format!("{secret}{challenge}")))
}

fn await_message(
    socket: &mut WebSocket<TcpStream>,
    want: impl Fn(&Value) -> bool,
) -> ProjectResult<Value> {
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if let Some(message) = read_json(socket)?
            && want(&message)
        {
            return Ok(message);
        }
    }
    Err(io::Error::new(io::ErrorKind::TimedOut, "OBS 响应超时").into())
}

fn send_json(socket: &mut WebSocket<TcpStream>, value: Value) -> ProjectResult<()> {
    socket.send(Message::Text(value.to_string().into()))?;
    Ok(())
}

fn read_json(socket: &mut WebSocket<TcpStream>) -> ProjectResult<Option<Value>> {
    match socket.read() {
        Ok(Message::Text(text)) => Ok(Some(serde_json::from_str(text.as_str())?)),
        Ok(Message::Close(_)) => {
            Err(io::Error::new(io::ErrorKind::ConnectionAborted, "OBS 已断开").into())
        }
        Ok(_) => Ok(None),
        Err(tungstenite::Error::Io(error))
            if matches!(
                error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
            ) =>
        {
            Ok(None)
        }
        Err(error) => Err(error.into()),
    }
}
