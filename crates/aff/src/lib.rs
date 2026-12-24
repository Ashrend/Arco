//! In-memory Arcade-Plus AFF decoding and encoding.

mod decode;
mod encode;
mod event;
mod number;
mod syntax;
mod text;
mod vocabulary;

use std::fmt;

use arco_chart::Chart;

pub use decode::decode;
pub use encode::{encode, encode_statement, has_extensions, has_plugin_colors, plugin_colors};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SortMode {
    #[default]
    Timing,
    Type,
}

/// One-based AFF source coordinates.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct SourcePosition {
    pub line: usize,
    pub column: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Severity {
    Warning,
    Error,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiagnosticKind {
    MalformedHeader,
    DuplicateHeader,
    InvalidHeaderValue,
    UnrecognizedToken,
    UnexpectedToken,
    UnexpectedAttachment,
    UnknownEvent,
    ArgumentCount,
    ArgumentType,
    ArgumentValue,
    OutOfRange,
    ReversedDuration,
    UnexpectedChild,
    NestedTimingGroup,
    ReferenceReadFailure,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub kind: DiagnosticKind,
    pub position: SourcePosition,
    pub message: String,
    /// The offending metadata line, when the diagnostic describes an AFF header.
    pub header: Option<String>,
}

impl Diagnostic {
    fn warning(kind: DiagnosticKind, position: SourcePosition, message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Warning,
            kind,
            position,
            message: message.into(),
            header: None,
        }
    }

    fn error(kind: DiagnosticKind, position: SourcePosition, message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Error,
            kind,
            position,
            message: message.into(),
            header: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DecodedChart {
    pub chart: Chart,
    pub warnings: Vec<Diagnostic>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DecodeErrorKind {
    Syntax,
    Read,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecodeError {
    pub kind: DecodeErrorKind,
    pub diagnostics: Vec<Diagnostic>,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(error) = self
            .diagnostics
            .iter()
            .find(|item| item.severity == Severity::Error)
        {
            write!(
                formatter,
                "{}:{}: {}",
                error.position.line, error.position.column, error.message
            )
        } else {
            formatter.write_str("AFF read failed")
        }
    }
}

impl std::error::Error for DecodeError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EncodeError {
    pub field: &'static str,
}

impl fmt::Display for EncodeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "invalid AFF value for {}", self.field)
    }
}

impl std::error::Error for EncodeError {}
