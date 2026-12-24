use arco_presentation::ui::{FontLocale, i18n::Text};
use std::{path::PathBuf, time::Instant};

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
    Ready,
    Capturing,
    Stopping,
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

    pub fn cancel(&mut self) {
        if self.is_recording() && self.capture != Capture::Stopping {
            self.capture = Capture::Stopping;
            self.send(ObsCommand::Stop);
        }
    }

    pub fn take_playback_start(&mut self) -> bool {
        if self.capture == Capture::Ready {
            self.capture = Capture::Capturing;
            true
        } else {
            false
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
                self.cancel();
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
                self.cancel();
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
        locale: FontLocale,
    ) -> Option<(arco_presentation::ui::ToastKind, String)> {
        use arco_presentation::ui::ToastKind;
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
                    self.capture = Capture::Idle;
                    if notice.is_none() {
                        notice = Some((
                            ToastKind::Info,
                            Text::ObsDisconnectedObsSession.get(locale).into(),
                        ));
                    }
                }
                ObsEvent::Status(active) => {
                    self.connection.set_output_active(active);
                    if !active && matches!(self.capture, Capture::Ready | Capture::Capturing) {
                        self.capture = Capture::Idle;
                        notice = Some((
                            ToastKind::Warning,
                            Text::ObsStoppedRecording.get(locale).into(),
                        ));
                    }
                }
                ObsEvent::Started => {
                    self.connection.set_output_active(true);
                    if self.capture == Capture::Starting {
                        self.capture = Capture::Ready;
                        notice = Some((
                            ToastKind::Success,
                            Text::ObsStartedRecording.get(locale).into(),
                        ));
                    }
                }
                ObsEvent::Stopped => {
                    self.connection.set_output_active(false);
                    self.capture = Capture::Idle;
                    notice = Some((
                        ToastKind::Success,
                        Text::QuickRecordingFinished.get(locale).into(),
                    ));
                }
                ObsEvent::Error(context, error) => {
                    self.capture = Capture::Idle;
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
        notice
    }

    fn send(&self, command: ObsCommand) {
        if let Some(worker) = &self.worker {
            worker.send(command);
        }
    }
}
