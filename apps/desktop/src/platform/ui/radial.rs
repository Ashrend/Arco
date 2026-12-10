use arco_presentation::ui::i18n::{self, Text};
mod view;

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs,
    time::{Duration, Instant},
};

use arco_chart::{Chart, ChartTimeMs, EventKind, GroundLane, Tap};
use arco_editor::{
    Availability, CommandArgs, CommandCategory, CommandExecContext, CommandInvocation,
    CommandReadContext, Editor, MenuCondition, MenuEntry, MenuLayout, MenuNode, MenuPage,
    MenuScript, ParamSpec, ParamType, ParamValue, RadialMenuModel, RadialMenuProfile,
    ResolvedMenuItem, Tool, TransferMode,
};
use arco_presentation::ui::{Action, FontLocale, RadialAction, RadialField};

use super::ViewportWindow;
use crate::{
    platform::{
        project_commands::invalid,
        radial_menu::{MenuBinding, MenuCommand, MenuItem, parameter_choices},
    },
    project::{ProjectResult, write_atomic},
};

const SLOT_CHOICES: [(&str, &str); 3] = [
    (
        RadialMenuModel::ROOT_SCRIPTS_LABEL,
        RadialMenuModel::SLOT_ROOT_SCRIPTS,
    ),
    ("AI ·", RadialMenuModel::SLOT_ROOT_AGENT),
    ("创建工具 ·", RadialMenuModel::SLOT_CREATION_TOOLS),
];
const CONDITIONS: [(Text, MenuCondition); 5] = [
    (Text::Always, MenuCondition::Always),
    (Text::WithSelection, MenuCondition::HasSelection),
    (Text::NoSelection, MenuCondition::NoSelection),
    (Text::GridEnabled, MenuCondition::GridEnabled),
    (Text::PendingProposal, MenuCondition::HasProposal),
];
const DIRECTIONS: [&str; 8] = ["上", "右上", "右", "右下", "下", "左下", "左", "左上"];
const PICKER_ROWS: usize = 8;
const SECTOR_DRAG_THRESHOLD: f32 = 8.;
const SECTOR_DOUBLE_CLICK: Duration = Duration::from_millis(400);
const PARAM_ROWS: usize = 2;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum PickerCategory {
    #[default]
    All,
    Editing,
    Creation,
    External,
    Submenus,
}

impl PickerCategory {
    const ALL: [(Self, Text); 5] = [
        (Self::All, Text::AllFunctions),
        (Self::Editing, Text::CommonEditing),
        (Self::Creation, Text::CreationAndTools),
        (Self::External, Text::ExternalTools),
        (Self::Submenus, Text::SubmenusAndExtensions),
    ];

    fn accepts(self, category: CommandCategory) -> bool {
        self == Self::All
            || self
                == match category {
                    CommandCategory::Create | CommandCategory::Tool => Self::Creation,
                    CommandCategory::Script => Self::External,
                    _ => Self::Editing,
                }
    }
}

#[derive(Clone, Copy)]
enum Picker {
    Commands { replace: bool, enter: bool },
    Pages { link: bool },
    MoveItem,
    Slots,
}

enum Choice {
    Command(MenuCommand),
    Page(String),
    Slot(usize),
    NewPage,
    Link,
}

impl Choice {
    fn text<'a>(&'a self, draft: &'a RadialDraft, locale: FontLocale) -> (&'a str, &'a str) {
        match self {
            Self::Command(command) => (
                command.display_label(&command.label, locale),
                command.display_label(&command.description, locale),
            ),
            Self::Page(id) => (page_title(id, &draft.profile.pages[id].title, locale), ""),
            Self::Slot(index) => (
                i18n::builtin(SLOT_CHOICES[*index].0, locale),
                Text::ExtensionSlotDetail.get(locale),
            ),
            Self::NewPage => (
                Text::CreateEmptySubmenu.get(locale),
                Text::CreateEmptySubmenuDetail.get(locale),
            ),
            Self::Link => (
                Text::LinkSubmenu.get(locale),
                Text::LinkSubmenuDetail.get(locale),
            ),
        }
    }
}

struct SectorPress {
    index: usize,
    origin: [f32; 2],
    dragging: bool,
}

impl SectorPress {
    fn update(&mut self, [x, y]: [f32; 2]) {
        self.dragging |= (x - self.origin[0]).hypot(y - self.origin[1]) >= SECTOR_DRAG_THRESHOLD;
    }
}

pub(super) struct RadialDraft {
    profile: RadialMenuProfile,
    page: String,
    parents: Vec<String>,
    selected: usize,
    param_page: usize,
    picker: Option<Picker>,

    picker_category: PickerCategory,
    add_direction: Option<u8>,
    link_from_commands: bool,
    rules_tab: bool,
    sector_press: Option<SectorPress>,
    sector_click: Option<(usize, Instant)>,
    search: String,
    invalid_params: BTreeMap<(String, String), String>,
    preview: [Editor; 3],
    preview_state: usize,
    preview_actual: bool,
    preview_path: Vec<(String, Editor)>,
}

impl RadialDraft {
    pub(super) fn new(profile: RadialMenuProfile) -> Self {
        let page = profile.entries[0].clone();
        let preview = std::array::from_fn(|index| {
            let mut chart = Chart::default();
            let id = chart.push_event(EventKind::Tap(Tap {
                timing: ChartTimeMs(0),
                lane: GroundLane::Number(1),
            }));
            let mut editor = Editor::new(chart);
            if index != 0 {
                editor.set_selection([id]);
            }
            if index == 2 {
                editor
                    .begin_transfer(TransferMode::Copy)
                    .expect("selected preview tap");
            }
            editor
        });
        Self {
            profile,
            page,
            parents: Vec::new(),
            selected: 0,
            param_page: 0,
            picker: None,

            picker_category: PickerCategory::All,
            add_direction: None,
            link_from_commands: false,
            rules_tab: false,
            sector_press: None,
            sector_click: None,
            search: String::new(),
            invalid_params: BTreeMap::new(),
            preview,
            preview_state: 0,
            preview_actual: false,
            preview_path: Vec::new(),
        }
    }

    fn page(&self) -> &MenuPage {
        &self.profile.pages[&self.page]
    }

    fn page_mut(&mut self) -> &mut MenuPage {
        self.profile
            .pages
            .get_mut(&self.page)
            .expect("active draft page")
    }

    fn item(&self) -> Option<&MenuEntry> {
        self.page().entries.get(self.selected)
    }

    fn item_mut(&mut self) -> Option<&mut MenuEntry> {
        let index = self.selected;
        self.page_mut().entries.get_mut(index)
    }

    fn select(&mut self, index: usize) {
        self.selected = index.min(self.page().entries.len().saturating_sub(1));
        self.param_page = 0;
    }

    fn open_selected_submenu(&mut self) {
        if let Some(page) = self.item().and_then(child).cloned() {
            self.parents.push(self.page.clone());
            self.open_page(page);
        }
    }

    fn drop_sector(&mut self, from: usize, target: RadialAction) {
        let page = self.page_mut();
        let to = match target {
            RadialAction::Item(index) => usize::from(index),
            RadialAction::AddAtDirection(slot) if page.layout == MenuLayout::Fixed => {
                page.entries[from].direction = Some(slot);
                self.select(from);
                return;
            }
            _ => return,
        };
        if from == to || to >= page.entries.len() {
            return;
        }
        if page.layout == MenuLayout::Fixed {
            let from_direction = page.entries[from].direction;
            page.entries[from].direction = page.entries[to].direction;
            page.entries[to].direction = from_direction;
            self.select(from);
        } else {
            let entry = page.entries.remove(from);
            page.entries.insert(to, entry);
            self.select(to);
        }
    }

    fn breadcrumb(&mut self, level: u8) {
        let level = usize::from(level);
        if let Some(page) = self.parents.get(level).cloned() {
            self.parents.truncate(level);
            self.open_page(page);
        }
    }

    fn reaches(&self, start: &str, target: &str) -> bool {
        let mut pending = vec![start];
        let mut seen = BTreeSet::new();
        while let Some(page) = pending.pop() {
            if page == target {
                return true;
            }
            if seen.insert(page) {
                pending.extend(
                    self.profile.pages[page]
                        .entries
                        .iter()
                        .filter_map(child)
                        .map(String::as_str),
                );
            }
        }
        false
    }

    fn set_condition(&mut self, index: u8) {
        if self.can_remove_item()
            && let Some(MenuEntry {
                node: MenuNode::Item { command, when, .. },
                ..
            }) = self.item_mut()
        {
            if index == 0 {
                if let Some(command) = command {
                    *when = MenuCondition::CommandAvailable(command.id.clone());
                }
            } else if let Some((_, condition)) = CONDITIONS.get(usize::from(index - 1)) {
                *when = condition.clone();
            }
        }
    }

    fn set_parameter(
        &mut self,
        locale: FontLocale,
        spec: &ParamSpec,
        value: &str,
    ) -> ProjectResult<()> {
        let Some(item) = self.item() else {
            return Ok(());
        };
        let key = (item.id.clone(), spec.name.clone());
        let parsed = if value.is_empty() && spec.param_type != ParamType::String {
            Ok(None)
        } else {
            read_value(locale, spec, value).map(Some)
        };
        match parsed {
            Ok(parsed) => {
                self.invalid_params.remove(&key);
                if let Some(args) = self.item_mut().and_then(entry_args_mut) {
                    if let Some(value) = parsed {
                        args.insert(spec.name.clone(), value);
                    } else {
                        args.remove(&spec.name);
                    }
                }
            }
            Err(error) => {
                self.invalid_params.insert(key, value.into());
                return Err(error);
            }
        }
        Ok(())
    }

    fn choose_parameter(
        &mut self,
        locale: FontLocale,
        command: &MenuCommand,
        index: u8,
        choice: u8,
    ) -> ProjectResult<()> {
        if let Some(spec) = command.params.get(usize::from(index))
            && let Some(value) = enum_parameters(command, spec).get(usize::from(choice))
        {
            self.set_parameter(locale, spec, value)?;
        }
        Ok(())
    }

    fn open_page(&mut self, page: String) {
        self.page = page;
        self.select(0);
        self.cancel_sector_press();
        self.reset_preview_path();
        let scene = self.parents.first().unwrap_or(&self.page);
        for editor in &mut self.preview[..2] {
            match self.page.as_str() {
                RadialMenuModel::PAGE_ARC | RadialMenuModel::PAGE_MORE_CURVES => {
                    editor.activate(Tool::Arc)
                }
                RadialMenuModel::PAGE_ARCTAP => editor.activate(Tool::ArcTap),
                _ if scene == &self.profile.entries[1] && !editor.creation_enabled() => {
                    editor.toggle_creation()
                }
                _ if scene == &self.profile.entries[0] && editor.creation_enabled() => {
                    editor.toggle_creation()
                }
                _ => {}
            }
        }
    }

    fn select_preview_scene(&mut self) {
        let scene = self.parents.first().unwrap_or(&self.page);
        if scene == &self.profile.entries[2] {
            self.preview_state = 2;
        } else if self.preview_state == 2 {
            self.preview_state = 0;
        }
    }

    fn reset_preview_path(&mut self) {
        if let Some((_, tool)) = self.preview_path.first() {
            self.preview[self.preview_state].inherit_creation_settings(tool);
        }
        self.preview_path.clear();
    }

    pub(super) fn cancel_sector_press(&mut self) {
        self.sector_press = None;
        self.sector_click = None;
    }

    fn start_picker(&mut self, picker: Picker) {
        self.cancel_sector_press();
        self.picker = Some(picker);

        self.picker_category = PickerCategory::All;
        self.add_direction = None;
        self.link_from_commands = false;
        self.search.clear();
    }

    fn add_at_direction(&mut self, direction: u8) {
        if self.page().layout == MenuLayout::Fixed && self.direction_is_free(direction) {
            self.start_picker(Picker::Commands {
                replace: false,
                enter: false,
            });
            self.add_direction = Some(direction);
        }
    }

    fn direction_is_free(&self, direction: u8) -> bool {
        direction < 8
            && self
                .page()
                .entries
                .iter()
                .all(|entry| entry.direction != Some(direction))
    }

    fn free_direction(&self) -> Option<u8> {
        (0..8).find(|slot| self.direction_is_free(*slot))
    }

    fn can_add(&self) -> bool {
        self.page().entries.len() < 12
            && (self.page().layout == MenuLayout::Automatic || self.free_direction().is_some())
    }

    fn add(
        &mut self,
        locale: FontLocale,
        node: MenuNode,
        script: Option<MenuScript>,
    ) -> ProjectResult<()> {
        if !self.can_add() {
            return Err(invalid(Text::PageFullMoveItemsIntoASubmenu.get(locale)));
        }
        let id = (1..)
            .map(|n| format!("item-{n}"))
            .find(|id| {
                self.profile
                    .pages
                    .values()
                    .all(|page| page.entries.iter().all(|item| item.id != *id))
            })
            .expect("finite profile");
        let direction = if let Some(slot) = self.add_direction {
            if self.page().layout != MenuLayout::Fixed || !self.direction_is_free(slot) {
                return Err(invalid(Text::EditorChooseAFreeDirection.get(locale)));
            }
            Some(slot)
        } else if self.page().layout == MenuLayout::Fixed {
            self.free_direction()
        } else {
            None
        };
        let index = self.page().entries.len();
        self.page_mut().entries.push(MenuEntry {
            id,
            direction,
            node,
            script,
        });
        self.select(index);
        Ok(())
    }

    fn create_submenu(&mut self, locale: FontLocale) -> ProjectResult<()> {
        let title = Text::NewSubmenuRadial.get(locale);
        let id = (1..)
            .map(|n| format!("page-{n}"))
            .find(|id| !self.profile.pages.contains_key(id))
            .expect("finite profile");
        self.add(
            locale,
            MenuNode::submenu(title, &id, None, MenuCondition::Always),
            None,
        )?;
        self.profile.pages.insert(
            id.clone(),
            MenuPage {
                title: title.into(),
                ..MenuPage::default()
            },
        );
        self.parents.push(self.page.clone());
        self.open_page(id);
        Ok(())
    }

    fn open_listed_page(&mut self, target: String) {
        // Show the route from a scene when the page is reachable from one.
        let mut queue: VecDeque<_> = self
            .profile
            .entries
            .iter()
            .map(|id| (id, Vec::new()))
            .collect();
        let mut seen = BTreeSet::new();
        let parents = loop {
            let Some((page, path)) = queue.pop_front() else {
                break Vec::new();
            };
            if !seen.insert(page) {
                continue;
            }
            if *page == target {
                break path;
            }
            for child in self.profile.pages[page].entries.iter().filter_map(child) {
                let mut path = path.clone();
                path.push(page.clone());
                queue.push_back((child, path));
            }
        };
        self.parents = parents;
        self.open_page(target);
        self.select_preview_scene();
    }

    fn close_picker(&mut self) {
        if self.link_from_commands {
            self.picker = Some(Picker::Commands {
                replace: false,
                enter: false,
            });
            self.picker_category = PickerCategory::Submenus;

            self.search.clear();
            self.link_from_commands = false;
        } else {
            self.finish_picker();
        }
    }

    fn finish_picker(&mut self) {
        self.picker = None;
        self.add_direction = None;
        self.link_from_commands = false;
    }

    fn can_remove_item(&self) -> bool {
        self.item().is_some_and(|item| {
            self.page != self.profile.entries[2]
                || !is_cancel(item)
                || self
                    .page()
                    .entries
                    .iter()
                    .filter(|entry| is_cancel(entry))
                    .count()
                    > 1
        })
    }

    fn can_remove_page(&self) -> bool {
        !self.profile.entries.contains(&self.page)
            && self.profile.pages.values().all(|page| {
                page.entries
                    .iter()
                    .all(|entry| child(entry) != Some(&self.page))
            })
    }
}

impl ViewportWindow {
    pub(super) fn open_radial_settings(&mut self) {
        self.ui.radial = Some(RadialDraft::new(self.radial_menu.profile().clone()));
    }

    pub(super) fn press_radial_sector(&mut self, action: Option<Action>) {
        if self.ui.radial.is_none() {
            return;
        }
        let point = self
            .ui_layout(Instant::now())
            .zip(self.pointer)
            .map(|(layout, pointer)| layout.logical_point(pointer));
        if let Some(draft) = &mut self.ui.radial {
            if let (Some(Action::Radial(RadialAction::Item(index))), Some(origin)) = (action, point)
            {
                draft.sector_press = Some(SectorPress {
                    index: usize::from(index),
                    origin,
                    dragging: false,
                });
            } else {
                draft.cancel_sector_press();
            }
        }
    }

    pub(super) fn update_radial_drag(&mut self) {
        if self
            .ui
            .radial
            .as_ref()
            .is_none_or(|draft| draft.sector_press.is_none())
        {
            return;
        }
        if let Some((layout, pointer)) = self.ui_layout(Instant::now()).zip(self.pointer)
            && let Some(press) = self
                .ui
                .radial
                .as_mut()
                .and_then(|draft| draft.sector_press.as_mut())
        {
            press.update(layout.logical_point(pointer));
        }
    }

    pub(super) fn release_radial_sector(&mut self, action: Option<Action>) -> bool {
        self.update_radial_drag();
        let Some(draft) = &mut self.ui.radial else {
            return false;
        };
        let Some(press) = draft.sector_press.take() else {
            return false;
        };
        if let Some(Action::Radial(target)) = action {
            if press.dragging {
                draft.drop_sector(press.index, target);
                draft.sector_click = None;
                return true;
            }
            if target == RadialAction::Item(press.index as u8) {
                let now = Instant::now();
                let double_click = draft.sector_click.is_some_and(|(index, time)| {
                    index == press.index
                        && now.saturating_duration_since(time) <= SECTOR_DOUBLE_CLICK
                });
                draft.select(press.index);
                if double_click {
                    draft.sector_click = None;
                    draft.open_selected_submenu();
                } else {
                    draft.sector_click = Some((press.index, now));
                }
                return true;
            }
        }
        draft.sector_click = None;
        true
    }

    pub(super) fn search_radial(&mut self, value: &str) {
        if let Some(draft) = &mut self.ui.radial {
            draft.search = value.into();
            self.ui
                .reset_scroll(arco_presentation::ui::ScrollKind::Picker);
        }
    }

    fn radial_choices(&self, draft: &RadialDraft, picker: Picker) -> Vec<Choice> {
        let choices = match picker {
            Picker::Commands { replace, enter } => {
                let commands = if draft.picker_category == PickerCategory::Submenus {
                    Vec::new()
                } else {
                    self.menu_command_catalog()
                };
                command_choices(commands, draft.picker_category, replace, enter)
            }
            Picker::Pages { .. } | Picker::MoveItem => draft
                .profile
                .pages
                .keys()
                .filter(|id| match picker {
                    Picker::Pages { link: true } => !draft.reaches(id, &draft.page),
                    Picker::MoveItem => {
                        **id != draft.page
                            && draft
                                .item()
                                .and_then(child)
                                .is_none_or(|child| !draft.reaches(child, id))
                    }
                    _ => true,
                })
                .cloned()
                .map(Choice::Page)
                .collect(),
            Picker::Slots => (0..SLOT_CHOICES.len()).map(Choice::Slot).collect(),
        };
        let search = draft.search.to_lowercase();
        choices
            .into_iter()
            .filter(|choice| {
                let (title, detail) = choice.text(draft, self.preferences.ui_locale);
                title.to_lowercase().contains(&search)
                    || detail.to_lowercase().contains(&search)
                    || matches!(choice, Choice::Command(command) if command.key().to_lowercase().contains(&search))
            })
            .collect()
    }

    fn radial_preview(&self, draft: &RadialDraft) -> Vec<MenuItem> {
        let locale = self.preferences.ui_locale;
        let mut model = self.radial_menu.clone();
        model.set_profile(draft.profile.clone());
        let page = draft.preview_path.last().map(|(page, _)| page).unwrap_or(
            if draft.preview_actual
                && draft.preview_state == 2
                && draft.profile.entries[..2].contains(&draft.page)
            {
                &draft.profile.entries[2]
            } else {
                &draft.page
            },
        );
        let context = CommandReadContext {
            editor: &draft.preview[draft.preview_state],
            grid_enabled: self.chart.show_grid,
            grid_density: self.chart.grid_density,
        };
        let actual = self.resolve_menu(&model, page, &context);
        if draft.preview_actual {
            return actual;
        }
        let mut visible: BTreeMap<_, _> = actual
            .into_iter()
            .map(|item| (item.item.id.clone(), item))
            .collect();
        let page = draft.page();
        page.entries
            .iter()
            .map(|entry| {
                visible.remove(&entry.id).unwrap_or_else(|| {
                    let reason = match &entry.node {
                        MenuNode::Item { when, .. } if !when.evaluate(&context, &self.commands) => {
                            Text::HiddenInThisContext.get(locale)
                        }
                        MenuNode::Item {
                            command: Some(command),
                            ..
                        } if command.id.as_str() == "edit.mirror" => {
                            if context.editor.has_operation() && !context.editor.is_transferring() {
                                Text::FinishTheCurrentOperationBeforeMirroring.get(locale)
                            } else {
                                Text::SelectNotesToMirror.get(locale)
                            }
                        }
                        MenuNode::ExtensionSlot {
                            submenu_label: None,
                            ..
                        } => Text::SeeExpandedContentsInTheLivePreview.get(locale),
                        MenuNode::ExtensionSlot { .. } => Text::ThisSlotIsEmpty.get(locale),
                        _ => Text::HiddenHere.get(locale),
                    };
                    MenuItem {
                        item: ResolvedMenuItem {
                            id: entry.id.clone(),
                            direction: if page.layout == MenuLayout::Fixed {
                                entry.direction
                            } else {
                                None
                            },
                            label: menu_label(&entry.id, entry_label(entry), locale).into(),
                            command: None,
                            submenu: child(entry).cloned(),
                            script: None,
                        },
                        availability: Availability::Disabled(reason.into()),
                    }
                })
            })
            .collect()
    }

    fn radial_descriptor(&self, item: &MenuEntry) -> Option<MenuCommand> {
        let MenuNode::Item { command, .. } = &item.node else {
            return None;
        };
        self.menu_command_catalog().into_iter().find(|choice| {
            choice
                .binding
                .matches(command.as_ref(), item.script.as_ref())
        })
    }

    pub(super) fn radial_field(&self, field: RadialField) -> String {
        let Some(draft) = &self.ui.radial else {
            return String::new();
        };
        match field {
            RadialField::Title => {
                page_title(&draft.page, &draft.page().title, self.preferences.ui_locale).into()
            }
            RadialField::Label => draft
                .item()
                .map_or("", |entry| {
                    menu_label(&entry.id, entry_label(entry), self.preferences.ui_locale)
                })
                .into(),
            RadialField::Search => draft.search.clone(),
            RadialField::Param(index) => {
                let Some(item) = draft.item() else {
                    return String::new();
                };
                self.radial_descriptor(item)
                    .and_then(|command| {
                        command.params.get(usize::from(index)).map(|spec| {
                            draft
                                .invalid_params
                                .get(&(item.id.clone(), spec.name.clone()))
                                .cloned()
                                .unwrap_or_else(|| {
                                    entry_args(item)
                                        .and_then(|values| values.get(&spec.name))
                                        .or(spec.default.as_ref())
                                        .map_or_else(String::new, show_value)
                                })
                        })
                    })
                    .unwrap_or_default()
            }
        }
    }

    pub(super) fn edit_radial_field(
        &mut self,
        field: RadialField,
        value: &str,
    ) -> ProjectResult<()> {
        let descriptor = self
            .ui
            .radial
            .as_ref()
            .and_then(RadialDraft::item)
            .filter(|_| matches!(field, RadialField::Param(_)))
            .and_then(|item| self.radial_descriptor(item));
        let Some(draft) = &mut self.ui.radial else {
            return Ok(());
        };
        match field {
            RadialField::Title => {
                let former = std::mem::replace(&mut draft.page_mut().title, value.into());
                for page in draft.profile.pages.values_mut() {
                    for entry in &mut page.entries {
                        if let MenuNode::Item {
                            label,
                            submenu: Some(target),
                            ..
                        } = &mut entry.node
                            && *target == draft.page
                            && *label == former
                        {
                            *label = value.into();
                        }
                    }
                }
            }
            RadialField::Label => {
                if let Some(item) = draft.item_mut() {
                    match &mut item.node {
                        MenuNode::Item { label, .. } => *label = value.into(),
                        MenuNode::ExtensionSlot { submenu_label, .. } => {
                            *submenu_label = Some(value.into())
                        }
                    }
                }
            }
            RadialField::Search => self.search_radial(value),
            RadialField::Param(index) => {
                if let Some(spec) = descriptor
                    .as_ref()
                    .and_then(|command| command.params.get(usize::from(index)))
                {
                    draft.set_parameter(self.preferences.ui_locale, spec, value)?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn apply_radial_action(&mut self, action: RadialAction) -> ProjectResult<()> {
        let locale = self.preferences.ui_locale;
        if matches!(
            action,
            RadialAction::ParamChoice(..)
                | RadialAction::Import
                | RadialAction::Export
                | RadialAction::Condition(_)
                | RadialAction::Reset
        ) {
            self.set_ui_dropdown(None);
        }
        let Some(draft) = &self.ui.radial else {
            return Ok(());
        };
        match action {
            RadialAction::More | RadialAction::ConditionOptions | RadialAction::ParamOptions(_) => {
                let control = Action::Radial(action);
                self.set_ui_dropdown((self.ui.dropdown != Some(control)).then_some(control));
                self.ui
                    .reset_scroll(arco_presentation::ui::ScrollKind::Options);
                return Ok(());
            }
            RadialAction::Discard => {
                self.ui.focus = None;
                self.window.set_ime_allowed(false);
                self.open_radial_settings();
                return Ok(());
            }
            RadialAction::ParamChoice(index, choice) => {
                let descriptor = draft.item().and_then(|item| self.radial_descriptor(item));
                if let Some(command) = descriptor {
                    self.ui
                        .radial
                        .as_mut()
                        .expect("active radial draft")
                        .choose_parameter(locale, &command, index, choice)?;
                }
                return Ok(());
            }
            RadialAction::Apply => {
                draft.check_param_edits(self.preferences.ui_locale)?;
                let profile = draft.profile.clone();
                self.apply_radial_menu(profile)?;
                self.announce_success(Text::RadialMenuUpdated.get(locale).into());
                return Ok(());
            }
            RadialAction::Import => {
                if let Some(path) = self
                    .file_dialog(Text::ImportRadialMenu.get(locale))
                    .add_filter("JSON", &["json"])
                    .pick_file()
                {
                    self.import_radial_bytes(&fs::read(path)?)?;
                }
                return Ok(());
            }
            RadialAction::Export => {
                if let Some(path) = self
                    .file_dialog(Text::ExportRadialMenu.get(locale))
                    .add_filter("JSON", &["json"])
                    .set_file_name("RadialMenu.json")
                    .save_file()
                {
                    self.export_radial_to(&path)?;
                    self.announce_success(Text::RadialMenuExported.get(locale).into());
                }
                return Ok(());
            }
            _ => {}
        }
        let choice = if let RadialAction::Pick(index) = action {
            draft.picker.and_then(|picker| {
                self.radial_choices(draft, picker)
                    .into_iter()
                    .nth(usize::from(index))
            })
        } else {
            None
        };
        let preview_item = if let RadialAction::Preview(index) = action {
            self.radial_preview(draft)
                .into_iter()
                .nth(usize::from(index))
        } else {
            None
        };
        use arco_presentation::ui::ScrollKind;
        if let RadialAction::PickerPage(delta) = action {
            let now = std::time::Instant::now();
            if let Some(region) = self
                .ui_layout(now)
                .and_then(|layout| self.ui_hit_frame(&layout).scroll_limits(ScrollKind::Picker))
            {
                self.ui.scroll_mut(ScrollKind::Picker).move_by(
                    f32::from(delta) * region.step * PICKER_ROWS as f32,
                    region.max,
                    now,
                    self.preferences.ui_motion,
                );
            }
            return Ok(());
        }
        let param_pages = if matches!(action, RadialAction::ParamPage(_)) {
            draft
                .item()
                .and_then(|item| self.radial_descriptor(item))
                .map_or(0, |command| {
                    command.params.len().saturating_sub(1) / PARAM_ROWS
                })
        } else {
            0
        };
        if matches!(
            action,
            RadialAction::OpenPages
                | RadialAction::Link
                | RadialAction::MoveToPage
                | RadialAction::AddCommand
                | RadialAction::ChangeCommand
                | RadialAction::EnterCommand
                | RadialAction::AddSlot
                | RadialAction::PickerCategory(_)
                | RadialAction::ClosePicker
        ) {
            self.ui.reset_scroll(ScrollKind::Picker);
        }
        let draft = self.ui.radial.as_mut().expect("active radial draft");
        match action {
            RadialAction::Entry(index) => {
                if let Some(page) = draft.profile.entries.get(usize::from(index)).cloned() {
                    draft.parents.clear();
                    draft.open_page(page);
                    draft.select_preview_scene();
                }
            }
            RadialAction::Item(index) => draft.select(usize::from(index)),
            RadialAction::Preview(_) => {
                if draft.preview_actual
                    && let Some(preview) = preview_item
                    && preview.availability.is_enabled()
                    && let Some(page) = preview.item.submenu
                {
                    let editor = &mut draft.preview[draft.preview_state];
                    let mut previous = Editor::new(Chart::default());
                    previous.inherit_creation_settings(editor);
                    if let Some(command) = preview.item.command {
                        let mut context = CommandExecContext {
                            editor,
                            timeline: None,
                            grid_enabled: self.chart.show_grid,
                            grid_density: self.chart.grid_density,
                            current_time: ChartTimeMs(0),
                        };
                        self.commands.execute(&command, &mut context)?;
                    }
                    draft.preview_path.push((page, previous));
                }
            }
            RadialAction::PreviewBack => {
                if let Some((_, tool)) = draft.preview_path.pop() {
                    draft.preview[draft.preview_state].inherit_creation_settings(&tool);
                }
            }
            RadialAction::PreviewState(index) if index < 3 => {
                draft.reset_preview_path();
                draft.preview_state = usize::from(index);
            }
            RadialAction::PreviewActual(actual) => {
                draft.reset_preview_path();
                draft.preview_actual = actual;
            }
            RadialAction::Breadcrumb(level) => draft.breadcrumb(level),
            RadialAction::OpenChild => draft.open_selected_submenu(),
            RadialAction::NewPage if draft.can_add() => {
                draft.create_submenu(locale)?;
                draft.finish_picker();
            }
            RadialAction::RemovePage if draft.can_remove_page() => {
                draft.profile.pages.remove(&draft.page);
                draft.parents.clear();
                draft.open_page(draft.profile.entries[0].clone());
            }
            RadialAction::OpenPages => draft.start_picker(Picker::Pages { link: false }),
            RadialAction::Link => draft.start_picker(Picker::Pages { link: true }),
            RadialAction::MoveToPage if draft.can_remove_item() => {
                draft.start_picker(Picker::MoveItem)
            }
            RadialAction::AddCommand => draft.start_picker(Picker::Commands {
                replace: false,
                enter: false,
            }),
            RadialAction::AddAtDirection(direction) => draft.add_at_direction(direction),
            RadialAction::ChangeCommand => draft.start_picker(Picker::Commands {
                replace: true,
                enter: false,
            }),
            RadialAction::EnterCommand => draft.start_picker(Picker::Commands {
                replace: true,
                enter: true,
            }),
            RadialAction::ClearEnter => {
                if let Some(MenuEntry {
                    id,
                    node:
                        MenuNode::Item {
                            command,
                            submenu: Some(_),
                            when,
                            ..
                        },
                    ..
                }) = draft.item_mut()
                {
                    let id = id.clone();
                    if matches!(when, MenuCondition::CommandAvailable(id) if command.as_ref().is_some_and(|cmd| cmd.id == *id))
                    {
                        *when = MenuCondition::Always;
                    }
                    *command = None;
                    draft.invalid_params.retain(|(entry, _), _| entry != &id);
                }
            }
            RadialAction::AddSlot => draft.start_picker(Picker::Slots),
            RadialAction::Pick(_) => {
                if let Some(choice) = choice {
                    match choice {
                        Choice::Command(command) => bind_command(draft, command, locale)?,
                        Choice::Page(id)
                            if matches!(draft.picker, Some(Picker::Pages { link: true })) =>
                        {
                            let title = draft.profile.pages[&id].title.clone();
                            draft.add(
                                locale,
                                MenuNode::submenu(title, id, None, MenuCondition::Always),
                                None,
                            )?;
                        }
                        Choice::Page(id) if matches!(draft.picker, Some(Picker::MoveItem)) => {
                            move_to_page(draft, &id, locale)?;
                        }
                        Choice::Page(id) => draft.open_listed_page(id),
                        Choice::Slot(index) => {
                            let (label, id) = SLOT_CHOICES[index];
                            draft.add(
                                locale,
                                MenuNode::ExtensionSlot {
                                    slot_id: id.into(),
                                    submenu_label: Some(label.into()),
                                },
                                None,
                            )?;
                        }
                        Choice::NewPage => draft.create_submenu(locale)?,
                        Choice::Link => {
                            draft.picker = Some(Picker::Pages { link: true });
                            draft.link_from_commands = true;

                            draft.search.clear();
                            return Ok(());
                        }
                    }
                    draft.finish_picker();
                }
            }
            RadialAction::ClosePicker => draft.close_picker(),
            RadialAction::PickerCategory(index) => {
                if let Some((category, _)) = PickerCategory::ALL.get(usize::from(index)) {
                    draft.picker_category = *category;
                }
            }
            RadialAction::PickerPage(_) => unreachable!("picker scrolling handled before editing"),
            RadialAction::ParamPage(delta) => {
                draft.param_page = draft
                    .param_page
                    .saturating_add_signed(isize::from(delta))
                    .min(param_pages)
            }
            RadialAction::Remove if draft.can_remove_item() => {
                let index = draft.selected;
                let removed = draft.page_mut().entries.remove(index);
                draft.invalid_params.retain(|(id, _), _| id != &removed.id);
                draft.select(index);
            }
            RadialAction::Layout(fixed) => {
                if fixed {
                    set_fixed_layout(draft.page_mut(), locale)?;
                } else {
                    draft.page_mut().layout = MenuLayout::Automatic;
                }
            }
            RadialAction::RulesTab(open) => draft.rules_tab = open,
            RadialAction::Condition(index) => {
                draft.set_condition(index);
            }
            RadialAction::Reset => {
                *draft = RadialDraft::new(RadialMenuModel::arcade_plus_default().profile().clone())
            }
            _ => {}
        }
        Ok(())
    }
}

impl ViewportWindow {
    fn import_radial_bytes(&mut self, bytes: &[u8]) -> ProjectResult<()> {
        let profile = self.decode_radial_menu(bytes)?;
        self.ui.radial = Some(RadialDraft::new(profile));
        Ok(())
    }

    fn export_radial_to(&self, path: &std::path::Path) -> ProjectResult<()> {
        if let Some(draft) = &self.ui.radial {
            draft.check_param_edits(self.preferences.ui_locale)?;
            self.validate_radial_menu(&draft.profile)?;
            write_atomic(path, &serde_json::to_vec_pretty(&draft.profile)?)?;
        }
        Ok(())
    }
}

fn page_title<'a>(id: &str, title: &'a str, locale: arco_presentation::ui::FontLocale) -> &'a str {
    let key = match id {
        RadialMenuModel::PAGE_ROOT => Text::Normal,
        RadialMenuModel::PAGE_CREATION => Text::CreationTools,
        RadialMenuModel::PAGE_OPERATION => Text::Busy,
        RadialMenuModel::PAGE_MORE_CURVES => Text::MoreTypesPage,
        _ => return title,
    };
    if title == key.get(arco_presentation::ui::FontLocale::ZhCn) {
        key.get(locale)
    } else {
        title
    }
}
pub(in crate::platform) fn menu_label<'a>(
    id: &str,
    label: &'a str,
    locale: arco_presentation::ui::FontLocale,
) -> &'a str {
    if locale == arco_presentation::ui::FontLocale::ZhCn {
        return label;
    }
    static DEFAULTS: std::sync::LazyLock<BTreeMap<String, String>> =
        std::sync::LazyLock::new(|| {
            RadialMenuModel::arcade_plus_default()
                .profile()
                .pages
                .values()
                .flat_map(|page| page.entries.iter())
                .map(|entry| (entry.id.clone(), entry_label(entry).to_owned()))
                .collect()
        });
    if DEFAULTS.get(id).is_some_and(|value| value == label)
        || crate::platform::radial_menu::creation_preset_label(label)
        || (id == "creation.4" && label == "ArcTap ·")
        || (id == "arctap.0" && label == "加在 Arc 上")
        || (id == "arctap.1" && label == "单独创建")
    {
        i18n::builtin(label, locale)
    } else {
        label
    }
}
fn entry_label(entry: &MenuEntry) -> &str {
    match &entry.node {
        MenuNode::Item { label, .. } => label,
        MenuNode::ExtensionSlot { submenu_label, .. } => {
            submenu_label.as_deref().unwrap_or("创建工具")
        }
    }
}

fn child(entry: &MenuEntry) -> Option<&String> {
    match &entry.node {
        MenuNode::Item { submenu, .. } => submenu.as_ref(),
        _ => None,
    }
}

fn is_cancel(entry: &MenuEntry) -> bool {
    matches!(&entry.node, MenuNode::Item { command: Some(command), submenu: None, when: MenuCondition::Always, .. } if command.id.as_str() == "edit.cancel")
}

fn entry_args(entry: &MenuEntry) -> Option<&CommandArgs> {
    if let Some(script) = &entry.script {
        return Some(&script.args);
    }
    match &entry.node {
        MenuNode::Item {
            command: Some(command),
            ..
        } => Some(&command.args),
        _ => None,
    }
}

fn entry_args_mut(entry: &mut MenuEntry) -> Option<&mut CommandArgs> {
    if let Some(script) = &mut entry.script {
        return Some(&mut script.args);
    }
    match &mut entry.node {
        MenuNode::Item {
            command: Some(command),
            ..
        } => Some(&mut command.args),
        _ => None,
    }
}

fn command_choices(
    commands: Vec<MenuCommand>,
    category: PickerCategory,
    replace: bool,
    enter: bool,
) -> Vec<Choice> {
    let mut choices: Vec<_> = commands
        .into_iter()
        .filter(|command| {
            category.accepts(command.category)
                && (!enter || matches!(&command.binding, MenuBinding::Native(id) if id.is_creation_choice()))
        })
        .map(Choice::Command)
        .collect();
    if !replace && matches!(category, PickerCategory::All | PickerCategory::Submenus) {
        choices.extend([Choice::NewPage, Choice::Link]);
        choices.extend((0..SLOT_CHOICES.len()).map(Choice::Slot));
    }
    choices
}

fn enum_parameters(command: &MenuCommand, spec: &ParamSpec) -> &'static [&'static str] {
    let choices = parameter_choices(command.key(), &spec.name);
    if choices.is_empty() && spec.param_type == ParamType::Bool {
        &["false", "true"]
    } else {
        choices
    }
}

fn bind_command(
    draft: &mut RadialDraft,
    command: MenuCommand,
    locale: FontLocale,
) -> ProjectResult<()> {
    let args = command
        .params
        .into_iter()
        .filter_map(|spec| spec.default.map(|value| (spec.name, value)))
        .collect::<CommandArgs>();
    let (invocation, script) = match command.binding {
        MenuBinding::Native(id) => {
            let mut invocation = CommandInvocation::new(id);
            invocation.args = args;
            (Some(invocation), None)
        }
        MenuBinding::Script(mut script) => {
            script.args = args;
            (None, Some(script))
        }
    };
    let Some(Picker::Commands { replace, enter }) = draft.picker else {
        return Ok(());
    };
    if replace {
        if let Some(id) = draft.item().map(|entry| entry.id.clone()) {
            draft.invalid_params.retain(|(entry, _), _| entry != &id);
        }
        if let Some(entry) = draft.item_mut()
            && let MenuNode::Item {
                label,
                command: current,
                submenu,
                when,
            } = &mut entry.node
        {
            let follow_binding = matches!(when, MenuCondition::CommandAvailable(id) if current.as_ref().is_some_and(|cmd| cmd.id == *id));
            if enter {
                *current = invocation.map(|cmd| {
                    if cmd.id.as_str() == "tool.select_mode" && !cmd.args.contains_key("tool") {
                        cmd.with_arg("tool", ParamValue::String("arc".into()))
                    } else {
                        cmd
                    }
                });
            } else if submenu.is_none() {
                *label = command.label;
                *current = invocation;
                entry.script = script;
            }
            if follow_binding {
                *when = current.as_ref().map_or(MenuCondition::Always, |cmd| {
                    MenuCondition::CommandAvailable(cmd.id.clone())
                });
            }
        }
    } else {
        draft.add(
            locale,
            MenuNode::Item {
                label: command.label,
                command: invocation,
                submenu: None,
                when: MenuCondition::Always,
            },
            script,
        )?;
    }
    draft.param_page = 0;
    Ok(())
}

fn set_fixed_layout(page: &mut MenuPage, locale: FontLocale) -> ProjectResult<()> {
    if page.entries.len() > 8 {
        return Err(invalid(Text::FixedPagesHoldEightItemsMoveSome.get(locale)));
    }
    let mut used = [false; 8];
    for entry in &mut page.entries {
        if let Some(occupied) = entry
            .direction
            .and_then(|slot| used.get_mut(usize::from(slot)))
            && !*occupied
        {
            *occupied = true;
        } else {
            entry.direction = None;
        }
    }
    for entry in &mut page.entries {
        if entry.direction.is_none() {
            let slot = used
                .iter()
                .position(|occupied| !occupied)
                .expect("at most eight entries");
            used[slot] = true;
            entry.direction = Some(slot as u8);
        }
        if let MenuNode::ExtensionSlot { submenu_label, .. } = &mut entry.node {
            submenu_label.get_or_insert_with(|| "创建工具 ·".into());
        }
    }
    page.layout = MenuLayout::Fixed;
    Ok(())
}

impl RadialDraft {
    fn check_param_edits(&self, locale: arco_presentation::ui::FontLocale) -> ProjectResult<()> {
        for page in self.profile.pages.values() {
            if let Some((entry, parameter)) =
                self.invalid_params.keys().find_map(|(id, parameter)| {
                    page.entries
                        .iter()
                        .find(|entry| entry.id == *id)
                        .map(|entry| (entry, parameter))
                })
            {
                return Err(invalid(&i18n::invalid_entry_parameter(
                    locale,
                    &page.title,
                    entry_label(entry),
                    parameter,
                )));
            }
        }
        Ok(())
    }
}

fn move_to_page(draft: &mut RadialDraft, id: &str, locale: FontLocale) -> ProjectResult<()> {
    let destination = &draft.profile.pages[id];
    let direction = if destination.layout == MenuLayout::Fixed {
        Some(
            (0..8)
                .find(|slot| {
                    destination
                        .entries
                        .iter()
                        .all(|entry| entry.direction != Some(*slot))
                })
                .ok_or_else(|| invalid(Text::AllDirectionsOnTheTargetPageAre.get(locale)))?,
        )
    } else {
        None
    };
    if destination.entries.len() >= 12 {
        return Err(invalid(Text::TargetPageIsFull.get(locale)));
    }
    let index = draft.selected;
    let mut entry = draft.page_mut().entries.remove(index);
    entry.direction = direction;
    if direction.is_some()
        && let MenuNode::ExtensionSlot { submenu_label, .. } = &mut entry.node
    {
        submenu_label.get_or_insert_with(|| "创建工具 ·".into());
    }
    draft
        .profile
        .pages
        .get_mut(id)
        .expect("chosen destination")
        .entries
        .push(entry);
    draft.select(index);
    Ok(())
}

pub(super) fn show_value(value: &ParamValue) -> String {
    match value {
        ParamValue::String(text) => text.clone(),
        ParamValue::Int(value) => value.to_string(),
        ParamValue::Float(value) => value.to_string(),
        ParamValue::Bool(value) => value.to_string(),
        ParamValue::Timing(time) => time.0.to_string(),
        ParamValue::Position(point) => format!("[{}, {}]", point[0], point[1]),
        ParamValue::List(values) => format!(
            "[{}]",
            values
                .iter()
                .map(|value| match value {
                    ParamValue::String(text) => serde_json::to_string(text).unwrap_or_default(),
                    _ => show_value(value),
                })
                .collect::<Vec<_>>()
                .join(", ")
        ),
        ParamValue::Null => String::new(),
    }
}

pub(super) fn read_value(
    locale: arco_presentation::ui::FontLocale,
    spec: &ParamSpec,
    value: &str,
) -> ProjectResult<ParamValue> {
    let bad_value = || {
        invalid(&i18n::invalid_parameter(
            locale,
            i18n::builtin(&spec.label, locale),
        ))
    };
    let parsed = match spec.param_type {
        ParamType::String => Some(ParamValue::String(value.into())),
        ParamType::Bool => match value {
            "true" | "是" | "1" => Some(ParamValue::Bool(true)),
            "false" | "否" | "0" => Some(ParamValue::Bool(false)),
            _ => None,
        },
        ParamType::Int => value.parse().ok().map(ParamValue::Int),
        ParamType::Float => value
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .map(ParamValue::Float),
        ParamType::Timing => value
            .parse()
            .ok()
            .map(|v| ParamValue::Timing(ChartTimeMs(v))),
        ParamType::Position => serde_json::from_str::<[f32; 2]>(value)
            .ok()
            .filter(|point| point.iter().all(|value| value.is_finite()))
            .map(ParamValue::Position),
        ParamType::List => serde_json::from_str::<Vec<serde_json::Value>>(value)
            .ok()
            .and_then(|values| {
                values
                    .into_iter()
                    .map(|value| match value {
                        serde_json::Value::String(value) => Some(ParamValue::String(value)),
                        serde_json::Value::Bool(value) => Some(ParamValue::Bool(value)),
                        serde_json::Value::Number(value) => value
                            .as_i64()
                            .map(ParamValue::Int)
                            .or_else(|| value.as_f64().map(ParamValue::Float)),
                        _ => None,
                    })
                    .collect::<Option<Vec<_>>>()
                    .map(ParamValue::List)
            }),
    };
    parsed.ok_or_else(bad_value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::ui::panels::wheel::Wheel;
    use arco_editor::{CommandId, CommandRegistry};
    use arco_presentation::ui::{Action, Frame};

    fn draft() -> RadialDraft {
        RadialDraft::new(RadialMenuModel::arcade_plus_default().profile().clone())
    }

    fn command(id: &str) -> MenuCommand {
        let registry = CommandRegistry::with_builtins();
        let descriptor = registry.descriptor(&CommandId::new(id)).unwrap();
        MenuCommand {
            label: descriptor.title.clone(),
            description: descriptor.description.clone(),
            category: descriptor.category,
            binding: MenuBinding::Native(descriptor.id.clone()),
            params: descriptor.params.clone(),
        }
    }

    #[test]
    fn empty_fixed_sector_adds_a_command_to_the_clicked_direction() {
        let mut draft = draft();
        draft.open_page(RadialMenuModel::PAGE_OPERATION.into());
        draft.page_mut().entries.clear();
        set_fixed_layout(draft.page_mut(), FontLocale::ZhCn).unwrap();
        let mut frame = Frame::new(None, None);
        let wheel = Wheel::for_preview(&[], ([200., 200.], 188.), true, false);
        wheel.draw_add_targets(&mut frame, None);
        let slots: Vec<_> = wheel
            .slices
            .iter()
            .map(|slice| {
                frame
                    .hit(slice.sector.midpoint())
                    .and_then(|hit| hit.action)
            })
            .collect();
        assert_eq!(
            slots,
            (0..8)
                .map(|slot| Some(Action::Radial(RadialAction::AddAtDirection(slot))))
                .collect::<Vec<_>>()
        );
        let Some(Action::Radial(RadialAction::AddAtDirection(direction))) = slots[5] else {
            panic!("expected an add target");
        };
        draft.add_at_direction(direction);
        bind_command(&mut draft, command("edit.cancel"), FontLocale::ZhCn).unwrap();
        assert_eq!(draft.item().unwrap().direction, Some(5));
    }

    #[test]
    fn dragging_sectors_swaps_directions_or_reorders_the_page() {
        let mut draft = draft();
        draft.open_page(RadialMenuModel::PAGE_OPERATION.into());
        let initial: Vec<_> = draft
            .page()
            .entries
            .iter()
            .map(|item| item.id.clone())
            .collect();
        draft.drop_sector(0, RadialAction::Item(2));
        assert_eq!(
            draft
                .page()
                .entries
                .iter()
                .map(|item| &item.id)
                .collect::<Vec<_>>(),
            [&initial[1], &initial[2], &initial[0]]
        );
        assert_eq!(draft.selected, 2);

        set_fixed_layout(draft.page_mut(), FontLocale::ZhCn).unwrap();
        let occupied = draft.page().entries[0].direction;
        let source = draft.page().entries[2].direction;
        draft.drop_sector(2, RadialAction::Item(0));
        assert_eq!(draft.page().entries[0].direction, source);
        assert_eq!(draft.item().unwrap().direction, occupied);
        draft.drop_sector(2, RadialAction::AddAtDirection(7));
        assert_eq!(draft.item().unwrap().direction, Some(7));
        assert!(draft.direction_is_free(occupied.unwrap()));
        draft.profile.validate().unwrap();
    }

    #[test]
    fn submenu_category_uses_the_pending_slot_and_keeps_breadcrumbs() {
        let mut draft = draft();
        draft.open_page(RadialMenuModel::PAGE_OPERATION.into());
        set_fixed_layout(draft.page_mut(), FontLocale::ZhCn).unwrap();
        draft.add_at_direction(7);
        let choices = command_choices(
            vec![command("edit.mirror"), command("tool.arc.set_color")],
            PickerCategory::Submenus,
            false,
            false,
        );
        assert!(matches!(
            choices.as_slice(),
            [
                Choice::NewPage,
                Choice::Link,
                Choice::Slot(0),
                Choice::Slot(1),
                Choice::Slot(2)
            ]
        ));
        let editing = command_choices(
            vec![command("edit.mirror"), command("tool.arc.set_color")],
            PickerCategory::Editing,
            false,
            false,
        );
        assert!(
            matches!(editing.as_slice(), [Choice::Command(command)] if command.key() == "edit.mirror")
        );

        draft.create_submenu(FontLocale::EnUs).unwrap();
        let submenu = draft.page.clone();
        draft.finish_picker();
        draft.create_submenu(FontLocale::EnUs).unwrap();
        draft.breadcrumb(1);
        assert_eq!(draft.page, submenu);
        draft.breadcrumb(0);
        assert_eq!(draft.page, RadialMenuModel::PAGE_OPERATION);
        assert!(draft.parents.is_empty());
        let entry = draft
            .page()
            .entries
            .iter()
            .find(|entry| child(entry) == Some(&submenu))
            .unwrap();
        assert_eq!(entry.direction, Some(7));
        draft.profile.validate().unwrap();
    }

    #[test]
    fn choosing_an_enum_writes_the_typed_value_to_the_binding() {
        let mut draft = draft();
        draft.open_page(RadialMenuModel::PAGE_OPERATION.into());
        draft.start_picker(Picker::Commands {
            replace: false,
            enter: false,
        });
        bind_command(&mut draft, command("tool.arc.set_color"), FontLocale::ZhCn).unwrap();
        draft
            .choose_parameter(FontLocale::EnUs, &command("tool.arc.set_color"), 0, 2)
            .unwrap();
        assert_eq!(
            entry_args(draft.item().unwrap()).unwrap().get("color"),
            Some(&ParamValue::Int(2))
        );
    }
}
