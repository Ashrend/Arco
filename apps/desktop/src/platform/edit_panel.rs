use arco_chart::{ArcCurve, ChartTimeMs, GroundLane};
use arco_editor::{EditError, Property, PropertyField};

use super::chart_view::ChartView;

const CURVES: [(&str, ArcCurve); 8] = [
    ("s", ArcCurve::S),
    ("b", ArcCurve::B),
    ("si", ArcCurve::Si),
    ("so", ArcCurve::So),
    ("sisi", ArcCurve::SiSi),
    ("siso", ArcCurve::SiSo),
    ("sosi", ArcCurve::SoSi),
    ("soso", ArcCurve::SoSo),
];

pub(super) fn property_value(value: Property, chart: &ChartView) -> String {
    match value {
        Property::Timing(time) | Property::EndTiming(time) => time.0.to_string(),
        Property::Lane(GroundLane::Number(lane)) => lane.to_string(),
        Property::Lane(GroundLane::Position(x)) => {
            let mut value = x.to_string();
            if !value.contains('.') {
                value.push_str(".0");
            }
            value
        }
        Property::StartPosition([x, y]) | Property::EndPosition([x, y]) => format!("{x:.2},{y:.2}"),
        Property::Curve(curve) => CURVES
            .iter()
            .find(|(_, known)| *known == curve)
            .unwrap()
            .0
            .to_string(),
        Property::Color(color) => color.to_string(),
        Property::Smoothness(value) => value.map_or_else(String::new, |value| value.to_string()),
        Property::Void(is_void) => is_void.to_string(),
        Property::Group(group) => group
            .and_then(|id| chart.editor.chart().timing_group_number(id))
            .unwrap_or(0)
            .to_string(),
    }
}

pub(super) fn parse_property(
    field: PropertyField,
    text: &str,
    chart: &ChartView,
) -> Result<Property, EditError> {
    use PropertyField::*;
    Ok(match field {
        Timing => Property::Timing(ChartTimeMs(parse(text)?)),
        EndTiming => Property::EndTiming(ChartTimeMs(parse(text)?)),
        Lane => Property::Lane(if text.contains('.') {
            GroundLane::Position(parse(text)?)
        } else {
            GroundLane::Number(parse(text)?)
        }),
        StartPosition | EndPosition => {
            let (x, y) = text.split_once(',').ok_or(EditError::InvalidValue)?;
            let point = [parse(x)?, parse(y)?];
            if field == StartPosition {
                Property::StartPosition(point)
            } else {
                Property::EndPosition(point)
            }
        }
        Curve => Property::Curve(
            CURVES
                .iter()
                .find(|(word, _)| *word == text.trim())
                .ok_or(EditError::InvalidValue)?
                .1,
        ),
        Smoothness => Property::Smoothness(
            (!matches!(
                text.trim().to_ascii_lowercase().as_str(),
                "" | "default" | "默认" | "預設" | "既定" | "none"
            ))
            .then(|| parse(text))
            .transpose()?,
        ),
        Color => Property::Color(match text.trim().to_ascii_lowercase().as_str() {
            "蓝" | "藍" | "青" | "blue" => 0,
            "红" | "紅" | "赤" | "red" => 1,
            "绿" | "綠" | "緑" | "green" => 2,
            "灰" | "gray" | "grey" => 3,
            _ => parse(text)?,
        }),
        Void => Property::Void(parse(text)?),
        Group => {
            let number: usize = parse(text)?;
            let group = number
                .checked_sub(1)
                .map(|index| {
                    chart
                        .editor
                        .chart()
                        .timing_groups()
                        .get(index)
                        .map(|group| group.id)
                        .ok_or(EditError::UnknownTimingGroup)
                })
                .transpose()?;
            Property::Group(group)
        }
    })
}

fn parse<T: std::str::FromStr>(text: &str) -> Result<T, EditError> {
    text.trim().parse().map_err(|_| EditError::InvalidValue)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arc_color_names_preserve_aff_indices() {
        let chart = ChartView::open(None, false).unwrap();
        for (index, names) in [
            ["0", "蓝", "藍", "青", " Blue "],
            ["1", "红", "紅", "赤", "red"],
            ["2", "绿", "綠", "緑", "green"],
            ["3", "灰", "gray", "grey", "GREY"],
        ]
        .into_iter()
        .enumerate()
        {
            for name in names {
                assert_eq!(
                    parse_property(PropertyField::Color, name, &chart).unwrap(),
                    Property::Color(index as i32)
                );
            }
        }
    }
}
