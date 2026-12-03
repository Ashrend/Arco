use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use crate::project::{ObsCommand, ObsEvent, ObsSettings, ObsWorker, ProjectResult};

use super::{
    ChartView,
    project_commands::{invalid, parse},
};

#[derive(Default, Eq, PartialEq)]
enum Capture {
    #[default]
    Idle,
    Starting,
    Lead(Instant),
    PlayingUntil(Instant),
    Stopping,
}

impl Capture {
    // AdeObsManager waits for 3 seconds of lead-in, the unscaled clip length, then a 0.5 s tail.
    fn playing(start: Instant, clip_length: Duration) -> Self {
        Self::PlayingUntil(start + clip_length + Duration::from_millis(3500))
    }
}

pub(super) struct ObsSession {
    path: PathBuf,
    settings: ObsSettings,
    worker: Option<ObsWorker>,
    online: bool,
    connecting: bool,
    busy: bool,
    capture: Capture,
}

impl ObsSession {
    pub fn new(path: PathBuf) -> Self {
        let settings = ObsSettings::load(&path).unwrap_or_else(|error| {
            eprintln!("OBS 设置读取失败 · {error}");
            ObsSettings::default()
        });
        Self {
            path,
            settings,
            worker: None,
            online: false,
            connecting: false,
            busy: false,
            capture: Capture::Idle,
        }
    }

    pub fn needs_poll(&self) -> bool {
        self.online || self.connecting || self.is_recording()
    }

    pub fn settings(&self) -> &ObsSettings {
        &self.settings
    }
    pub fn is_online(&self) -> bool {
        self.online
    }

    pub fn is_recording(&self) -> bool {
        self.capture != Capture::Idle
    }

    pub fn cancel(&mut self, chart: &mut ChartView, now: Instant) {
        if self.is_recording() && self.capture != Capture::Stopping {
            self.capture = Capture::Stopping;
            self.send(ObsCommand::Stop);
            chart.pause(now);
        }
    }

    pub fn command(
        &mut self,
        name: &str,
        value: &str,
        chart: &mut ChartView,
    ) -> ProjectResult<String> {
        let message = match name {
            "obs-connect" if !self.online && !self.connecting => {
                self.connecting = true;
                self.worker
                    .get_or_insert_with(ObsWorker::spawn)
                    .send(ObsCommand::Connect(self.settings.clone()));
                "正在连接 OBS"
            }
            "obs-connect" => return Err(invalid("OBS 已连接或正在连接")),
            "obs-disconnect" if self.online || self.connecting => {
                self.cancel(chart, Instant::now());
                self.connecting = true;
                self.send(ObsCommand::Disconnect);
                "正在断开 OBS"
            }
            "obs-disconnect" => "OBS 未连接",
            "obs-record" => {
                if !self.online || self.connecting {
                    return Err(invalid("请先连接 OBS"));
                }
                if self.busy || self.is_recording() {
                    return Err(invalid("OBS 已有录制在进行"));
                }
                if chart.project_duration().is_none() {
                    return Err(invalid("请先打开含音频的工程"));
                }
                chart.pause(Instant::now());
                self.capture = Capture::Starting;
                self.send(ObsCommand::Start);
                "正在开始快速录制"
            }
            "obs-stop" => {
                self.cancel(chart, Instant::now());
                "停止快速录制"
            }
            "obs-status" if self.is_recording() => "OBS 快速录制中",
            "obs-status" if self.online && self.busy => "OBS 正在进行外部录制",
            "obs-status" if self.online => "OBS 已连接",
            "obs-status" if self.connecting => "OBS 正在连接",
            "obs-status" => "OBS 未连接",
            setting => {
                if self.online || self.connecting {
                    return Err(invalid("请先断开 OBS"));
                }
                let mut pending = self.settings.clone();
                match setting {
                    "obs-host" if !value.is_empty() => pending.ip = value.into(),
                    "obs-port" => {
                        pending.port = parse(value)?;
                        if pending.port == 0 {
                            return Err(invalid("OBS 端口不能为 0"));
                        }
                    }
                    "obs-auth" => {
                        pending.use_password = match value {
                            "on" => true,
                            "off" => false,
                            _ => return Err(invalid("obs-auth on 或 off")),
                        }
                    }
                    "obs-password" => pending.password = value.into(),
                    _ => return Err(invalid("未知 OBS 命令")),
                }
                pending.save(&self.path)?;
                self.settings = pending;
                "OBS 设置已保存"
            }
        };
        Ok(message.into())
    }

    pub fn tick(&mut self, now: Instant, chart: &mut ChartView) -> Option<String> {
        let mut notice = None;
        while let Some(event) = self.worker.as_ref().and_then(ObsWorker::next) {
            match event {
                ObsEvent::Online(active) => {
                    self.online = true;
                    self.connecting = false;
                    self.busy = active;
                    notice = Some("OBS 已连接".into());
                }
                ObsEvent::Offline => {
                    self.online = false;
                    self.connecting = false;
                    self.busy = false;
                    self.reset_capture(chart, now);
                    if notice.is_none() {
                        notice = Some("OBS 连接已断开".into());
                    }
                }
                ObsEvent::Status(active) => {
                    self.busy = active;
                    if !active
                        && matches!(self.capture, Capture::Lead(_) | Capture::PlayingUntil(_))
                    {
                        self.reset_capture(chart, now);
                        notice = Some("OBS 已停止录制".into());
                    }
                }
                ObsEvent::Started => {
                    self.busy = true;
                    if self.capture == Capture::Starting {
                        self.capture = Capture::Lead(now + Duration::from_millis(500));
                        notice = Some("OBS 已开始录制".into());
                    }
                }
                ObsEvent::Stopped => {
                    self.busy = false;
                    self.reset_capture(chart, now);
                    notice = Some("OBS 快速录制已结束".into());
                }
                ObsEvent::Error(error) => {
                    self.reset_capture(chart, now);
                    notice = Some(error);
                }
            }
        }
        match self.capture {
            Capture::Lead(deadline) if now >= deadline => {
                if let Some(duration) = chart.project_duration() {
                    chart.start_recording_preview(now);
                    self.capture = Capture::playing(now, duration);
                } else {
                    self.cancel(chart, now);
                }
            }
            Capture::PlayingUntil(deadline) if now >= deadline => self.cancel(chart, now),
            Capture::PlayingUntil(_) => chart.advance(now),
            _ => {}
        }
        notice
    }

    fn reset_capture(&mut self, chart: &mut ChartView, now: Instant) {
        if self.is_recording() {
            self.capture = Capture::Idle;
            chart.pause(now);
        }
    }

    fn send(&self, command: ObsCommand) {
        if let Some(worker) = &self.worker {
            worker.send(command);
        }
    }
}
