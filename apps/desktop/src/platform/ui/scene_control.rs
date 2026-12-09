use std::fmt::Write;

use arco_chart::{ChartTimeMs, EventKind, SceneAction, SceneControl, SceneParameter};
use arco_presentation::ui::{FontLocale, i18n::Text};

use crate::{platform::project_commands::invalid, project::ProjectResult};

pub(super) const TYPES: [(&str, SceneAction); 9] = [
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
];

pub(super) fn row_text(control: &SceneControl) -> String {
    format!("{}, {}", control.timing.0, action_text(&control.action))
}

fn action_text(action: &SceneAction) -> String {
    use SceneAction::*;
    let number = |name: &str, duration, value| format!("{name}, {}, {value}", decimal(duration));
    match action {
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
    let decoded =
        arco_aff::decode(format!("-\n{statement}").as_bytes()).map_err(|_| invalid_row())?;
    let [event] = decoded.chart.events() else {
        return Err(invalid_row());
    };
    let EventKind::SceneControl(control) = &event.kind else {
        return Err(invalid_row());
    };
    if !decoded.warnings.is_empty()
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

#[cfg(test)]
#[test]
fn scene_rows_round_trip_and_commit_edits_in_the_active_group() {
    use arco_chart::Chart;
    use arco_editor::Editor;

    let locale = FontLocale::EnUs;
    let mut editor = Editor::new(Chart::default());
    let group = Some(editor.add_timing_group().unwrap());
    for (_, action) in TYPES {
        let control = SceneControl {
            timing: ChartTimeMs(1500),
            action,
        };
        assert_eq!(
            parse_row(&row_text(&control), &control, locale).unwrap(),
            control
        );
    }
    let raw = SceneControl {
        timing: ChartTimeMs(2000),
        action: SceneAction::Unknown {
            name: "future_action".into(),
            parameters: vec![SceneParameter::Decimal(0.12345)],
        },
    };
    assert_eq!(parse_row(&row_text(&raw), &raw, locale).unwrap(), raw);
    let id = editor.add_scene_control(group, raw.clone()).unwrap();
    let edited = parse_row("scenecontrol(1000, hidegroup, 0.00, 1);", &raw, locale).unwrap();
    editor.edit_scene_control(id, edited.clone()).unwrap();
    let duplicate = editor.clone_scene_control(id).unwrap();
    editor.remove_scene_control(id).unwrap();
    editor.remove_scene_control(duplicate).unwrap();
    assert!(editor.scene_controls(group).unwrap().is_empty());
    editor.undo();
    assert_eq!(
        editor.scene_controls(group).unwrap(),
        [(duplicate, &edited)]
    );
}
