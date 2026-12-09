use std::collections::{BTreeMap, BTreeSet};

use crate::{
    CommandArgs, CommandId, CommandInvocation, CommandReadContext, CommandRegistry, ParamValue,
};

/// Declarative context expression controlling when a radial menu node appears.
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum MenuCondition {
    Always,
    HasSelection,
    NoSelection,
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
            Self::NoSelection => ctx.editor.selection().is_empty(),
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
    pub id: String,
    pub direction: Option<u8>,
    pub label: String,
    pub command: Option<CommandInvocation>,
    pub submenu: Option<String>,
    pub script: Option<MenuScript>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum MenuLayout {
    #[default]
    Automatic,
    Fixed,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MenuScript {
    pub file: String,
    pub tool: String,
    #[cfg_attr(feature = "serde", serde(default))]
    pub args: CommandArgs,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MenuEntry {
    pub id: String,
    #[cfg_attr(feature = "serde", serde(default))]
    pub direction: Option<u8>,
    pub node: MenuNode,
    #[cfg_attr(feature = "serde", serde(default))]
    pub script: Option<MenuScript>,
}

#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MenuPage {
    pub title: String,
    pub layout: MenuLayout,
    pub entries: Vec<MenuEntry>,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct RadialMenuProfile {
    pub version: u32,
    /// Ordinary, creation and operation entry points, in that order.
    pub entries: [String; 3],
    #[cfg_attr(feature = "serde", serde(deserialize_with = "deserialize_pages"))]
    pub pages: BTreeMap<String, MenuPage>,
}

#[cfg(feature = "serde")]
fn deserialize_pages<'de, D>(deserializer: D) -> Result<BTreeMap<String, MenuPage>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de::{Error, MapAccess, Visitor};

    struct Pages;
    impl<'de> Visitor<'de> for Pages {
        type Value = BTreeMap<String, MenuPage>;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("radial menu pages keyed by unique identifiers")
        }

        fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
            let mut pages = BTreeMap::new();
            while let Some((id, page)) = map.next_entry::<String, MenuPage>()? {
                if pages.contains_key(&id) {
                    return Err(M::Error::custom(format!("重复的页面 ID {id}")));
                }
                pages.insert(id, page);
            }
            Ok(pages)
        }
    }
    deserializer.deserialize_map(Pages)
}

impl Default for RadialMenuProfile {
    fn default() -> Self {
        Self {
            version: 1,
            entries: ["root".into(), "creation".into(), "operation".into()],
            pages: BTreeMap::new(),
        }
    }
}

impl RadialMenuProfile {
    pub fn validate(&self) -> Result<(), String> {
        if self.version != 1 {
            return Err(format!("不支持的轮盘配置版本 {}", self.version));
        }
        for entry in &self.entries {
            if !self.pages.contains_key(entry) {
                return Err(format!("入口引用不存在的页面 {entry}"));
            }
        }
        let operation = &self.pages[&self.entries[2]];
        if !operation.entries.iter().any(|entry| matches!(&entry.node,
            MenuNode::Item { command: Some(command), submenu: None, when: MenuCondition::Always, .. }
                if command.id.as_str() == "edit.cancel"))
        {
            return Err("操作中入口必须包含始终显示的取消命令".into());
        }
        let mut ids = BTreeSet::new();
        let mut incoming: BTreeMap<_, usize> =
            self.pages.keys().map(|id| (id.as_str(), 0)).collect();
        for (id, page) in &self.pages {
            if id.trim().is_empty()
                || id.starts_with("slot:")
                || page.title.trim().is_empty()
                || page.entries.len() > 12
            {
                return Err(format!("页面 {id} 的名称或条目数量无效（每页最多 12 项）"));
            }
            let mut directions = BTreeSet::new();
            for entry in &page.entries {
                let fail = |detail: &str| format!("{} / {} · {detail}", page.title, entry.id);
                if entry.id.trim().is_empty()
                    || entry.id.starts_with("slot:")
                    || !ids.insert(&entry.id)
                {
                    return Err(fail("菜单项 ID 为空或重复"));
                }
                if page.layout == MenuLayout::Fixed
                    && !entry
                        .direction
                        .is_some_and(|index| index < 8 && directions.insert(index))
                {
                    return Err(fail("需要一个未占用的方向"));
                }
                match &entry.node {
                    MenuNode::Item {
                        label,
                        command,
                        submenu,
                        ..
                    } => {
                        if label.trim().is_empty()
                            || (entry.script.is_none() && command.is_none() && submenu.is_none())
                        {
                            return Err(fail("需要名称和命令、脚本或子菜单"));
                        }
                        if let Some(script) = &entry.script
                            && (command.is_some()
                                || submenu.is_some()
                                || script.tool.trim().is_empty()
                                || script.file.contains(['/', '\\', ':'])
                                || !script.file.ends_with(".lua"))
                        {
                            return Err(fail("脚本引用需要文件名和工具名"));
                        }
                        if let Some(submenu) = submenu {
                            let Some(count) = incoming.get_mut(submenu.as_str()) else {
                                return Err(fail("子菜单不存在"));
                            };
                            *count += 1;
                            if command
                                .as_ref()
                                .is_some_and(|cmd| !cmd.id.is_creation_choice())
                            {
                                return Err(fail("进入子菜单时只可选择创建工具"));
                            }
                        }
                    }
                    MenuNode::ExtensionSlot {
                        slot_id,
                        submenu_label,
                    } => {
                        if !matches!(
                            slot_id.as_str(),
                            RadialMenuModel::SLOT_ROOT_SCRIPTS
                                | RadialMenuModel::SLOT_ROOT_AGENT
                                | RadialMenuModel::SLOT_CREATION_TOOLS
                        ) || entry.script.is_some()
                            || (page.layout == MenuLayout::Fixed && submenu_label.is_none())
                            || submenu_label
                                .as_ref()
                                .is_some_and(|label| label.trim().is_empty())
                        {
                            return Err(fail("扩展槽无效，固定方向下请使用具名子菜单"));
                        }
                    }
                }
            }
        }
        // Remove incoming edges from each reachable zero-indegree page, including unused pages.
        let mut ready: Vec<_> = incoming
            .iter()
            .filter(|(_, count)| **count == 0)
            .map(|(id, _)| *id)
            .collect();
        while let Some(id) = ready.pop() {
            incoming.remove(id);
            for entry in &self.pages[id].entries {
                if let MenuNode::Item {
                    submenu: Some(child),
                    ..
                } = &entry.node
                {
                    let count = incoming
                        .get_mut(child.as_str())
                        .expect("validated submenu edge");
                    *count -= 1;
                    if *count == 0 {
                        ready.push(child);
                    }
                }
            }
        }
        if let Some((id, _)) = incoming.first_key_value() {
            return Err(format!("页面 {} 的子菜单形成循环", self.pages[*id].title));
        }
        Ok(())
    }
}

fn arctap_mode(standalone: bool) -> MenuNode {
    MenuNode::command(
        if standalone {
            "单 ArcTap"
        } else {
            "附着 ArcTap"
        },
        CommandInvocation::new("tool.arctap.set_standalone")
            .with_arg("standalone", ParamValue::Bool(standalone)),
        MenuCondition::Always,
    )
}

/// Data-driven radial marking menu specification with built-in Arcade-Plus v0.6.11 preset
/// and extensible slots for scripts and AI agent actions.
#[derive(Clone, Debug, Default)]
pub struct RadialMenuModel {
    profile: RadialMenuProfile,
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
    pub const ROOT_SCRIPTS_LABEL: &'static str = "外置工具 ·";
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
                MenuNode::command(
                    "镜像",
                    CommandInvocation::new("edit.mirror"),
                    MenuCondition::CommandAvailable(CommandId::new("edit.mirror")),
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
                    submenu_label: Some(Self::ROOT_SCRIPTS_LABEL.into()),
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
                arctap_mode(true),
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

        // Keep the IDs of the existing entries after inserting the new choice.
        model
            .profile
            .pages
            .get_mut(Self::PAGE_CREATION)
            .unwrap()
            .entries
            .insert(
                5,
                MenuEntry {
                    id: "creation.attached-arctap".into(),
                    direction: None,
                    node: arctap_mode(false),
                    script: None,
                },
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
            vec![arctap_mode(false), arctap_mode(true)],
        );

        model
    }

    pub fn set_page(&mut self, page_id: impl Into<String>, nodes: Vec<MenuNode>) {
        let page_id = page_id.into();
        let title = match page_id.as_str() {
            Self::PAGE_ROOT => "普通",
            Self::PAGE_CREATION => "点立得",
            Self::PAGE_OPERATION => "操作中",
            Self::PAGE_ARC => "Arc",
            Self::PAGE_ARCTAP => "ArcTap",
            Self::PAGE_MORE_CURVES => "更多类型",
            _ => &page_id,
        }
        .to_owned();
        let entries = nodes
            .into_iter()
            .enumerate()
            .map(|(index, node)| MenuEntry {
                id: format!("{page_id}.{index}"),
                direction: None,
                node,
                script: None,
            })
            .collect();
        self.profile.pages.insert(
            page_id,
            MenuPage {
                title,
                layout: MenuLayout::Automatic,
                entries,
            },
        );
    }

    pub fn profile(&self) -> &RadialMenuProfile {
        &self.profile
    }

    pub fn set_profile(&mut self, profile: RadialMenuProfile) {
        self.profile = profile;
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
            &self.profile.entries[2]
        } else {
            page_id
        };
        self.resolve_page(effective_page, ctx, registry)
    }

    pub fn resolve_page(
        &self,
        page_id: &str,
        ctx: &CommandReadContext<'_>,
        registry: &CommandRegistry,
    ) -> Vec<ResolvedMenuItem> {
        if let Some(slot) = page_id.strip_prefix("slot:") {
            let (id, page) = slot.split_once('@').map_or((slot, 0), |(id, page)| {
                (id, page.parse::<usize>().unwrap_or_default())
            });
            return slot_page(id, page, self.resolve_slot(id, ctx, registry));
        }
        let Some(page) = self.profile.pages.get(page_id) else {
            return Vec::new();
        };
        let mut resolved = Vec::new();
        for entry in &page.entries {
            let direction = (page.layout == MenuLayout::Fixed)
                .then_some(entry.direction)
                .flatten();
            match &entry.node {
                MenuNode::Item {
                    label,
                    command,
                    submenu,
                    when,
                } => {
                    if when.evaluate(ctx, registry) {
                        resolved.push(ResolvedMenuItem {
                            id: entry.id.clone(),
                            direction,
                            label: label.clone(),
                            command: command.clone(),
                            submenu: submenu.clone(),
                            script: entry.script.clone(),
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
                            id: entry.id.clone(),
                            direction,
                            label: label.clone(),
                            command: None,
                            submenu: Some(format!("slot:{slot_id}")),
                            script: None,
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
            .enumerate()
            .filter_map(|(index, node)| match node {
                MenuNode::Item {
                    label,
                    command,
                    submenu,
                    when,
                } if when.evaluate(ctx, registry) => Some(ResolvedMenuItem {
                    id: format!("slot:{slot_id}.{index}"),
                    direction: None,
                    label: label.clone(),
                    command: command.clone(),
                    submenu: submenu.clone(),
                    script: None,
                }),
                _ => None,
            })
            .collect()
    }
}

fn slot_page(id: &str, page: usize, items: Vec<ResolvedMenuItem>) -> Vec<ResolvedMenuItem> {
    if items.len() <= 12 {
        return items;
    }
    const PAGE_SIZE: usize = 10;
    let pages = items.len().div_ceil(PAGE_SIZE);
    let page = page.min(pages - 1);
    let mut visible: Vec<_> = items
        .into_iter()
        .skip(page * PAGE_SIZE)
        .take(PAGE_SIZE)
        .collect();
    for (label, target) in [
        ("上一页 ·", page.checked_sub(1)),
        ("下一页 ·", (page + 1 < pages).then_some(page + 1)),
    ] {
        if let Some(target) = target {
            visible.push(ResolvedMenuItem {
                id: format!("slot:{id}@{target}"),
                direction: None,
                label: label.into(),
                command: None,
                submenu: Some(format!("slot:{id}@{target}")),
                script: None,
            });
        }
    }
    visible
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Editor;
    use arco_chart::Chart;

    #[test]
    fn arctap_modes_are_direct_creation_choices_and_can_enter_a_submenu() {
        let mut profile = RadialMenuModel::arcade_plus_default().profile;
        for page in [RadialMenuModel::PAGE_CREATION, RadialMenuModel::PAGE_ARCTAP] {
            let entries = &profile.pages[page].entries;
            assert!(entries.len() <= 10);
            for (label, standalone) in [("单 ArcTap", true), ("附着 ArcTap", false)] {
                assert!(entries.iter().any(|entry| matches!(&entry.node,
                    MenuNode::Item { label: title, command: Some(cmd), submenu: None, .. }
                    if title == label && cmd.id.as_str() == "tool.arctap.set_standalone"
                        && cmd.args.get("standalone") == Some(&ParamValue::Bool(standalone))
                )));
            }
        }
        let named = MenuNode::submenu(
            "单 ArcTap",
            RadialMenuModel::PAGE_ARCTAP,
            Some(
                CommandInvocation::new("tool.arctap.set_standalone")
                    .with_arg("standalone", ParamValue::Bool(true)),
            ),
            MenuCondition::Always,
        );
        profile
            .pages
            .get_mut(RadialMenuModel::PAGE_ROOT)
            .unwrap()
            .entries[0]
            .node = named;
        assert!(profile.validate().is_ok());
    }

    #[test]
    fn profile_rejects_cycles_duplicate_ids_and_missing_operation_cancel() {
        let default = RadialMenuModel::arcade_plus_default().profile;
        assert!(default.validate().is_ok());

        let mut bad = default.clone();
        bad.pages.get_mut("operation").unwrap().entries.remove(0);
        assert!(bad.validate().unwrap_err().contains("取消"));

        let mut bad = default.clone();
        let duplicate = bad.pages["root"].entries[0].id.clone();
        bad.pages.get_mut("creation").unwrap().entries[0].id = duplicate;
        assert!(bad.validate().unwrap_err().contains("重复"));

        let mut bad = default.clone();
        let page = bad.pages.get_mut("arc").unwrap();
        page.entries[1].node = MenuNode::submenu("返回根菜单", "arc", None, MenuCondition::Always);
        assert!(bad.validate().unwrap_err().contains("循环"));
        bad.pages.get_mut("arc").unwrap().entries[1].node =
            MenuNode::submenu("缺失页面", "missing", None, MenuCondition::Always);
        assert!(bad.validate().unwrap_err().contains("不存在"));

        let mut bad = default;
        let page = bad.pages.get_mut("operation").unwrap();
        page.layout = MenuLayout::Fixed;
        for item in &mut page.entries {
            item.direction = Some(1);
        }
        assert!(bad.validate().unwrap_err().contains("方向"));
    }

    #[cfg(feature = "serde")]
    #[test]
    fn profile_json_rejects_duplicate_page_keys() {
        let profile = RadialMenuModel::arcade_plus_default().profile;
        let json = serde_json::to_string(&profile).unwrap();
        assert_eq!(
            serde_json::from_str::<RadialMenuProfile>(&json).unwrap(),
            profile
        );
        let page = serde_json::to_string(&profile.pages["root"]).unwrap();
        let duplicate = json.replacen("\"pages\":{", &format!("\"pages\":{{\"root\":{page},"), 1);
        assert!(
            serde_json::from_str::<RadialMenuProfile>(&duplicate)
                .unwrap_err()
                .to_string()
                .contains("重复的页面 ID")
        );
    }

    #[test]
    fn fixed_directions_survive_visibility_and_script_pages_keep_every_tool() {
        let mut model = RadialMenuModel::arcade_plus_default();
        let operation = model.profile.pages.get_mut("operation").unwrap();
        operation.layout = MenuLayout::Fixed;
        operation.entries[0].direction = Some(0);
        operation.entries[1].direction = Some(6);
        operation.entries[1].node = MenuNode::command(
            "网格线",
            CommandInvocation::new("view.toggle_grid"),
            MenuCondition::GridEnabled,
        );
        let editor = Editor::new(Chart::default());
        let mut context = CommandReadContext {
            editor: &editor,
            grid_enabled: false,
            grid_density: 4.,
        };
        let registry = CommandRegistry::with_builtins();
        let hidden = model.resolve_page("operation", &context, &registry);
        context.grid_enabled = true;
        let shown = model.resolve_page("operation", &context, &registry);
        assert_eq!(hidden[0].id, shown[0].id);
        assert_eq!(hidden[0].direction, Some(0));
        assert_eq!(shown[1].direction, Some(6));

        for i in 0..23 {
            model.register_slot_item(
                RadialMenuModel::SLOT_ROOT_SCRIPTS,
                MenuNode::command(
                    format!("工具 {i}"),
                    CommandInvocation::new(format!("script.{i}")),
                    MenuCondition::Always,
                ),
            );
        }
        let id = RadialMenuModel::SLOT_ROOT_SCRIPTS;
        let mut items = Vec::new();
        for page in 0..3 {
            let page = model.resolve_page(&format!("slot:{id}@{page}"), &context, &registry);
            assert!(page.len() <= 12);
            items.extend(
                page.into_iter()
                    .filter_map(|item| item.command.map(|command| command.id)),
            );
        }
        assert_eq!(items.len(), 23);
        assert_eq!(items[22].as_str(), "script.22");
    }
}
