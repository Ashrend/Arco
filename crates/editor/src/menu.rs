use std::collections::BTreeMap;

use crate::{CommandId, CommandInvocation, CommandReadContext, CommandRegistry, ParamValue};

/// Declarative context expression controlling when a radial menu node appears.
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum MenuCondition {
    Always,
    HasSelection,
    GridEnabled,
    InOperation,
    NotInOperation,
    HasProposal,
    CommandAvailable(CommandId),
    All(Vec<MenuCondition>),
    Any(Vec<MenuCondition>),
    Not(Box<MenuCondition>),
}

impl MenuCondition {
    pub fn evaluate(&self, ctx: &CommandReadContext<'_>, registry: &CommandRegistry) -> bool {
        match self {
            Self::Always => true,
            Self::HasSelection => !ctx.editor.selection().is_empty(),
            Self::GridEnabled => ctx.grid_enabled,
            Self::InOperation => ctx.editor.has_operation(),
            Self::NotInOperation => !ctx.editor.has_operation(),
            Self::HasProposal => ctx.editor.staging().is_some(),
            Self::CommandAvailable(id) => registry.availability(id, ctx).is_visible(),
            Self::All(items) => items.iter().all(|c| c.evaluate(ctx, registry)),
            Self::Any(items) => items.iter().any(|c| c.evaluate(ctx, registry)),
            Self::Not(inner) => !inner.evaluate(ctx, registry),
        }
    }
}

/// Declarative node inside a radial marking menu page.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum MenuNode {
    Item {
        label: String,
        command: Option<CommandInvocation>,
        submenu: Option<String>,
        when: MenuCondition,
    },
    /// Extension slot where Lua tools, macros, or AI shortcuts can register items dynamically.
    ExtensionSlot {
        slot_id: String,
        /// If `Some(label)`, items in this slot collapse into a single submenu button when non-empty.
        /// If `None`, items are spliced directly into the parent page.
        submenu_label: Option<String>,
    },
}

impl MenuNode {
    pub fn command(
        label: impl Into<String>,
        invocation: CommandInvocation,
        when: MenuCondition,
    ) -> Self {
        Self::Item {
            label: label.into(),
            command: Some(invocation),
            submenu: None,
            when,
        }
    }

    pub fn submenu(
        label: impl Into<String>,
        page: impl Into<String>,
        command: Option<CommandInvocation>,
        when: MenuCondition,
    ) -> Self {
        Self::Item {
            label: label.into(),
            command,
            submenu: Some(page.into()),
            when,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ResolvedMenuItem {
    pub label: String,
    pub command: Option<CommandInvocation>,
    pub submenu: Option<String>,
}

/// Data-driven radial marking menu specification with built-in Arcade-Plus v0.6.11 preset
/// and extensible slots for scripts and AI agent actions.
#[derive(Clone, Debug, Default)]
pub struct RadialMenuModel {
    pages: BTreeMap<String, Vec<MenuNode>>,
    slots: BTreeMap<String, Vec<MenuNode>>,
}

impl RadialMenuModel {
    pub const PAGE_OPERATION: &'static str = "operation";
    pub const PAGE_ROOT: &'static str = "root";
    pub const PAGE_CREATION: &'static str = "creation";
    pub const PAGE_ARC: &'static str = "arc";
    pub const PAGE_MORE_CURVES: &'static str = "more_curves";
    pub const PAGE_ARCTAP: &'static str = "arctap";

    pub const SLOT_ROOT_SCRIPTS: &'static str = "marking.root.scripts";
    pub const SLOT_ROOT_AGENT: &'static str = "marking.root.agent";
    pub const SLOT_CREATION_TOOLS: &'static str = "marking.creation.tools";

    /// Builds the default marking menu matching Arcade-Plus v0.6.11 behavior while exposing
    /// zero-cost extension slots for scripts and AI actions.
    pub fn arcade_plus_default() -> Self {
        let mut model = Self::default();

        model.set_page(
            Self::PAGE_OPERATION,
            vec![
                MenuNode::command(
                    "取消",
                    CommandInvocation::new("edit.cancel"),
                    MenuCondition::Always,
                ),
                MenuNode::command(
                    "网格线",
                    CommandInvocation::new("view.toggle_grid"),
                    MenuCondition::Always,
                ),
            ],
        );

        model.set_page(
            Self::PAGE_ROOT,
            vec![
                MenuNode::command(
                    "复制",
                    CommandInvocation::new("edit.copy"),
                    MenuCondition::CommandAvailable(CommandId::new("edit.copy")),
                ),
                MenuNode::command(
                    "剪切",
                    CommandInvocation::new("edit.cut"),
                    MenuCondition::CommandAvailable(CommandId::new("edit.cut")),
                ),
                MenuNode::command(
                    "网格线",
                    CommandInvocation::new("view.toggle_grid"),
                    MenuCondition::Always,
                ),
                MenuNode::command(
                    "删除",
                    CommandInvocation::new("edit.delete"),
                    MenuCondition::CommandAvailable(CommandId::new("edit.delete")),
                ),
                MenuNode::command(
                    "时间对齐",
                    CommandInvocation::new("edit.snap_timing"),
                    MenuCondition::CommandAvailable(CommandId::new("edit.snap_timing")),
                ),
                MenuNode::command(
                    "镜像",
                    CommandInvocation::new("edit.mirror"),
                    MenuCondition::CommandAvailable(CommandId::new("edit.mirror")),
                ),
                MenuNode::command(
                    "点立得",
                    CommandInvocation::new("tool.enable_creation"),
                    MenuCondition::Always,
                ),
                MenuNode::command(
                    "接受提议",
                    CommandInvocation::new("proposal.accept"),
                    MenuCondition::HasProposal,
                ),
                MenuNode::command(
                    "拒绝提议",
                    CommandInvocation::new("proposal.reject"),
                    MenuCondition::HasProposal,
                ),
                MenuNode::ExtensionSlot {
                    slot_id: Self::SLOT_ROOT_SCRIPTS.into(),
                    submenu_label: Some("脚本 ·".into()),
                },
                MenuNode::ExtensionSlot {
                    slot_id: Self::SLOT_ROOT_AGENT.into(),
                    submenu_label: Some("AI ·".into()),
                },
            ],
        );

        model.set_page(
            Self::PAGE_CREATION,
            vec![
                MenuNode::command(
                    "不创建",
                    CommandInvocation::new("tool.select_mode")
                        .with_arg("tool", ParamValue::String("select".into())),
                    MenuCondition::Always,
                ),
                MenuNode::command(
                    "Tap",
                    CommandInvocation::new("tool.select_mode")
                        .with_arg("tool", ParamValue::String("tap".into())),
                    MenuCondition::Always,
                ),
                MenuNode::command(
                    "Hold",
                    CommandInvocation::new("tool.select_mode")
                        .with_arg("tool", ParamValue::String("hold".into())),
                    MenuCondition::Always,
                ),
                MenuNode::submenu(
                    "Arc ·",
                    Self::PAGE_ARC,
                    Some(
                        CommandInvocation::new("tool.select_mode")
                            .with_arg("tool", ParamValue::String("arc".into())),
                    ),
                    MenuCondition::Always,
                ),
                MenuNode::submenu(
                    "ArcTap ·",
                    Self::PAGE_ARCTAP,
                    Some(
                        CommandInvocation::new("tool.select_mode")
                            .with_arg("tool", ParamValue::String("arctap".into())),
                    ),
                    MenuCondition::Always,
                ),
                MenuNode::command(
                    "退出",
                    CommandInvocation::new("tool.toggle_creation"),
                    MenuCondition::Always,
                ),
                MenuNode::command(
                    "网格线",
                    CommandInvocation::new("view.toggle_grid"),
                    MenuCondition::Always,
                ),
                MenuNode::command(
                    "删除",
                    CommandInvocation::new("edit.delete"),
                    MenuCondition::HasSelection,
                ),
                MenuNode::ExtensionSlot {
                    slot_id: Self::SLOT_CREATION_TOOLS.into(),
                    submenu_label: None,
                },
            ],
        );

        model.set_page(
            Self::PAGE_ARC,
            vec![
                MenuNode::command(
                    "切换虚实",
                    CommandInvocation::new("tool.arc.toggle_line"),
                    MenuCondition::Always,
                ),
                MenuNode::submenu(
                    "更多类型 ·",
                    Self::PAGE_MORE_CURVES,
                    None,
                    MenuCondition::Always,
                ),
                MenuNode::command(
                    "切换颜色",
                    CommandInvocation::new("tool.arc.toggle_color"),
                    MenuCondition::Always,
                ),
                MenuNode::command(
                    "B",
                    CommandInvocation::new("tool.arc.set_curve")
                        .with_arg("curve", ParamValue::String("b".into())),
                    MenuCondition::Always,
                ),
                MenuNode::command(
                    "So",
                    CommandInvocation::new("tool.arc.set_curve")
                        .with_arg("curve", ParamValue::String("so".into())),
                    MenuCondition::Always,
                ),
                MenuNode::command(
                    "Si",
                    CommandInvocation::new("tool.arc.set_curve")
                        .with_arg("curve", ParamValue::String("si".into())),
                    MenuCondition::Always,
                ),
                MenuNode::command(
                    "S",
                    CommandInvocation::new("tool.arc.set_curve")
                        .with_arg("curve", ParamValue::String("s".into())),
                    MenuCondition::Always,
                ),
            ],
        );

        model.set_page(
            Self::PAGE_MORE_CURVES,
            vec![
                MenuNode::command(
                    "SiSi",
                    CommandInvocation::new("tool.arc.set_curve")
                        .with_arg("curve", ParamValue::String("sisi".into())),
                    MenuCondition::Always,
                ),
                MenuNode::command(
                    "SiSo",
                    CommandInvocation::new("tool.arc.set_curve")
                        .with_arg("curve", ParamValue::String("siso".into())),
                    MenuCondition::Always,
                ),
                MenuNode::command(
                    "SoSi",
                    CommandInvocation::new("tool.arc.set_curve")
                        .with_arg("curve", ParamValue::String("sosi".into())),
                    MenuCondition::Always,
                ),
                MenuNode::command(
                    "SoSo",
                    CommandInvocation::new("tool.arc.set_curve")
                        .with_arg("curve", ParamValue::String("soso".into())),
                    MenuCondition::Always,
                ),
            ],
        );

        model.set_page(
            Self::PAGE_ARCTAP,
            vec![
                MenuNode::command(
                    "加在 Arc 上",
                    CommandInvocation::new("tool.arctap.set_standalone")
                        .with_arg("standalone", ParamValue::Bool(false)),
                    MenuCondition::Always,
                ),
                MenuNode::command(
                    "单独创建",
                    CommandInvocation::new("tool.arctap.set_standalone")
                        .with_arg("standalone", ParamValue::Bool(true)),
                    MenuCondition::Always,
                ),
            ],
        );

        model
    }

    pub fn set_page(&mut self, page_id: impl Into<String>, nodes: Vec<MenuNode>) {
        self.pages.insert(page_id.into(), nodes);
    }

    pub fn register_slot_item(&mut self, slot_id: impl Into<String>, node: MenuNode) {
        self.slots.entry(slot_id.into()).or_default().push(node);
    }

    pub fn clear_slot(&mut self, slot_id: &str) {
        self.slots.remove(slot_id);
    }

    /// Resolves a page ID (or dynamic slot submenu page `slot:<slot_id>`) against the current context.
    pub fn resolve(
        &self,
        page_id: &str,
        ctx: &CommandReadContext<'_>,
        registry: &CommandRegistry,
    ) -> Vec<ResolvedMenuItem> {
        let effective_page = if ctx.editor.has_operation() {
            Self::PAGE_OPERATION
        } else {
            page_id
        };

        let nodes = if let Some(slot_id) = effective_page.strip_prefix("slot:") {
            self.slots.get(slot_id)
        } else {
            self.pages.get(effective_page)
        };
        let Some(nodes) = nodes else {
            return Vec::new();
        };

        let mut resolved = Vec::new();
        for node in nodes {
            match node {
                MenuNode::Item {
                    label,
                    command,
                    submenu,
                    when,
                } => {
                    if when.evaluate(ctx, registry) {
                        resolved.push(ResolvedMenuItem {
                            label: label.clone(),
                            command: command.clone(),
                            submenu: submenu.clone(),
                        });
                    }
                }
                MenuNode::ExtensionSlot {
                    slot_id,
                    submenu_label,
                } => {
                    let slot_items = self.resolve_slot(slot_id, ctx, registry);
                    if slot_items.is_empty() {
                        continue;
                    }
                    if let Some(label) = submenu_label {
                        resolved.push(ResolvedMenuItem {
                            label: label.clone(),
                            command: None,
                            submenu: Some(format!("slot:{slot_id}")),
                        });
                    } else {
                        resolved.extend(slot_items);
                    }
                }
            }
        }
        resolved
    }

    fn resolve_slot(
        &self,
        slot_id: &str,
        ctx: &CommandReadContext<'_>,
        registry: &CommandRegistry,
    ) -> Vec<ResolvedMenuItem> {
        let Some(nodes) = self.slots.get(slot_id) else {
            return Vec::new();
        };
        nodes
            .iter()
            .filter_map(|node| match node {
                MenuNode::Item {
                    label,
                    command,
                    submenu,
                    when,
                } if when.evaluate(ctx, registry) => Some(ResolvedMenuItem {
                    label: label.clone(),
                    command: command.clone(),
                    submenu: submenu.clone(),
                }),
                _ => None,
            })
            .collect()
    }
}
