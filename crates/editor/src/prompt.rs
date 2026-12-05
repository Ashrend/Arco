use arcade_chart::{ChartTimeMs, EventId};

use crate::{CommandId, Pointer};

/// What kind of interactive viewport pick a prompt step requests.
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum PromptKind {
    /// Pick a snapped ground time on the track.
    Timing,
    /// Pick a 2D spatial coordinate on the vertical wall.
    /// When `wall_time` is `None`, reuses the most recently picked timing (or falls back to cursor time).
    Position { wall_time: Option<ChartTimeMs> },
    /// Pick an existing note/event in the viewport.
    Note,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PromptStep {
    pub name: String,
    pub label: String,
    pub kind: PromptKind,
}

impl PromptStep {
    pub fn timing(name: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            label: label.into(),
            kind: PromptKind::Timing,
        }
    }

    pub fn position(
        name: impl Into<String>,
        label: impl Into<String>,
        wall_time: Option<ChartTimeMs>,
    ) -> Self {
        Self {
            name: name.into(),
            label: label.into(),
            kind: PromptKind::Position { wall_time },
        }
    }

    pub fn note(name: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            label: label.into(),
            kind: PromptKind::Note,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum PromptValue {
    Timing(ChartTimeMs),
    Position([f32; 2]),
    Note(EventId),
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct CompletedPrompt {
    pub command_id: CommandId,
    pub initial_selection: Vec<EventId>,
    pub values: Vec<(String, PromptValue)>,
}

/// Active multi-step interactive viewport capture session (powers Lua `AsyncEditing` and custom tools).
#[derive(Clone, Debug)]
pub struct InteractivePrompt {
    command_id: CommandId,
    initial_selection: Vec<EventId>,
    steps: Vec<PromptStep>,
    collected: Vec<(String, PromptValue)>,
    last_timing: Option<ChartTimeMs>,
}

impl InteractivePrompt {
    pub fn new(
        command_id: CommandId,
        initial_selection: Vec<EventId>,
        steps: Vec<PromptStep>,
        fallback_time: Option<ChartTimeMs>,
    ) -> Option<Self> {
        if steps.is_empty() {
            return None;
        }
        Some(Self {
            command_id,
            initial_selection,
            steps,
            collected: Vec::new(),
            last_timing: fallback_time,
        })
    }

    pub fn command_id(&self) -> &CommandId {
        &self.command_id
    }

    pub fn current_step(&self) -> Option<&PromptStep> {
        self.steps.get(self.collected.len())
    }

    pub fn step_index(&self) -> usize {
        self.collected.len()
    }

    pub fn total_steps(&self) -> usize {
        self.steps.len()
    }

    pub fn wall_time(&self) -> Option<ChartTimeMs> {
        match self.current_step()?.kind {
            PromptKind::Position { wall_time } => wall_time.or(self.last_timing),
            PromptKind::Timing | PromptKind::Note => None,
        }
    }

    pub fn shows_track_cursor(&self) -> bool {
        matches!(
            self.current_step().map(|s| &s.kind),
            Some(PromptKind::Timing)
        )
    }

    /// Attempts to capture the current step from `pointer`.
    /// Returns `Some(CompletedPrompt)` once all steps have been captured.
    pub fn accept_click(&mut self, pointer: Pointer) -> Option<CompletedPrompt> {
        let step = self.current_step()?.clone();
        let value = match step.kind {
            PromptKind::Timing => {
                let time = pointer.ground?.time;
                self.last_timing = Some(time);
                PromptValue::Timing(time)
            }
            PromptKind::Position { .. } => PromptValue::Position(pointer.coordinates?),
            PromptKind::Note => PromptValue::Note(pointer.note?),
        };
        self.collected.push((step.name, value));
        if self.collected.len() == self.steps.len() {
            Some(CompletedPrompt {
                command_id: self.command_id.clone(),
                initial_selection: std::mem::take(&mut self.initial_selection),
                values: std::mem::take(&mut self.collected),
            })
        } else {
            None
        }
    }
}
