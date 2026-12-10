use arco_presentation::ui::i18n::Text;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use crate::project::{ObsCommand, ObsEvent, ObsSettings, ObsWorker, ProjectResult};

use super::{
    ChartView,
    project_commands::{invalid, parse},
};

#[derive(Clone, Copy)]
enum ObsConnection {
    Offline,
    Connecting,
    Connected { output_active: bool },
    // Retain the last confirmed status until the worker acknowledges the disconnect.
    Disconnecting { output_active: Option<bool> },
}

impl ObsConnection {
    fn set_output_active(&mut self, active: bool) {
        match self {
            Self::Connected { output_active }
            | Self::Disconnecting {
                output_active: Some(output_active),
            } => *output_active = active,
            Self::Offline
            | Self::Connecting
            | Self::Disconnecting {
                output_active: None,
            } => {}
        }
    }
}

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
    connection: ObsConnection,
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
            connection: ObsConnection::Offline,
            capture: Capture::Idle,
        }
    }

    pub fn needs_poll(&self) -> bool {
        !matches!(self.connection, ObsConnection::Offline) || self.is_recording()
    }

    pub fn settings(&self) -> &ObsSettings {
        &self.settings
    }
    pub fn is_online(&self) -> bool {
        matches!(
            self.connection,
            ObsConnection::Connected { .. }
                | ObsConnection::Disconnecting {
                    output_active: Some(_)
                }
        )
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
        let locale = chart.locale();
        let message = match name {
            "obs-connect" if matches!(self.connection, ObsConnection::Offline) => {
                self.connection = ObsConnection::Connecting;
                self.worker
                    .get_or_insert_with(ObsWorker::spawn)
                    .send(ObsCommand::Connect(self.settings.clone()));
                Text::ConnectingToObs.get(locale)
            }
            "obs-connect" => return Err(invalid(Text::ObsIsConnectedOrConnecting.get(locale))),
            "obs-disconnect" => {
                let output_active = match self.connection {
                    ObsConnection::Offline => return Ok(Text::ObsDisconnected.get(locale).into()),
                    ObsConnection::Connecting => None,
                    ObsConnection::Connected { output_active } => Some(output_active),
                    ObsConnection::Disconnecting { output_active } => output_active,
                };
                self.cancel(chart, Instant::now());
                self.connection = ObsConnection::Disconnecting { output_active };
                self.send(ObsCommand::Disconnect);
                Text::DisconnectingObs.get(locale)
            }
            "obs-record" => {
                let ObsConnection::Connected { output_active } = self.connection else {
                    return Err(invalid(Text::ConnectToObsFirst.get(locale)));
                };
                if output_active || self.is_recording() {
                    return Err(invalid(Text::ObsIsAlreadyRecording.get(locale)));
                }
                if chart.project_duration().is_none() {
                    return Err(invalid(Text::OpenAProjectWithAudioFirst.get(locale)));
                }
                chart.pause(Instant::now());
                self.capture = Capture::Starting;
                self.send(ObsCommand::Start);
                Text::StartingQuickRecording.get(locale)
            }
            "obs-stop" => {
                self.cancel(chart, Instant::now());
                Text::StopQuickRecording.get(locale)
            }
            "obs-status" if self.is_recording() => Text::QuickRecordingInProgress.get(locale),
            "obs-status" => match self.connection {
                ObsConnection::Connected { output_active }
                | ObsConnection::Disconnecting {
                    output_active: Some(output_active),
                } => {
                    if output_active {
                        Text::ObsIsRecordingExternally.get(locale)
                    } else {
                        Text::ObsConnected.get(locale)
                    }
                }
                ObsConnection::Connecting
                | ObsConnection::Disconnecting {
                    output_active: None,
                } => Text::ObsConnecting.get(locale),
                ObsConnection::Offline => Text::ObsDisconnected.get(locale),
            },
            setting => {
                if !matches!(self.connection, ObsConnection::Offline) {
                    return Err(invalid(Text::DisconnectObsFirst.get(locale)));
                }
                let mut pending = self.settings.clone();
                match setting {
                    "obs-host" if !value.is_empty() => pending.ip = value.into(),
                    "obs-port" => {
                        pending.port = parse(value)?;
                        if pending.port == 0 {
                            return Err(invalid(Text::ObsPortCannotBe0.get(locale)));
                        }
                    }
                    "obs-auth" => {
                        pending.use_password = match value {
                            "on" => true,
                            "off" => false,
                            _ => return Err(invalid(Text::UseObsAuthOnOrOff.get(locale))),
                        }
                    }
                    "obs-password" => pending.password = value.into(),
                    _ => return Err(invalid(Text::UnknownObsCommand.get(locale))),
                }
                pending.save(&self.path)?;
                self.settings = pending;
                Text::ObsSettingsSaved.get(locale)
            }
        };
        Ok(message.into())
    }

    pub fn tick(
        &mut self,
        now: Instant,
        chart: &mut ChartView,
    ) -> Option<(arco_presentation::ui::ToastKind, String)> {
        use arco_presentation::ui::ToastKind;
        let locale = chart.locale();
        let mut notice = None;
        while let Some(event) = self.worker.as_ref().and_then(ObsWorker::next) {
            match event {
                ObsEvent::Online(active) => {
                    self.connection = ObsConnection::Connected {
                        output_active: active,
                    };
                    notice = Some((ToastKind::Success, Text::ObsConnected.get(locale).into()));
                }
                ObsEvent::Offline => {
                    self.connection = ObsConnection::Offline;
                    self.reset_capture(chart, now);
                    if notice.is_none() {
                        notice = Some((
                            ToastKind::Info,
                            Text::ObsDisconnectedObsSession.get(locale).into(),
                        ));
                    }
                }
                ObsEvent::Status(active) => {
                    self.connection.set_output_active(active);
                    if !active
                        && matches!(self.capture, Capture::Lead(_) | Capture::PlayingUntil(_))
                    {
                        self.reset_capture(chart, now);
                        notice = Some((
                            ToastKind::Warning,
                            Text::ObsStoppedRecording.get(locale).into(),
                        ));
                    }
                }
                ObsEvent::Started => {
                    self.connection.set_output_active(true);
                    if self.capture == Capture::Starting {
                        self.capture = Capture::Lead(now + Duration::from_millis(500));
                        notice = Some((
                            ToastKind::Success,
                            Text::ObsStartedRecording.get(locale).into(),
                        ));
                    }
                }
                ObsEvent::Stopped => {
                    self.connection.set_output_active(false);
                    self.reset_capture(chart, now);
                    notice = Some((
                        ToastKind::Success,
                        Text::QuickRecordingFinished.get(locale).into(),
                    ));
                }
                ObsEvent::Error(context, error) => {
                    self.reset_capture(chart, now);
                    notice = Some((
                        ToastKind::Error,
                        format!(
                            "{} · {}",
                            context.get(locale),
                            arco_presentation::ui::i18n::builtin(&error, locale)
                        ),
                    ));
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
