use arco_presentation::ui::i18n::{self, Text};
use std::{fs, io, path::PathBuf};

use arco_editor::{
    Availability, CommandArgs, CommandId, CommandInvocation, CommandReadContext, EditOrigin,
    MenuNode, MenuScript, ParamSpec, ParamType, ParamValue, RadialMenuModel, RadialMenuProfile,
    ResolvedMenuItem, TargetSelector,
};
use arco_script::{ScriptToolInfo, ScriptToolKind};

use super::ViewportWindow;
use crate::project::{ProjectResult, write_atomic};

pub(super) struct MenuItem {
    pub item: ResolvedMenuItem,
    pub availability: Availability,
}

pub(super) enum MenuBinding {
    Native(CommandId),
    Script(MenuScript),
}

impl MenuBinding {
    pub fn matches(
        &self,
        command: Option<&CommandInvocation>,
        script: Option<&MenuScript>,
    ) -> bool {
        match self {
            Self::Native(id) => command.is_some_and(|command| command.id == *id),
            Self::Script(binding) => script
                .is_some_and(|script| binding.file == script.file && binding.tool == script.tool),
        }
    }
}

pub(super) struct MenuCommand {
    pub label: String,
    pub detail: String,
    pub binding: MenuBinding,
    pub params: Vec<ParamSpec>,
}

impl MenuCommand {
    pub(super) fn display_label<'a>(
        &self,
        label: &'a str,
        locale: arco_presentation::ui::FontLocale,
    ) -> &'a str {
        match self.binding {
            MenuBinding::Native(_) => i18n::builtin(label, locale),
            MenuBinding::Script(_) => label,
        }
    }
}

impl ViewportWindow {
    fn radial_menu_path(&self) -> PathBuf {
        self.preferences_path.with_file_name("RadialMenu.json")
    }

    pub(super) fn load_radial_menu(&mut self) {
        let locale = self.preferences.ui_locale;
        let result = match fs::read(crate::project::config_read_path(&self.radial_menu_path())) {
            Ok(bytes) => self.decode_radial_menu(&bytes).map(Some),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        };
        match result {
            Ok(Some(profile)) => self.radial_menu.set_profile(profile),
            Ok(None) => {}
            Err(error) => self.announce(i18n::menu_settings_error(locale, error)),
        }
    }

    pub(super) fn decode_radial_menu(&self, bytes: &[u8]) -> ProjectResult<RadialMenuProfile> {
        let profile = serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))?;
        self.validate_radial_menu(&profile)?;
        Ok(profile)
    }

    pub(super) fn apply_radial_menu(&mut self, profile: RadialMenuProfile) -> ProjectResult<()> {
        self.validate_radial_menu(&profile)?;
        if let Some(directory) = self.preferences_path.parent() {
            fs::create_dir_all(directory)?;
        }
        write_atomic(
            &self.radial_menu_path(),
            &serde_json::to_vec_pretty(&profile)?,
        )?;
        self.radial_menu.set_profile(profile);
        self.close_marking_menu();
        self.window.request_redraw();
        Ok(())
    }

    pub(super) fn validate_radial_menu(&self, profile: &RadialMenuProfile) -> ProjectResult<()> {
        let locale = self.preferences.ui_locale;
        profile.validate().map_err(io::Error::other)?;
        for page in profile.pages.values() {
            for entry in &page.entries {
                let MenuNode::Item { label, command, .. } = &entry.node else {
                    continue;
                };
                let result = if let Some(command) = command {
                    let Some(params) = self.native_menu_params(&command.id) else {
                        return Err(io::Error::other(i18n::unknown_command(
                            locale,
                            &page.title,
                            command.id.as_str(),
                            label,
                        ))
                        .into());
                    };
                    if command.target != TargetSelector::Selection {
                        return Err(io::Error::other(
                            i18n::menu_commands_use_the_current_selection(
                                locale,
                                &page.title,
                                label,
                            ),
                        )
                        .into());
                    }
                    validate_args(locale, command.id.as_str(), params, &command.args)
                } else if let Some(script) = &entry.script {
                    self.global_menu_tool(script).map_or(Ok(()), |tool| {
                        validate_args(locale, "", script_params(tool), &script.args)
                    })
                } else {
                    Ok(())
                };
                result.map_err(|error| {
                    io::Error::other(format!("{} / {label} · {error}", page.title))
                })?;
            }
        }
        Ok(())
    }

    fn native_menu_params(&self, id: &CommandId) -> Option<&[ParamSpec]> {
        match id.as_str() {
            "view.toggle_grid" | "agent.proposal.accept" | "agent.proposal.reject" => Some(&[]),
            _ => self
                .commands
                .descriptor(id)
                .map(|desc| desc.params.as_slice()),
        }
    }

    fn global_menu_tool(&self, script: &MenuScript) -> Option<&ScriptToolInfo> {
        let mut matches = self
            .global_menu_tools
            .iter()
            .filter(|tool| tool.source_name == script.file && tool.name == script.tool);
        let tool = matches.next()?;
        matches.next().is_none().then_some(tool)
    }

    pub(super) fn menu_command_catalog(&self) -> Vec<MenuCommand> {
        let locale = self.preferences.ui_locale;
        let mut commands: Vec<_> = self
            .commands
            .descriptors()
            .into_iter()
            .map(|desc| MenuCommand {
                label: desc.title.clone(),
                detail: desc.id.as_str().to_owned(),
                binding: MenuBinding::Native(desc.id.clone()),
                params: desc.params.clone(),
            })
            .collect();
        commands.push(MenuCommand {
            label: Text::ToggleGrid.get(locale).into(),
            detail: "view.toggle_grid".into(),
            binding: MenuBinding::Native(CommandId::new("view.toggle_grid")),
            params: vec![],
        });
        commands.extend(self.global_menu_tools.iter().filter_map(|tool| {
            let script = MenuScript {
                file: tool.source_name.clone(),
                tool: tool.name.clone(),
                args: CommandArgs::new(),
            };
            self.global_menu_tool(&script)?;
            Some(MenuCommand {
                label: tool.name.clone(),
                detail: tool.source_name.clone(),
                binding: MenuBinding::Script(script),
                params: script_params(tool).to_vec(),
            })
        }));
        commands
    }

    pub(super) fn resolve_menu(
        &self,
        model: &RadialMenuModel,
        page: &str,
        context: &CommandReadContext<'_>,
    ) -> Vec<MenuItem> {
        let locale = self.preferences.ui_locale;
        model
            .resolve_page(page, context, &self.commands)
            .into_iter()
            .filter_map(|mut item| {
                let display = super::ui::radial::menu_label(&item.id, &item.label, locale);
                if display != item.label {
                    item.label = display.to_owned();
                }
                let availability = if let Some(script) = &item.script {
                    if let Some(tool) = self.global_menu_tool(script) {
                        match validate_args(locale, "", script_params(tool), &script.args) {
                            Ok(()) if !context.editor.has_operation() => {
                                let mut invocation = CommandInvocation::new(tool.id.clone());
                                invocation.args.clone_from(&script.args);
                                item.command = Some(invocation);
                                Availability::Enabled
                            }
                            Ok(()) => Availability::Disabled(
                                Text::AnOperationIsInProgress.get(locale).into(),
                            ),
                            Err(error) => Availability::Disabled(error),
                        }
                    } else {
                        Availability::Disabled(
                            Text::ScriptMissingOrNameIsAmbiguous.get(locale).into(),
                        )
                    }
                } else if let Some(command) = &item.command {
                    match command.id.as_str() {
                        "view.toggle_grid" => Availability::Enabled,
                        "agent.proposal.accept" => self
                            .commands
                            .availability(&CommandId::new("proposal.accept"), context),
                        "agent.proposal.reject" => self
                            .commands
                            .availability(&CommandId::new("proposal.reject"), context),
                        _ if self.scripts.tool_info(&command.id).is_some() => {
                            if context.editor.has_operation() {
                                Availability::Disabled(
                                    Text::AnOperationIsInProgress.get(locale).into(),
                                )
                            } else {
                                Availability::Enabled
                            }
                        }
                        _ => self.commands.availability(&command.id, context),
                    }
                } else {
                    Availability::Enabled
                };
                if let Some(command) = &mut item.command {
                    command.origin = EditOrigin::MarkingMenu;
                    if let Some(params) = self.native_menu_params(&command.id) {
                        for spec in params {
                            if let Some(value) = &spec.default {
                                command
                                    .args
                                    .entry(spec.name.clone())
                                    .or_insert_with(|| value.clone());
                            }
                        }
                    }
                }
                availability
                    .is_visible()
                    .then_some(MenuItem { item, availability })
            })
            .collect()
    }
}

fn script_params(tool: &ScriptToolInfo) -> &[ParamSpec] {
    match &tool.kind {
        ScriptToolKind::Parameterized(params) => params,
        _ => &[],
    }
}

pub(super) fn parameter_choices(command: &str, parameter: &str) -> &'static [&'static str] {
    match (command, parameter) {
        ("tool.select_mode", "tool") => &["select", "tap", "hold", "arc", "arctap"],
        ("tool.arc.set_curve", "curve") => &["s", "b", "si", "so", "sisi", "siso", "sosi", "soso"],
        ("tool.reselect", "field") => &[
            "timing",
            "end_timing",
            "start_position",
            "end_position",
            "lane",
        ],
        _ => &[],
    }
}

fn validate_args(
    locale: arco_presentation::ui::FontLocale,
    command: &str,
    specs: &[ParamSpec],
    args: &CommandArgs,
) -> Result<(), String> {
    if let Some(name) = args
        .keys()
        .find(|name| !specs.iter().any(|spec| &spec.name == *name))
    {
        return Err(i18n::unknown_parameter(locale, name));
    }
    for spec in specs {
        let Some(value) = args.get(&spec.name).or(spec.default.as_ref()) else {
            if spec.required {
                return Err(i18n::missing_parameter(
                    locale,
                    i18n::builtin(&spec.label, locale),
                ));
            }
            continue;
        };
        let typed = match (spec.param_type, value) {
            (ParamType::String, ParamValue::String(_))
            | (ParamType::Int, ParamValue::Int(_))
            | (ParamType::Float, ParamValue::Int(_))
            | (ParamType::Timing, ParamValue::Timing(_))
            | (ParamType::Bool, ParamValue::Bool(_)) => true,
            (ParamType::Float, ParamValue::Float(n)) => n.is_finite(),
            (ParamType::Position, ParamValue::Position(values)) => {
                values.iter().all(|value| value.is_finite())
            }
            (ParamType::List, ParamValue::List(values)) => values.iter().all(|value| match value {
                ParamValue::Float(value) => value.is_finite(),
                ParamValue::String(_) | ParamValue::Bool(_) | ParamValue::Int(_) => true,
                _ => false,
            }),
            _ => false,
        };
        let choices = parameter_choices(command, &spec.name);
        if !typed
            || (!choices.is_empty() && value.as_str().is_none_or(|value| !choices.contains(&value)))
        {
            return Err(i18n::invalid_parameter(
                locale,
                i18n::builtin(&spec.label, locale),
            ));
        }
    }
    Ok(())
}
