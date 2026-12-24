use arco_chart::{Camera, CameraEase, ChartTimeMs};
use arco_presentation::ui::{FontLocale, i18n::Text};

use crate::{platform::project_commands::invalid, project::ProjectResult};

pub(super) const EASINGS: [(&str, CameraEase); 5] = [
    ("l", CameraEase::Linear),
    ("qi", CameraEase::QuadraticIn),
    ("qo", CameraEase::QuadraticOut),
    ("s", CameraEase::Smooth),
    ("reset", CameraEase::Reset),
];

pub(super) fn default_camera(timing: ChartTimeMs, ease_index: u8) -> Camera {
    Camera {
        timing,
        translation: [0.0; 3],
        rotation: [0.0; 3],
        easing: EASINGS
            .get(usize::from(ease_index))
            .map_or(CameraEase::Linear, |&(_, ease)| ease),
        duration: 1000.0,
    }
}

pub(super) fn row_text(camera: &Camera) -> String {
    let [tx, ty, tz] = camera.translation;
    let [rx, ry, rz] = camera.rotation;
    format!(
        "{},{},{},{},{},{},{},{},{}",
        camera.timing.0,
        decimal(tx),
        decimal(ty),
        decimal(tz),
        decimal(rx),
        decimal(ry),
        decimal(rz),
        match &camera.easing {
            CameraEase::Plugin(key) => key.as_str(),
            native => easing_name(*native),
        },
        duration_text(camera.duration),
    )
}

fn easing_name(easing: CameraEase) -> &'static str {
    match easing {
        CameraEase::Linear => "l",
        CameraEase::QuadraticIn => "qi",
        CameraEase::QuadraticOut => "qo",
        CameraEase::Smooth => "s",
        CameraEase::Reset => "reset",
        CameraEase::Plugin(_) => unreachable!("handled by row_text"),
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

fn duration_text(duration: f64) -> String {
    if duration.fract() == 0.0 && (0.0..=f64::from(i32::MAX)).contains(&duration) {
        return (duration as i32).to_string();
    }
    let rounded = format!("{duration:.2}");
    if rounded.parse() == Ok(duration) {
        rounded
    } else {
        duration.to_string()
    }
}

pub(super) fn parse_row(input: &str, locale: FontLocale) -> ProjectResult<Camera> {
    let invalid_row = || invalid(Text::CameraFormat.get(locale));
    let input = input.trim();
    let input = input.strip_suffix(';').unwrap_or(input).trim_end();
    let body = if let Some(args) = input.strip_prefix("camera(") {
        args.strip_suffix(')').ok_or_else(invalid_row)?
    } else {
        input
    };
    let parts: Vec<_> = body.split(',').map(str::trim).collect();
    let [time, tx, ty, tz, rx, ry, rz, ease, duration] = parts.as_slice() else {
        return Err(invalid_row());
    };
    let time = time
        .parse::<i32>()
        .map_err(|_| invalid(Text::EditorTimeOrDurationOutOfRange.get(locale)))?;
    let parse_f32 = |value: &str| {
        value
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(invalid_row)
    };
    let translation = [parse_f32(tx)?, parse_f32(ty)?, parse_f32(tz)?];
    let rotation = [parse_f32(rx)?, parse_f32(ry)?, parse_f32(rz)?];
    let easing = match *ease {
        "l" | "linear" => CameraEase::Linear,
        "qi" => CameraEase::QuadraticIn,
        "qo" => CameraEase::QuadraticOut,
        "s" => CameraEase::Smooth,
        "reset" => CameraEase::Reset,
        name => CameraEase::Plugin(arco_chart::PluginKey::parse(name).ok_or_else(invalid_row)?),
    };
    let duration = duration.parse::<f64>().map_err(|_| invalid_row())?;
    if !duration.is_finite() || !(0.0..=f64::from(f32::MAX)).contains(&duration) {
        return Err(invalid_row());
    }
    Ok(Camera {
        timing: ChartTimeMs(i64::from(time)),
        translation,
        rotation,
        easing,
        duration,
    })
}
