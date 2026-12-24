use std::fmt::Write;

use arco_chart::{ChartTimeMs, EventKind, SceneAction, SceneControl, SceneParameter};
use arco_presentation::ui::{FontLocale, i18n::Text};

use crate::{platform::project_commands::invalid, project::ProjectResult};

pub(super) const TYPES: [(&str, SceneAction); 11] = [
    ("trackhide", SceneAction::TrackHide),
    ("trackshow", SceneAction::TrackShow),
    (
        "trackdisplay",
        SceneAction::TrackDisplay {
            duration: 1.0,
            value: 0,
        },
    ),
    ("hidegroup", SceneAction::HideGroup { enabled: true }),
    (
        "enwidencamera",
        SceneAction::EnwidenCamera {
            duration: 500.0,
            enabled: true,
        },
    ),
    (
        "enwidenlanes",
        SceneAction::EnwidenLanes {
            duration: 500.0,
            enabled: true,
        },
    ),
    (
        "redline",
        SceneAction::Redline {
            duration: 1.0,
            value: 1,
        },
    ),
    (
        "arcahvdistort",
        SceneAction::ArcahvDistort {
            duration: 1.0,
            value: 255,
        },
    ),
    (
        "arcahvdebris",
        SceneAction::ArcahvDebris {
            duration: 1.0,
            value: 255,
        },
    ),
    (
        "trackhide · up",
        SceneAction::TrackTransition {
            duration: 1.,
            value: 0,
            direction: arco_chart::TrackDirection::Up,
            mask: false,
        },
    ),
    (
        "trackshow · down",
        SceneAction::TrackTransition {
            duration: 1.,
            value: 255,
            direction: arco_chart::TrackDirection::Down,
            mask: false,
        },
    ),
];

#[derive(Clone, Copy)]
pub(super) struct Transition {
    pub direction: arco_chart::TrackDirection,
    pub mask: bool,
    duration: f32,
    value: u8,
}

impl Transition {
    pub fn from_action(action: &SceneAction) -> Option<Self> {
        use SceneAction::*;
        let (duration, value) = match *action {
            TrackHide => (1., 0),
            TrackShow => (1., 255),
            TrackDisplay { duration, value } => (
                if duration <= 0. { 1. } else { duration },
                value.clamp(0, 255) as u8,
            ),
            TrackTransition {
                duration,
                value,
                direction,
                mask,
            } => {
                return Some(Self {
                    duration,
                    value,
                    direction,
                    mask,
                });
            }
            _ => return None,
        };
        Some(Self {
            duration,
            value,
            mask: true,
            direction: arco_chart::TrackDirection::Fade,
        })
    }

    pub fn direction_label(self) -> Text {
        use arco_chart::TrackDirection::*;
        match self.direction {
            Fade => Text::WipeFade,
            Up => Text::WipeUp,
            Down => Text::WipeDown,
            Left => Text::WipeLeft,
            Right => Text::WipeRight,
            In => Text::WipeIn,
            Out => Text::WipeOut,
        }
    }
    pub fn cycle(&mut self) {
        use arco_chart::TrackDirection::*;
        self.direction = match self.direction {
            Fade => Up,
            Up => Down,
            Down => Left,
            Left => Right,
            Right => Out,
            Out => In,
            In => Fade,
        };
    }

    pub fn action(self) -> SceneAction {
        SceneAction::TrackTransition {
            duration: self.duration,
            value: self.value,
            direction: self.direction,
            mask: self.mask,
        }
    }
}

pub(super) fn row_text(control: &SceneControl) -> String {
    format!("{}, {}", control.timing.0, action_text(&control.action))
}

fn action_text(action: &SceneAction) -> String {
    use SceneAction::*;
    let number = |name: &str, duration, value| format!("{name}, {}, {value}", decimal(duration));
    match action {
        TrackTransition {
            duration,
            value,
            direction,
            mask,
        } => format!(
            "trackdisplay, {}, {value}, {}, {}",
            decimal(*duration),
            direction.name(),
            u8::from(*mask)
        ),
        TrackHide => "trackhide".into(),
        TrackShow => "trackshow".into(),
        TrackDisplay { duration, value } => number("trackdisplay", *duration, *value),
        HideGroup { enabled } => format!("hidegroup, {}", u8::from(*enabled)),
        EnwidenCamera { duration, enabled } => {
            number("enwidencamera", *duration, i32::from(*enabled))
        }
        EnwidenLanes { duration, enabled } => {
            number("enwidenlanes", *duration, i32::from(*enabled))
        }
        Redline { duration, value } => number("redline", *duration, *value),
        ArcahvDistort { duration, value } => number("arcahvdistort", *duration, *value),
        ArcahvDebris { duration, value } => number("arcahvdebris", *duration, *value),
        Unknown { name, parameters } => {
            let mut text = name.clone();
            for parameter in parameters {
                match parameter {
                    SceneParameter::Integer(value) => write!(text, ", {value}").unwrap(),
                    SceneParameter::Decimal(value) => {
                        write!(text, ", {}", decimal(*value)).unwrap()
                    }
                    SceneParameter::Word(value) => write!(text, ", {value}").unwrap(),
                }
            }
            text
        }
    }
}

fn decimal(value: f32) -> String {
    let rounded = format!("{value:.2}");
    if rounded.parse() == Ok(value) {
        rounded
    } else {
        value.to_string()
    }
}

pub(super) fn parse_row(
    input: &str,
    previous: &SceneControl,
    locale: FontLocale,
) -> ProjectResult<SceneControl> {
    let invalid_row = || invalid(Text::SceneControlFormat.get(locale));
    let input = input.trim();
    let input = input.strip_suffix(';').unwrap_or(input).trim_end();
    let body = if let Some(args) = input.strip_prefix("scenecontrol(") {
        args.strip_suffix(')').ok_or_else(invalid_row)?
    } else {
        input
    };
    let (time, action) = body.split_once(',').ok_or_else(invalid_row)?;
    let time = time
        .trim()
        .parse::<i32>()
        .map_err(|_| invalid(Text::EditorTimeOrDurationOutOfRange.get(locale)))?;
    let timing = ChartTimeMs(i64::from(time));
    let mut parts = action.split(',').map(str::trim);
    let name = parts.next().ok_or_else(invalid_row)?;
    let parameters: Vec<_> = parts.collect();

    let previous_unknown =
        matches!(&previous.action, SceneAction::Unknown { name: old, .. } if old == name);
    if previous_unknown
        && action
            .split(',')
            .map(str::trim)
            .eq(action_text(&previous.action).split(',').map(str::trim))
    {
        return Ok(SceneControl {
            timing,
            action: previous.action.clone(),
        });
    }

    // AFF reads the three-argument hidegroup spelling as a raw action.
    let statement = match (name, parameters.as_slice()) {
        ("hidegroup", [enabled @ ("0" | "1")]) => {
            format!("scenecontrol({time},hidegroup,0.00,{enabled});")
        }
        ("hidegroup", [duration, enabled @ ("0" | "1")])
            if duration.parse::<f32>().is_ok_and(f32::is_finite) =>
        {
            format!("scenecontrol({time},hidegroup,0.00,{enabled});")
        }
        ("hidegroup", _) if !previous_unknown => return Err(invalid_row()),
        _ => format!("scenecontrol({time},{action});"),
    };
    let decoded = arco_aff::decode(format!("ArcoFormat:1\n-\n{statement}").as_bytes())
        .map_err(|_| invalid_row())?;
    let [event] = decoded.chart.events() else {
        return Err(invalid_row());
    };
    let EventKind::SceneControl(control) = &event.kind else {
        return Err(invalid_row());
    };
    if (control.action.plugin_key().is_some() && control.action.plugin_parameters().is_none())
        || !decoded.warnings.is_empty()
        || !decoded.chart.timing_groups().is_empty()
        || (matches!(control.action, SceneAction::HideGroup { .. })
            && !matches!(parameters.last(), Some(&("0" | "1"))))
        || matches!(&control.action, SceneAction::Unknown { name, .. }
            if !previous_unknown && TYPES.iter().any(|(known, _)| known == name))
    {
        return Err(invalid_row());
    }
    Ok(control.clone())
}
