use std::collections::HashSet;
use std::fmt::Write;

use arco_chart::{
    ArcLineType, ArcNote, Camera, Chart, ChartTimeMs, Event, EventKind, GroundLane, SceneAction,
    SceneParameter,
};

use crate::number;
use crate::vocabulary::{self, ARC_CURVES, ARC_LINES, CAMERA_EASINGS};
use crate::{EncodeError, SortMode};

/// Writes the Windows Arcade-Plus AFF representation for the requested order.
pub fn encode(chart: &Chart, mode: SortMode) -> Result<Vec<u8>, EncodeError> {
    let offset = int32(chart.audio_offset, "AudioOffset")?;
    let mut output = format!("AudioOffset:{offset}\r\n");
    write_headers(chart, &mut output)?;
    if has_extensions(chart)
        && !chart
            .additional_metadata
            .iter()
            .any(|(key, _)| key == "ArcoFormat")
    {
        output.push_str("ArcoFormat:1\r\n");
    }
    output.push_str("-\r\n");
    write_events(&mut output, chart.events(), mode, "")?;
    for group in chart.timing_groups() {
        let attributes = group.attributes.as_str();
        if !attributes.is_empty() && !vocabulary::is_word(attributes) {
            return Err(EncodeError {
                field: "timinggroup attributes",
            });
        }
        write!(output, "timinggroup({attributes}){{\r\n").expect("writing to a String cannot fail");
        write_events(&mut output, group.events(), mode, "  ")?;
        output.push_str("};\r\n");
    }
    Ok(output.into_bytes())
}

pub fn has_extensions(chart: &Chart) -> bool {
    chart.entries().any(|(_, event)| match &event.kind {
        EventKind::Arc(arc) => arc.spec.plugin_curve.is_some() || arc.spec.plugin_color.is_some(),
        kind => kind.is_stage_extension(),
    })
}

pub fn has_plugin_colors(chart: &Chart) -> bool {
    plugin_colors(chart).next().is_some()
}

pub fn plugin_colors(chart: &Chart) -> impl Iterator<Item = &arco_chart::PluginKey> {
    chart.entries().filter_map(|(_, event)| match &event.kind {
        EventKind::Arc(arc) => arc.spec.plugin_color.as_deref(),
        _ => None,
    })
}

/// Canonical event text for matching an extension to its native AFF event.
pub fn encode_statement(event: &Event) -> Result<String, EncodeError> {
    let mut text = String::new();
    write_statement(&mut text, &event.kind)?;
    Ok(text)
}

fn write_events(
    output: &mut String,
    events: &[Event],
    mode: SortMode,
    indent: &str,
) -> Result<(), EncodeError> {
    let mut events: Vec<_> = events.iter().map(|event| &event.kind).collect();
    match mode {
        SortMode::Timing => events.sort_by_key(|event| (event.timing(), rank(event))),
        SortMode::Type => events.sort_by_key(|event| (rank(event), event.timing())),
    }
    for event in events {
        output.push_str(indent);
        write_statement(output, event)?;
        output.push_str("\r\n");
    }
    Ok(())
}

fn write_statement(output: &mut String, event: &EventKind) -> Result<(), EncodeError> {
    let timing = int32(event.timing(), "event time")?;
    match event {
        EventKind::Timing(event) => {
            let bpm = decimal(event.bpm, "BPM")?;
            let beats = decimal(event.beats_per_line, "beats per line")?;
            write!(output, "timing({timing},{bpm},{beats})")
                .expect("writing to a String cannot fail");
        }
        EventKind::Tap(event) => {
            let lane = lane(event.lane)?;
            write!(output, "({timing},{lane})").expect("writing to a String cannot fail");
        }
        EventKind::Hold(event) => {
            let end = int32(event.end_timing, "hold end time")?;
            let lane = lane(event.lane)?;
            write!(output, "hold({timing},{end},{lane})").expect("writing to a String cannot fail");
        }
        EventKind::Arc(event) => write_arc(output, event, timing)?,
        EventKind::Flick(event) => {
            let [x, y] = event
                .position
                .map(|value| precise_decimal(value, "flick position"));
            let [vx, vy] = event
                .velocity
                .map(|value| precise_decimal(value, "flick velocity"));
            write!(output, "flick({timing},{},{},{},{})", x?, y?, vx?, vy?)
                .expect("writing to a String cannot fail");
        }
        EventKind::Camera(event) => write_camera(output, event, timing)?,
        EventKind::SceneControl(event) => write_scene(output, &event.action, timing)?,
    }
    output.push(';');
    Ok(())
}

fn write_camera(output: &mut String, camera: &Camera, timing: i32) -> Result<(), EncodeError> {
    let duration = camera.duration;
    if !duration.is_finite() || duration < 0.0 || duration > f64::from(f32::MAX) {
        return Err(EncodeError {
            field: "camera duration",
        });
    }
    let duration = if duration.fract() == 0.0 && duration <= f64::from(i32::MAX) {
        (duration as i32).to_string()
    } else {
        precise_decimal(duration as f32, "camera duration")?
    };
    let easing = match &camera.easing {
        arco_chart::CameraEase::Plugin(key) => key.as_str(),
        native => vocabulary::spelling(native, CAMERA_EASINGS),
    };
    write!(output, "camera({timing}").expect("writing to a String cannot fail");
    for value in camera.translation.into_iter().chain(camera.rotation) {
        output.push(',');
        if matches!(camera.easing, arco_chart::CameraEase::Plugin(_)) {
            output.push_str(&precise_decimal(value, "camera transform")?);
        } else {
            output.push_str(&decimal(value, "camera transform")?);
        }
    }
    write!(output, ",{easing},{duration})").expect("writing to a String cannot fail");
    Ok(())
}

fn write_scene(output: &mut String, action: &SceneAction, timing: i32) -> Result<(), EncodeError> {
    write!(output, "scenecontrol({timing},").expect("writing to a String cannot fail");
    match action {
        SceneAction::TrackTransition {
            duration,
            value,
            direction,
            mask,
        } => {
            let duration = precise_decimal(*duration, "track transition duration")?;
            write!(
                output,
                "trackdisplay,{duration},{value},{},{}",
                direction.name(),
                u8::from(*mask)
            )
            .expect("writing to String");
        }
        SceneAction::TrackHide => output.push_str("trackhide"),
        SceneAction::TrackShow => output.push_str("trackshow"),
        SceneAction::TrackDisplay { duration, value }
        | SceneAction::Redline { duration, value }
        | SceneAction::ArcahvDistort { duration, value }
        | SceneAction::ArcahvDebris { duration, value } => {
            let duration = decimal(*duration, "scene control duration")?;
            let name = match action {
                SceneAction::Redline { .. } => "redline",
                SceneAction::ArcahvDistort { .. } => "arcahvdistort",
                SceneAction::ArcahvDebris { .. } => "arcahvdebris",
                _ => "trackdisplay",
            };
            write!(output, "{name},{duration},{value}").expect("writing to a String cannot fail");
        }
        SceneAction::HideGroup { enabled } => {
            write!(output, "hidegroup,0.00,{}", u8::from(*enabled))
                .expect("writing to a String cannot fail");
        }
        SceneAction::EnwidenCamera { duration, enabled }
        | SceneAction::EnwidenLanes { duration, enabled } => {
            let duration = decimal(*duration, "scene control duration")?;
            let name = if matches!(action, SceneAction::EnwidenCamera { .. }) {
                "enwidencamera"
            } else {
                "enwidenlanes"
            };
            write!(output, "{name},{duration},{}", u8::from(*enabled))
                .expect("writing to a String cannot fail");
        }
        SceneAction::Unknown { name, parameters } => {
            let extended = arco_chart::PluginKey::parse(name).is_some();
            if !extended && !vocabulary::is_word(name) {
                return Err(EncodeError {
                    field: "scene control name",
                });
            }
            output.push_str(name);
            for parameter in parameters {
                output.push(',');
                match parameter {
                    SceneParameter::Integer(value) => {
                        write!(output, "{value}").expect("writing to a String cannot fail");
                    }
                    SceneParameter::Decimal(value) => {
                        if extended {
                            output.push_str(&precise_decimal(*value, "scene control parameter")?);
                        } else {
                            output.push_str(&decimal(*value, "scene control parameter")?);
                        }
                    }
                    SceneParameter::Word(word) if vocabulary::is_word(word) => {
                        output.push_str(word)
                    }
                    SceneParameter::Word(_) => {
                        return Err(EncodeError {
                            field: "scene control parameter",
                        });
                    }
                }
            }
        }
    }
    output.push(')');
    Ok(())
}

fn write_arc(output: &mut String, event: &ArcNote, timing: i32) -> Result<(), EncodeError> {
    let arc = &event.spec;
    let end = int32(arc.end_timing, "arc end time")?;
    let start_x = decimal(arc.start_position[0], "arc start x")?;
    let end_x = decimal(arc.end_position[0], "arc end x")?;
    let start_y = decimal(arc.start_position[1], "arc start y")?;
    let end_y = decimal(arc.end_position[1], "arc end y")?;
    let curve = vocabulary::spelling(&arc.curve, ARC_CURVES);
    let extension;
    let curve = if let Some(reference) = &arc.plugin_curve {
        if arc.curve == arco_chart::ArcCurve::S {
            reference.key.as_str()
        } else {
            let index = ARC_CURVES
                .iter()
                .position(|(_, c)| *c == arc.curve)
                .expect("all AFF curves have spellings");
            extension = format!("{}.{}", reference.key.as_str(), index);
            &extension
        }
    } else {
        curve
    };
    let line_type = if arc.plugin_color.is_none()
        && arc.plugin_curve.is_none()
        && arc.line_type == ArcLineType::Normal
        && !event.taps().is_empty()
    {
        ArcLineType::Void
    } else {
        arc.line_type
    };
    let line_type = vocabulary::spelling(&line_type, ARC_LINES);
    if !vocabulary::is_word(&arc.effect) {
        return Err(EncodeError {
            field: "arc effect",
        });
    }
    write!(
        output,
        "arc({timing},{end},{start_x},{end_x},{curve},{start_y},{end_y},"
    )
    .expect("writing to a String cannot fail");
    match &arc.plugin_color {
        Some(key) if arc.color == 0 => output.push_str(key.as_str()),
        Some(key) => write!(output, "{}.{}", key.as_str(), arc.color as u32)
            .expect("writing to a String cannot fail"),
        None => write!(output, "{}", arc.color).expect("writing to a String cannot fail"),
    }
    write!(output, ",{},{line_type}", arc.effect).expect("writing to a String cannot fail");
    if let Some(smoothness) = arc.smoothness {
        output.push(',');
        output.push_str(&decimal(smoothness, "arc smoothness")?);
    }
    output.push(')');
    if !event.taps().is_empty() {
        output.push('[');
        for (index, tap) in event.taps().iter().enumerate() {
            if index != 0 {
                output.push(',');
            }
            let time = int32(tap.timing, "ArcTap time")?;
            write!(output, "arctap({time})").expect("writing to a String cannot fail");
        }
        output.push(']');
    }
    Ok(())
}

fn write_headers(chart: &Chart, output: &mut String) -> Result<(), EncodeError> {
    let factor = chart.timing_point_density_factor;
    if !factor.is_finite() {
        return Err(EncodeError {
            field: "TimingPointDensityFactor",
        });
    }
    if factor != 1.0 {
        let value = number::general(factor.max(0.0));
        write!(output, "TimingPointDensityFactor:{value}\r\n")
            .expect("writing to a String cannot fail");
    }
    let mut seen = HashSet::from(["AudioOffset", "TimingPointDensityFactor"]);
    for (key, value) in &chart.additional_metadata {
        if key.contains([':', '\r', '\n']) || value.contains(['\r', '\n']) || !seen.insert(key) {
            return Err(EncodeError {
                field: "additional metadata",
            });
        }
        write!(output, "{key}:{value}\r\n").expect("writing to a String cannot fail");
    }
    Ok(())
}

fn rank(event: &EventKind) -> u8 {
    match event {
        EventKind::Timing(_) => 1,
        EventKind::Tap(_) => 2,
        EventKind::Hold(_) => 3,
        EventKind::Arc(_) => 4,
        EventKind::Camera(_) => 5,
        EventKind::SceneControl(_) => 6,
        EventKind::Flick(_) => 7,
    }
}

fn int32(value: ChartTimeMs, field: &'static str) -> Result<i32, EncodeError> {
    i32::try_from(value.0).map_err(|_| EncodeError { field })
}

fn lane(value: GroundLane) -> Result<String, EncodeError> {
    match value {
        GroundLane::Number(value @ 0..=5) => Ok(value.to_string()),
        GroundLane::Position(value) => precise_decimal(value, "lane"),
        GroundLane::Number(_) => Err(EncodeError { field: "lane" }),
    }
}

fn precise_decimal(value: f32, field: &'static str) -> Result<String, EncodeError> {
    if !value.is_finite() {
        return Err(EncodeError { field });
    }
    let mut output = value.to_string();
    if !output.contains('.') {
        output.push_str(".0");
    }
    Ok(output)
}

fn decimal(value: f32, field: &'static str) -> Result<String, EncodeError> {
    if value.is_finite() {
        Ok(number::fixed(value))
    } else {
        Err(EncodeError { field })
    }
}
