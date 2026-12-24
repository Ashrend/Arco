use arco_chart::{
    ArcCurve, ArcLineType, ArcSpec, Camera, CameraEase, ChartTimeMs, EventKind, Flick, GroundLane,
    Hold, SceneAction, SceneControl, SceneParameter, Tap, Timing, TimingGroupAttributes,
};

use crate::syntax::{Document, EventSyntax, Token, TokenKind};
use crate::text::parse_single;
use crate::vocabulary::{ARC_CURVES, ARC_LINES, CAMERA_EASINGS};
use crate::{Diagnostic, DiagnosticKind, SourcePosition};

#[derive(Clone, Copy)]
pub(crate) enum Argument {
    Integer(i32),
    Float(f32),
    Word,
    Invalid,
}

pub(crate) enum ParsedEvent {
    Event(EventKind),
    Arc(ArcSpec, Vec<ChartTimeMs>),
    ArcTap(ChartTimeMs),
    Group(TimingGroupAttributes, Vec<usize>),
}

pub(crate) struct ParsedEvents {
    pub items: Vec<Option<ParsedEvent>>,
    pub promoted_groups: Vec<usize>,
}

impl ParsedEvents {
    pub fn new(count: usize) -> Self {
        Self {
            items: std::iter::repeat_with(|| None).take(count).collect(),
            promoted_groups: Vec::new(),
        }
    }
}

pub(crate) fn read_arguments(
    tokens: &[Token<'_>],
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<Vec<Argument>, Diagnostic> {
    tokens
        .iter()
        .map(|token| match token.kind {
            TokenKind::Word => Ok(Argument::Word),
            TokenKind::Integer => {
                if let Ok(value) = token.text.parse() {
                    Ok(Argument::Integer(value))
                } else {
                    diagnostics.push(Diagnostic::warning(
                        DiagnosticKind::OutOfRange,
                        token.position,
                        "integer exceeds the AFF 32-bit range",
                    ));
                    Ok(Argument::Invalid)
                }
            }
            TokenKind::Float => parse_single(token.text)
                .map(Argument::Float)
                .ok_or_else(|| {
                    read_failure(
                        token.position,
                        "the reference reader fails on this decimal value",
                    )
                }),
            _ => unreachable!("the syntax tree contains only argument tokens here"),
        })
        .collect()
}

pub(crate) fn read(
    document: &Document<'_>,
    index: usize,
    arguments: &[Argument],
    parsed: &mut ParsedEvents,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<Option<ParsedEvent>, Diagnostic> {
    let syntax = &document.events[index];
    let name = syntax.name.map_or("tap", |name| name.text);
    let mut reader = EventReader {
        syntax,
        arguments,
        document,
        parsed,
        diagnostics,
        name,
    };
    let event = match (syntax.name.is_some(), name) {
        (false, _) => reader.read_tap()?,
        (true, "hold") => reader.read_hold()?,
        (true, "flick") => reader.read_flick()?,
        (true, "timing") => reader.read_timing()?,
        (true, "arc") => return reader.read_arc(),
        (true, "arctap" | "at") => return reader.read_arc_tap(),
        (true, "timinggroup") => return reader.read_group(),
        (true, "camera") => reader.read_camera()?,
        (true, "scenecontrol") => reader.read_scene_control()?,
        _ => {
            reader.warn(
                DiagnosticKind::UnknownEvent,
                syntax.position(),
                format!("unsupported AFF event {name}"),
            );
            None
        }
    };
    Ok(event.map(ParsedEvent::Event))
}

struct EventReader<'a, 'source> {
    syntax: &'a EventSyntax<'source>,
    arguments: &'a [Argument],
    document: &'a Document<'source>,
    parsed: &'a mut ParsedEvents,
    diagnostics: &'a mut Vec<Diagnostic>,
    name: &'source str,
}

impl<'source> EventReader<'_, 'source> {
    fn read_tap(&mut self) -> Result<Option<EventKind>, Diagnostic> {
        self.reject_children();
        self.reject_block()?;
        if !self.exact_arguments(2) {
            return Ok(None);
        }
        let (Some(timing), Some(lane)) = (self.time(0), self.lane(1)) else {
            return Ok(None);
        };
        Ok(Some(EventKind::Tap(Tap { timing, lane })))
    }

    fn read_hold(&mut self) -> Result<Option<EventKind>, Diagnostic> {
        self.reject_children();
        self.reject_block()?;
        if !self.exact_arguments(3) {
            return Ok(None);
        }
        let (Some(start), Some(end), Some(lane)) = (self.time(0), self.time(1), self.lane(2))
        else {
            return Ok(None);
        };
        let (timing, end_timing) = self.ordered_times(start, end);
        Ok(Some(EventKind::Hold(Hold {
            timing,
            end_timing,
            lane,
        })))
    }

    fn read_flick(&mut self) -> Result<Option<EventKind>, Diagnostic> {
        self.reject_children();
        self.reject_block()?;
        if !self.exact_arguments(5) {
            return Ok(None);
        }
        let (Some(timing), [Some(x), Some(y)], [Some(vx), Some(vy)]) = (
            self.time(0),
            [1, 2].map(|index| self.float(index)),
            [3, 4].map(|index| self.float(index)),
        ) else {
            return Ok(None);
        };
        Ok(Some(EventKind::Flick(Flick {
            timing,
            position: [x, y],
            velocity: [vx, vy],
        })))
    }

    fn read_timing(&mut self) -> Result<Option<EventKind>, Diagnostic> {
        self.reject_children();
        self.reject_block()?;
        if !self.exact_arguments(3) {
            return Ok(None);
        }
        let (Some(timing), Some(bpm), Some(beats_per_line)) =
            (self.time(0), self.float(1), self.float(2))
        else {
            return Ok(None);
        };
        Ok(Some(EventKind::Timing(Timing {
            timing,
            bpm,
            beats_per_line,
        })))
    }

    fn read_arc(&mut self) -> Result<Option<ParsedEvent>, Diagnostic> {
        self.reject_block()?;
        if !(9..=11).contains(&self.arguments.len()) {
            self.warn(
                DiagnosticKind::ArgumentCount,
                self.syntax.opening.position,
                "arc requires 9 to 11 arguments",
            );
            return Ok(None);
        }
        let start = self.time(0);
        let end = self.time(1);
        let start_x = self.float(2);
        let end_x = self.float(3);
        let curve_token = self.syntax.arguments[4].text;
        let (curve, plugin_curve) =
            if curve_token.contains('.') && matches!(self.arguments[4], Argument::Word) {
                let (key, fallback) = curve_token
                    .rsplit_once('.')
                    .and_then(|(k, n)| {
                        let (_, curve) = ARC_CURVES.get(n.parse::<usize>().ok()?)?;
                        Some((k, *curve))
                    })
                    .unwrap_or((curve_token, ArcCurve::S));
                let Some(key) = arco_chart::PluginKey::parse(key) else {
                    return Err(Diagnostic::error(
                        DiagnosticKind::ArgumentValue,
                        self.position(4),
                        "Invalid plugin curve",
                    ));
                };
                (fallback, Some(Box::new(arco_chart::PluginCurve::new(key))))
            } else {
                (self.enum_word(4, ARC_CURVES, ArcCurve::S)?, None)
            };
        let start_y = self.float(5);
        let end_y = self.float(6);
        let mut plugin_color = None;
        let color = if let Argument::Word = self.arguments[7] {
            let text = self.syntax.arguments[7].text;
            let (key, base) = text
                .rsplit_once('.')
                .and_then(|(k, v)| v.parse::<u32>().ok().map(|n| (k, n as i32)))
                .unwrap_or((text, 0));
            if let Some(key) = arco_chart::PluginKey::parse(key) {
                plugin_color = Some(Box::new(key));
                Some(base)
            } else {
                self.integer(7)
            }
        } else {
            self.integer(7)
        };
        let effect = self.word(8);
        let line_type = if self.arguments.len() >= 10 {
            self.enum_word(9, ARC_LINES, ArcLineType::Normal)?
        } else {
            ArcLineType::Normal
        };
        let smoothness = if self.arguments.len() == 11 {
            self.float(10).map(|value| value.max(1.0))
        } else {
            None
        };
        let (
            Some(start),
            Some(end),
            Some(start_x),
            Some(end_x),
            Some(start_y),
            Some(end_y),
            Some(color),
            Some(effect),
        ) = (start, end, start_x, end_x, start_y, end_y, color, effect)
        else {
            return Ok(None);
        };
        let (timing, end_timing) = if line_type == ArcLineType::Normal {
            self.ordered_times(start, end)
        } else {
            (start, end)
        };
        let taps = self.arc_children(timing.min(end_timing), timing.max(end_timing));
        Ok(Some(ParsedEvent::Arc(
            ArcSpec {
                timing,
                end_timing,
                start_position: [start_x, start_y],
                end_position: [end_x, end_y],
                curve,
                color,
                plugin_color,
                plugin_curve,
                effect: effect.to_owned(),
                line_type,
                smoothness,
            },
            taps,
        )))
    }

    fn arc_children(&mut self, start: ChartTimeMs, end: ChartTimeMs) -> Vec<ChartTimeMs> {
        let mut taps = Vec::new();
        if let Some(children) = &self.syntax.children {
            for &index in &children.items {
                let syntax = &self.document.events[index];
                match self.parsed.items[index].as_ref() {
                    Some(ParsedEvent::ArcTap(time)) if (start..=end).contains(time) => {
                        taps.push(*time);
                    }
                    Some(ParsedEvent::ArcTap(_)) => self.warn(
                        DiagnosticKind::OutOfRange,
                        syntax.arguments[0].position,
                        "ArcTap is outside its parent arc",
                    ),
                    Some(_) => self.warn(
                        DiagnosticKind::UnexpectedChild,
                        syntax.position(),
                        "arc accepts only ArcTap children",
                    ),
                    None => {}
                }
            }
        }
        taps
    }

    fn read_arc_tap(&mut self) -> Result<Option<ParsedEvent>, Diagnostic> {
        self.reject_children();
        self.reject_block()?;
        if !self.exact_arguments(1) {
            return Ok(None);
        }
        Ok(self.time(0).map(ParsedEvent::ArcTap))
    }

    fn read_group(&mut self) -> Result<Option<ParsedEvent>, Diagnostic> {
        self.reject_children();
        if self.arguments.len() > 1 {
            self.warn(
                DiagnosticKind::ArgumentCount,
                self.syntax.opening.position,
                "timinggroup uses only its first argument",
            );
        }
        let attributes = if self.arguments.is_empty() {
            Some("")
        } else {
            self.word(0)
        };
        let Some(block) = &self.syntax.block else {
            return Err(read_failure(
                self.syntax.position(),
                "timinggroup requires an event block",
            ));
        };
        let mut members = Vec::new();
        for &index in &block.items {
            let position = self.document.events[index].position();
            match &self.parsed.items[index] {
                Some(ParsedEvent::Event(_) | ParsedEvent::Arc(..)) => members.push(index),
                Some(ParsedEvent::Group(..)) => {
                    self.warn(
                        DiagnosticKind::NestedTimingGroup,
                        position,
                        "nested timinggroup was moved to the root",
                    );
                    self.parsed.promoted_groups.push(index);
                }
                Some(ParsedEvent::ArcTap(_)) | None => {
                    self.warn(
                        DiagnosticKind::UnexpectedChild,
                        position,
                        "event is not a timinggroup member",
                    );
                }
            }
        }
        Ok(attributes
            .map(|text| ParsedEvent::Group(TimingGroupAttributes::from_text(text), members)))
    }

    fn read_camera(&mut self) -> Result<Option<EventKind>, Diagnostic> {
        self.reject_children();
        self.reject_block()?;
        if !self.exact_arguments(9) {
            return Ok(None);
        }
        let timing = self.time(0);
        let translation = [1, 2, 3].map(|index| self.float(index));
        let rotation = [4, 5, 6].map(|index| self.float(index));
        let easing = if let Some(key) = arco_chart::PluginKey::parse(self.syntax.arguments[7].text)
        {
            CameraEase::Plugin(key)
        } else {
            self.enum_word(7, CAMERA_EASINGS, CameraEase::Linear)?
        };
        let duration = match self.arguments[8] {
            Argument::Integer(value) => Some(f64::from(value)),
            _ => self.float(8).map(f64::from),
        };
        let (
            Some(timing),
            [Some(move_x), Some(move_y), Some(move_z)],
            [Some(rotate_x), Some(rotate_y), Some(rotate_z)],
            Some(mut duration),
        ) = (timing, translation, rotation, duration)
        else {
            return Ok(None);
        };
        if duration < 0.0 {
            self.warn(
                DiagnosticKind::OutOfRange,
                self.position(8),
                "negative camera duration was set to zero",
            );
            duration = 0.0;
        }
        Ok(Some(EventKind::Camera(Camera {
            timing,
            translation: [move_x, move_y, move_z],
            rotation: [rotate_x, rotate_y, rotate_z],
            easing,
            duration,
        })))
    }

    fn read_scene_control(&mut self) -> Result<Option<EventKind>, Diagnostic> {
        self.reject_children();
        self.reject_block()?;
        if self.arguments.len() < 2 {
            self.warn(
                DiagnosticKind::ArgumentCount,
                self.syntax.opening.position,
                "scenecontrol requires a time and action",
            );
            return Ok(None);
        }
        let (Some(timing), Some(name)) = (self.time(0), self.word(1)) else {
            return Ok(None);
        };
        if name.contains('.') && arco_chart::PluginKey::parse(name).is_none() {
            return Err(Diagnostic::error(
                DiagnosticKind::ArgumentValue,
                self.position(1),
                "Invalid SceneControl plugin key",
            ));
        }
        let mut parameters = Vec::new();
        for (index, argument) in self.arguments.iter().enumerate().skip(2) {
            parameters.push(match *argument {
                Argument::Integer(value) => SceneParameter::Integer(value),
                Argument::Float(value) => SceneParameter::Decimal(value),
                Argument::Word => {
                    SceneParameter::Word(self.syntax.arguments[index].text.to_owned())
                }
                Argument::Invalid => return Ok(None),
            });
        }
        Ok(Some(EventKind::SceneControl(SceneControl {
            timing,
            action: scene_action(name, parameters),
        })))
    }

    fn reject_children(&mut self) {
        if let Some(children) = &self.syntax.children {
            self.warn(
                DiagnosticKind::UnexpectedAttachment,
                children.position,
                format!("{} does not accept child events", self.name),
            );
        }
    }

    fn reject_block(&mut self) -> Result<(), Diagnostic> {
        if let Some(block) = &self.syntax.block {
            // The reference reports this position from the bracketed list.
            let Some(children) = &self.syntax.children else {
                return Err(read_failure(
                    block.position,
                    "the reference reader fails on this event block",
                ));
            };
            self.warn(
                DiagnosticKind::UnexpectedAttachment,
                children.position,
                format!("{} does not accept an event block", self.name),
            );
        }
        Ok(())
    }

    fn exact_arguments(&mut self, count: usize) -> bool {
        if self.arguments.len() == count {
            return true;
        }
        self.warn(
            DiagnosticKind::ArgumentCount,
            self.syntax.opening.position,
            format!("{} requires {count} arguments", self.name),
        );
        false
    }

    fn time(&mut self, index: usize) -> Option<ChartTimeMs> {
        self.integer(index).map(|time| ChartTimeMs(i64::from(time)))
    }

    fn integer(&mut self, index: usize) -> Option<i32> {
        match self.arguments[index] {
            Argument::Integer(value) => Some(value),
            Argument::Invalid => None,
            _ => {
                self.wrong_type(index, "an integer");
                None
            }
        }
    }

    fn float(&mut self, index: usize) -> Option<f32> {
        match self.arguments[index] {
            Argument::Integer(value) => Some(value as f32),
            Argument::Float(value) => Some(value),
            Argument::Invalid => None,
            _ => {
                self.wrong_type(index, "a decimal");
                None
            }
        }
    }

    fn word(&mut self, index: usize) -> Option<&'source str> {
        match self.arguments[index] {
            Argument::Word => Some(self.syntax.arguments[index].text),
            Argument::Invalid => None,
            _ => {
                self.wrong_type(index, "a word");
                None
            }
        }
    }

    fn enum_word<T: Copy>(
        &mut self,
        index: usize,
        choices: &[(&str, T)],
        fallback: T,
    ) -> Result<T, Diagnostic> {
        let word = self.word(index).ok_or_else(|| {
            read_failure(
                self.position(index),
                "the reference reader fails when this enum argument is not a word",
            )
        })?;
        if let Some(value) = choices
            .iter()
            .find_map(|&(name, value)| (word == name).then_some(value))
        {
            return Ok(value);
        }
        self.warn(
            DiagnosticKind::ArgumentValue,
            self.position(index),
            format!(
                "invalid {} argument {} value {word}, using the default",
                self.name,
                index + 1
            ),
        );
        Ok(fallback)
    }

    fn wrong_type(&mut self, index: usize, expected: &str) {
        self.warn(
            DiagnosticKind::ArgumentType,
            self.position(index),
            format!("{} argument {} requires {expected}", self.name, index + 1),
        );
    }

    fn lane(&mut self, index: usize) -> Option<GroundLane> {
        match self.arguments[index] {
            Argument::Integer(lane @ 0..=5) => Some(GroundLane::Number(lane as u8)),
            Argument::Float(position) => Some(GroundLane::Position(position)),
            Argument::Integer(_) => {
                self.warn(
                    DiagnosticKind::OutOfRange,
                    self.position(index),
                    "lane must be between 0 and 5",
                );
                None
            }
            Argument::Word => {
                self.wrong_type(index, "an integer lane or a decimal position");
                None
            }
            Argument::Invalid => None,
        }
    }

    fn ordered_times(
        &mut self,
        start: ChartTimeMs,
        end: ChartTimeMs,
    ) -> (ChartTimeMs, ChartTimeMs) {
        if end < start {
            self.warn(
                DiagnosticKind::ReversedDuration,
                self.position(1),
                format!("{} start and end times were exchanged", self.name),
            );
            (end, start)
        } else {
            (start, end)
        }
    }

    fn position(&self, index: usize) -> SourcePosition {
        self.syntax.arguments[index].position
    }

    fn warn(&mut self, kind: DiagnosticKind, position: SourcePosition, message: impl Into<String>) {
        self.diagnostics
            .push(Diagnostic::warning(kind, position, message));
    }
}

fn track_transition(name: &str, params: &[SceneParameter]) -> Option<SceneAction> {
    use SceneParameter::{Decimal, Integer, Word};
    let (duration, value, dir, mask) = match (name, params) {
        ("trackdisplay", [time, Integer(value), Word(dir), Integer(mask)]) => {
            (time, *value, dir, mask)
        }
        ("trackhide" | "trackshow", [time, Word(dir), Integer(mask)]) => {
            (time, if name == "trackhide" { 0 } else { 255 }, dir, mask)
        }
        ("trackhide" | "trackshow", [Word(dir), Integer(mask)]) => (
            &Integer(1),
            if name == "trackhide" { 0 } else { 255 },
            dir,
            mask,
        ),
        _ => return None,
    };
    let duration = match duration {
        Decimal(v) => *v,
        Integer(v) => *v as f32,
        _ => return None,
    };
    if !duration.is_finite() || duration < 0. || !matches!(*mask, 0 | 1) {
        return None;
    }
    Some(SceneAction::TrackTransition {
        duration,
        value: u8::try_from(value).ok()?,
        direction: arco_chart::TrackDirection::parse(dir)?,
        mask: *mask == 1,
    })
}

fn scene_action(name: &str, parameters: Vec<SceneParameter>) -> SceneAction {
    use SceneParameter::{Decimal, Integer};

    if let Some(action) = track_transition(name, &parameters) {
        return action;
    }
    let numeric_pair = match *parameters.as_slice() {
        [Decimal(duration), Integer(value)] => Some((duration, value)),
        [Integer(duration), Integer(value)] => Some((duration as f32, value)),
        _ => None,
    };
    match (name, parameters.as_slice()) {
        ("trackhide", []) => return SceneAction::TrackHide,
        ("trackshow", []) => return SceneAction::TrackShow,
        // Arcade-Plus preserves integer-form hidegroup as a raw scene control.
        ("hidegroup", &[Decimal(_), Integer(value)]) => {
            return SceneAction::HideGroup { enabled: value > 0 };
        }
        _ => {}
    }
    match (name, numeric_pair) {
        ("trackdisplay", Some((duration, value))) => SceneAction::TrackDisplay { duration, value },
        ("enwidencamera", Some((duration, value))) => SceneAction::EnwidenCamera {
            duration,
            enabled: value > 0,
        },
        ("enwidenlanes", Some((duration, value))) => SceneAction::EnwidenLanes {
            duration,
            enabled: value > 0,
        },
        ("redline", Some((duration, value))) if duration >= 0.0 => {
            SceneAction::Redline { duration, value }
        }
        ("arcahvdistort", Some((duration, value))) if duration >= 0.0 => {
            SceneAction::ArcahvDistort { duration, value }
        }
        ("arcahvdebris", Some((duration, value))) if duration >= 0.0 => {
            SceneAction::ArcahvDebris { duration, value }
        }
        _ => SceneAction::Unknown {
            name: name.to_owned(),
            parameters,
        },
    }
}

pub(crate) fn read_failure(position: SourcePosition, message: &str) -> Diagnostic {
    Diagnostic::error(DiagnosticKind::ReferenceReadFailure, position, message)
}
