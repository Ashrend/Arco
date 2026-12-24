use std::collections::HashSet;

use arco_chart::{Chart, ChartTimeMs};

use crate::event::{self, ParsedEvent, ParsedEvents};
use crate::syntax::{self, Document, Visit};
use crate::text::{self, parse_single, trim_number_input};
use crate::{
    DecodeError, DecodeErrorKind, DecodedChart, Diagnostic, DiagnosticKind, Severity,
    SourcePosition,
};

/// Reads a chart and reports any recoverable import diagnostics.
pub fn decode(bytes: &[u8]) -> Result<DecodedChart, DecodeError> {
    let text = text::read(bytes);
    let mut chart = Chart::default();
    let mut diagnostics = Vec::new();
    let (body, line) = read_header(&text, &mut chart, &mut diagnostics);
    let format = chart
        .additional_metadata
        .iter()
        .find(|(key, _)| key == "ArcoFormat");
    let extended = format.is_some();
    if format.is_some_and(|(_, v)| v != "1") {
        return Err(DecodeError {
            kind: DecodeErrorKind::Read,
            diagnostics: vec![Diagnostic::error(
                DiagnosticKind::InvalidHeaderValue,
                crate::SourcePosition { line: 1, column: 1 },
                "Unsupported ArcoFormat version",
            )],
        });
    }
    let document = syntax::parse(body, line, extended, &mut diagnostics)
        .filter(|_| {
            !diagnostics
                .iter()
                .any(|item| item.severity == Severity::Error)
        })
        .ok_or_else(|| DecodeError {
            kind: DecodeErrorKind::Syntax,
            diagnostics: std::mem::take(&mut diagnostics),
        })?;

    if let Err(error) = read_body(document, &mut chart, &mut diagnostics) {
        diagnostics.push(error);
        return Err(DecodeError {
            kind: DecodeErrorKind::Read,
            diagnostics,
        });
    }
    // Never allow an unrecognized extension to be lost on a later save.
    if extended
        && diagnostics
            .iter()
            .any(|d| d.kind != DiagnosticKind::ReversedDuration)
    {
        return Err(DecodeError {
            kind: DecodeErrorKind::Read,
            diagnostics,
        });
    }
    Ok(DecodedChart {
        chart,
        warnings: diagnostics,
    })
}

fn read_body(
    document: Document<'_>,
    chart: &mut Chart,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<(), Diagnostic> {
    let mut arguments = vec![Vec::new(); document.events.len()];
    let mut events = ParsedEvents::new(document.events.len());
    for &visit in &document.visits {
        match visit {
            Visit::Arguments(index) => {
                arguments[index] =
                    event::read_arguments(&document.events[index].arguments, diagnostics)?;
            }
            Visit::Event(index) => {
                let values = std::mem::take(&mut arguments[index]);
                events.items[index] =
                    event::read(&document, index, &values, &mut events, diagnostics)?;
            }
        }
    }
    for index in document.roots.into_iter().chain(events.promoted_groups) {
        match events.items[index].take() {
            Some(ParsedEvent::Event(event)) => {
                chart.push_event(event);
            }
            Some(ParsedEvent::Arc(spec, taps)) => {
                chart.push_arc(spec, taps);
            }
            Some(ParsedEvent::ArcTap(_)) => diagnostics.push(Diagnostic::warning(
                DiagnosticKind::UnexpectedChild,
                document.events[index].position(),
                "ArcTap must belong to an arc",
            )),
            Some(ParsedEvent::Group(attributes, members)) => {
                let group = chart.push_timing_group(attributes);
                for member in members {
                    match events.items[member].take() {
                        Some(ParsedEvent::Event(event)) => {
                            chart
                                .push_group_event(group, event)
                                .expect("the group was created before its members");
                        }
                        Some(ParsedEvent::Arc(spec, taps)) => {
                            chart
                                .push_group_arc(group, spec, taps)
                                .expect("the group was created before its members");
                        }
                        _ => unreachable!("only nestable events are accepted as group members"),
                    }
                }
            }
            None => {}
        }
    }
    Ok(())
}

fn read_header<'source>(
    mut text: &'source str,
    chart: &mut Chart,
    diagnostics: &mut Vec<Diagnostic>,
) -> (&'source str, usize) {
    let mut line = 1;
    let mut accepted_keys = HashSet::new();
    while !text.is_empty() {
        let (header, rest) = take_line(text);
        text = rest;
        let position = SourcePosition { line, column: 1 };
        line += 1;
        if header == "-" {
            break;
        }
        let Some((key, value)) = header.split_once(':') else {
            diagnostics.push(Diagnostic {
                header: Some(header.to_owned()),
                ..Diagnostic::warning(
                    DiagnosticKind::MalformedHeader,
                    position,
                    format!("{header} 元信息格式错误，此行会被忽略"),
                )
            });
            continue;
        };
        if accepted_keys.contains(key) {
            diagnostics.push(Diagnostic {
                header: Some(header.to_owned()),
                ..Diagnostic::warning(
                    DiagnosticKind::DuplicateHeader,
                    position,
                    if matches!(key, "AudioOffset" | "TimingPointDensityFactor") {
                        format!("{key} 被重复设置为 {value}，此行会被忽略")
                    } else {
                        format!("{key}被重复设置为{value}，此行会被忽略")
                    },
                )
            });
            continue;
        }
        let accepted = match key {
            "AudioOffset" => {
                if let Ok(offset) = trim_number_input(value).parse::<i32>() {
                    chart.audio_offset = ChartTimeMs(i64::from(offset));
                    true
                } else {
                    false
                }
            }
            "TimingPointDensityFactor" => {
                if let Some(factor) =
                    parse_single(trim_number_input(value)).filter(|factor| factor.is_finite())
                {
                    chart.timing_point_density_factor = factor.max(0.0);
                    true
                } else {
                    false
                }
            }
            _ => {
                chart
                    .additional_metadata
                    .push((key.to_owned(), value.to_owned()));
                true
            }
        };
        if accepted {
            accepted_keys.insert(key);
        } else {
            diagnostics.push(Diagnostic {
                header: Some(header.to_owned()),
                ..Diagnostic::warning(
                    DiagnosticKind::InvalidHeaderValue,
                    position,
                    if key == "AudioOffset" {
                        "AudioOffset 的值不是整数，此行会被忽略"
                    } else {
                        "TimingPointDensityFactor 的值不是有限浮点数，此行会被忽略"
                    },
                )
            });
        }
    }
    (text, line)
}

fn take_line(text: &str) -> (&str, &str) {
    let Some(end) = text.find(['\r', '\n']) else {
        return (text, "");
    };
    let length = if text[end..].starts_with("\r\n") {
        2
    } else {
        1
    };
    (&text[..end], &text[end + length..])
}
