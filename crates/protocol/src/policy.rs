use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// Permission mode controlling what mutations an external AI Agent (via MCP) may perform.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentPermissionMode {
    /// Agent may inspect, analyze spatial layout/occlusion, and capture preview frames only.
    ReadOnly,
    /// Default mode: Agent stages edits into `StagingOverlay` (Ghost preview) for user review.
    /// Direct chart commits and self-approval of proposals are blocked.
    #[default]
    ProposeOnly,
    /// Agent may commit transactions directly (each transaction remains 1-step Undoable).
    FullEdit,
}

impl AgentPermissionMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ReadOnly => "read_only",
            Self::ProposeOnly => "propose_only",
            Self::FullEdit => "full_edit",
        }
    }

    pub const fn label_zh(self) -> &'static str {
        match self {
            Self::ReadOnly => "只读",
            Self::ProposeOnly => "仅提案 (默认)",
            Self::FullEdit => "直接编辑",
        }
    }

    pub const fn can_propose(self) -> bool {
        matches!(self, Self::ProposeOnly | Self::FullEdit)
    }

    pub const fn can_commit(self) -> bool {
        matches!(self, Self::FullEdit)
    }
}

impl fmt::Display for AgentPermissionMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for AgentPermissionMode {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "read_only" | "readonly" | "read" | "ro" => Ok(Self::ReadOnly),
            "propose_only" | "propose" | "staging" | "preview" | "default" => Ok(Self::ProposeOnly),
            "full_edit" | "fulledit" | "full" | "edit" | "rw" => Ok(Self::FullEdit),
            other => Err(format!(
                "无效的 Agent 权限模式: {other}（可选: readonly / propose / full）"
            )),
        }
    }
}
