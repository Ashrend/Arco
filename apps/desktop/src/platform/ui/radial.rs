use arco_presentation::ui::i18n::{self, Text};
#[cfg(all(test, windows))]
mod probe;
mod view;

use std::{collections::BTreeMap, fs};

use arco_chart::{Chart, ChartTimeMs, EventKind, GroundLane, Tap};
use arco_editor::{
    Availability, CommandArgs, CommandExecContext, CommandInvocation, CommandReadContext, Editor,
    MenuCondition, MenuEntry, MenuLayout, MenuNode, MenuPage, MenuScript, ParamSpec, ParamType,
    ParamValue, RadialMenuModel, RadialMenuProfile, ResolvedMenuItem, Tool, TransferMode,
};
use arco_presentation::ui::{RadialAction, RadialField};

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
const CONDITIONS: [(&str, MenuCondition); 5] = [
    ("始终", MenuCondition::Always),
    ("有选区", MenuCondition::HasSelection),
    ("无选区", MenuCondition::NoSelection),
    ("网格开启", MenuCondition::GridEnabled),
    ("有待审提议", MenuCondition::HasProposal),
];
const DIRECTIONS: [&str; 8] = ["上", "右上", "右", "右下", "下", "左下", "左", "左上"];
const PICKER_ROWS: usize = 10;
const ITEM_ROWS: usize = 8;
const PARAM_ROWS: usize = 2;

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
}

impl Choice {
    fn text<'a>(
        &'a self,
        draft: &'a RadialDraft,
        locale: arco_presentation::ui::FontLocale,
    ) -> (&'a str, &'a str) {
        match self {
            Self::Command(command) => (
                command.display_label(&command.label, locale),
                &command.detail,
            ),
            Self::Page(id) => (page_title(id, &draft.profile.pages[id].title, locale), ""),
            Self::Slot(index) => (i18n::builtin(SLOT_CHOICES[*index].0, locale), ""),
        }
    }
}

pub(super) struct RadialDraft {
    profile: RadialMenuProfile,
    page: String,
    parents: Vec<String>,
    selected: usize,
    item_page: usize,
    param_page: usize,
    picker: Option<Picker>,
    picker_page: usize,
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
            item_page: 0,
            param_page: 0,
            picker: None,
            picker_page: 0,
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
        self.item_page = self.selected / ITEM_ROWS;
        self.param_page = 0;
    }

    fn open_page(&mut self, page: String) {
        self.page = page;
        self.select(0);
        self.reset_preview_path();
        for editor in &mut self.preview[..2] {
            match self.page.as_str() {
                RadialMenuModel::PAGE_ARC | RadialMenuModel::PAGE_MORE_CURVES => {
                    editor.activate(Tool::Arc)
                }
                RadialMenuModel::PAGE_ARCTAP => editor.activate(Tool::ArcTap),
                _ if self.page == self.profile.entries[1] && !editor.creation_enabled() => {
                    editor.toggle_creation()
                }
                _ if self.page == self.profile.entries[0] && editor.creation_enabled() => {
                    editor.toggle_creation()
                }
                _ => {}
            }
        }
    }

    fn reset_preview_path(&mut self) {
        if let Some((_, tool)) = self.preview_path.first() {
            self.preview[self.preview_state].inherit_creation_settings(tool);
        }
        self.preview_path.clear();
    }

    fn start_picker(&mut self, picker: Picker) {
        self.picker = Some(picker);
        self.picker_page = 0;
        self.search.clear();
    }

    fn free_direction(&self) -> Option<u8> {
        (0..8).find(|slot| {
            self.page()
                .entries
                .iter()
                .all(|entry| entry.direction != Some(*slot))
        })
    }

    fn can_add(&self) -> bool {
        self.page().entries.len() < 12
            && (self.page().layout == MenuLayout::Automatic || self.free_direction().is_some())
    }

    fn add(&mut self, node: MenuNode, script: Option<MenuScript>) -> ProjectResult<()> {
        if !self.can_add() {
            return Err(invalid("本层已满，请把菜单项移到子菜单"));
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
        let direction = (self.page().layout == MenuLayout::Fixed)
            .then(|| self.free_direction())
            .flatten();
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

    pub(super) fn search_radial(&mut self, value: &str) {
        if let Some(draft) = &mut self.ui.radial {
            draft.search = value.into();
            draft.picker_page = 0;
        }
    }

    fn radial_choices(&self, draft: &RadialDraft, picker: Picker) -> Vec<Choice> {
        let choices: Vec<_> = match picker {
            Picker::Commands { enter, .. } => self.menu_command_catalog().into_iter().filter(|command| {
                !enter || matches!(&command.binding, MenuBinding::Native(id) if id.is_creation_choice())
            }).map(Choice::Command).collect(),
            Picker::Pages { .. } | Picker::MoveItem => draft.profile.pages.keys().filter(|id| {
                !matches!(picker, Picker::Pages { link: true } | Picker::MoveItem) || **id != draft.page
            }).cloned().map(Choice::Page).collect(),
            Picker::Slots => (0..SLOT_CHOICES.len()).map(Choice::Slot).collect(),
        };
        let search = draft.search.to_lowercase();
        choices
            .into_iter()
            .filter(|choice| {
                let (title, detail) = choice.text(draft, self.preferences.ui_locale);
                title.to_lowercase().contains(&search) || detail.to_lowercase().contains(&search)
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
                            submenu: None,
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
                if let Some((spec, item)) = descriptor
                    .as_ref()
                    .and_then(|command| command.params.get(usize::from(index)))
                    .zip(draft.item())
                {
                    let key = (item.id.clone(), spec.name.clone());
                    let parsed = if value.is_empty() && spec.param_type != ParamType::String {
                        Ok(None)
                    } else {
                        read_value(self.preferences.ui_locale, spec, value).map(Some)
                    };
                    match parsed {
                        Ok(parsed) => {
                            draft.invalid_params.remove(&key);
                            if let Some(args) = draft.item_mut().and_then(entry_args_mut) {
                                if let Some(value) = parsed {
                                    args.insert(spec.name.clone(), value);
                                } else {
                                    args.remove(&spec.name);
                                }
                            }
                        }
                        Err(error) => {
                            draft.invalid_params.insert(key, value.into());
                            return Err(error);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn apply_radial_action(&mut self, action: RadialAction) -> ProjectResult<()> {
        let locale = self.preferences.ui_locale;
        let Some(draft) = &self.ui.radial else {
            return Ok(());
        };
        match action {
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
        let picker_pages = if matches!(action, RadialAction::PickerPage(_)) {
            draft.picker.map_or(0, |picker| {
                self.radial_choices(draft, picker).len().saturating_sub(1) / PICKER_ROWS
            })
        } else {
            0
        };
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
        let draft = self.ui.radial.as_mut().expect("active radial draft");
        match action {
            RadialAction::Entry(index) => {
                if let Some(page) = draft.profile.entries.get(usize::from(index)).cloned() {
                    draft.parents.clear();
                    draft.open_page(page);
                    if index == 2 {
                        draft.preview_state = 2;
                    } else if draft.preview_state == 2 {
                        draft.preview_state = 0;
                    }
                }
            }
            RadialAction::Item(index) => draft.select(usize::from(index)),
            RadialAction::Preview(_) => {
                if let Some(preview) = preview_item {
                    if !draft.preview_actual {
                        if let Some(index) = draft
                            .page()
                            .entries
                            .iter()
                            .position(|entry| entry.id == preview.item.id)
                        {
                            draft.select(index);
                        }
                    } else if preview.availability.is_enabled()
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
            RadialAction::Back => {
                if let Some(page) = draft.parents.pop() {
                    draft.open_page(page);
                }
            }
            RadialAction::OpenChild => {
                if let Some(page) = draft.item().and_then(child).cloned() {
                    draft.parents.push(draft.page.clone());
                    draft.open_page(page);
                }
            }
            RadialAction::NewPage if draft.can_add() => {
                let title = Text::NewSubmenuRadial.get(locale);
                let id = (1..)
                    .map(|n| format!("page-{n}"))
                    .find(|id| !draft.profile.pages.contains_key(id))
                    .expect("finite profile");
                draft.add(
                    MenuNode::submenu(title, &id, None, MenuCondition::Always),
                    None,
                )?;
                draft.profile.pages.insert(
                    id.clone(),
                    MenuPage {
                        title: title.into(),
                        ..MenuPage::default()
                    },
                );
                draft.parents.push(draft.page.clone());
                draft.open_page(id);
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
                    node:
                        MenuNode::Item {
                            command,
                            submenu: Some(_),
                            ..
                        },
                    ..
                }) = draft.item_mut()
                {
                    *command = None;
                }
            }
            RadialAction::AddSlot => draft.start_picker(Picker::Slots),
            RadialAction::Pick(_) => {
                if let Some(choice) = choice {
                    match choice {
                        Choice::Command(command) => bind_command(draft, command)?,
                        Choice::Page(id)
                            if matches!(draft.picker, Some(Picker::Pages { link: true })) =>
                        {
                            let title = draft.profile.pages[&id].title.clone();
                            draft.add(
                                MenuNode::submenu(title, id, None, MenuCondition::Always),
                                None,
                            )?;
                        }
                        Choice::Page(id) if matches!(draft.picker, Some(Picker::MoveItem)) => {
                            move_to_page(draft, &id)?;
                        }
                        Choice::Page(id) => {
                            draft.parents.clear();
                            draft.open_page(id);
                        }
                        Choice::Slot(index) => {
                            let (label, id) = SLOT_CHOICES[index];
                            draft.add(
                                MenuNode::ExtensionSlot {
                                    slot_id: id.into(),
                                    submenu_label: Some(label.into()),
                                },
                                None,
                            )?;
                        }
                    }
                    draft.picker = None;
                }
            }
            RadialAction::ClosePicker => draft.picker = None,
            RadialAction::PickerPage(delta) => {
                draft.picker_page = draft
                    .picker_page
                    .saturating_add_signed(isize::from(delta))
                    .min(picker_pages)
            }
            RadialAction::ItemPage(delta) => {
                let page = draft.item_page.saturating_add_signed(isize::from(delta));
                draft.select(page * ITEM_ROWS);
            }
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
            RadialAction::Move(delta) => {
                let from = draft.selected;
                let to = from.saturating_add_signed(isize::from(delta));
                if from < draft.page().entries.len() && to < draft.page().entries.len() {
                    draft.page_mut().entries.swap(from, to);
                    draft.select(to);
                }
            }
            RadialAction::Layout => toggle_layout(draft)?,
            RadialAction::Direction(slot) => change_direction(draft, slot)?,
            RadialAction::Condition => {
                if let Some(MenuEntry {
                    node: MenuNode::Item { when, .. },
                    ..
                }) = draft.item_mut()
                {
                    let next = CONDITIONS
                        .iter()
                        .position(|(_, condition)| condition == when)
                        .map_or(0, |index| (index + 1) % CONDITIONS.len());
                    *when = CONDITIONS[next].1.clone();
                }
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

fn bind_command(draft: &mut RadialDraft, command: MenuCommand) -> ProjectResult<()> {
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
                ..
            } = &mut entry.node
        {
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
        }
    } else {
        draft.add(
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

fn toggle_layout(draft: &mut RadialDraft) -> ProjectResult<()> {
    let page = draft.page_mut();
    if page.layout == MenuLayout::Fixed {
        page.layout = MenuLayout::Automatic;
    } else {
        set_fixed_layout(page)?;
    }
    Ok(())
}

fn set_fixed_layout(page: &mut MenuPage) -> ProjectResult<()> {
    if page.entries.len() > 8 {
        return Err(invalid("固定方向每层最多八项，请先把部分项目移到子菜单"));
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

fn move_to_page(draft: &mut RadialDraft, id: &str) -> ProjectResult<()> {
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
                .ok_or_else(|| invalid("目标页面方向已满"))?,
        )
    } else {
        None
    };
    if destination.entries.len() >= 12 {
        return Err(invalid("目标页面已满"));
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

fn change_direction(draft: &mut RadialDraft, slot: u8) -> ProjectResult<()> {
    if slot >= 8 || draft.item().is_none() || draft.preview_actual {
        return Ok(());
    }
    let index = draft.selected;
    let page = draft.page_mut();
    if page.layout != MenuLayout::Fixed {
        set_fixed_layout(page)?;
    }
    let from = page.entries[index].direction;
    if from != Some(slot) {
        if let Some(other) = page
            .entries
            .iter_mut()
            .find(|entry| entry.direction == Some(slot))
        {
            other.direction = from;
        }
        page.entries[index].direction = Some(slot);
    }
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
