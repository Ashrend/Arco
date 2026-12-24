use super::{
    ViewportWindow,
    motion::{scroll_bar, scroll_rows},
};
use crate::project::ProjectResult;
use arco_presentation::ui::{Action, Align, Frame, Rect, ScrollKind, i18n::Text, tokens};
use std::path::PathBuf;

pub(super) fn folder() -> std::io::Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name("Plugins"))
}

impl ViewportWindow {
    pub(in crate::platform) fn scan_plugins(&mut self) {
        let prefs = &self.preferences;
        match folder().and_then(|path| {
            arco_plugins::Registry::scan(&path, &prefs.trusted_plugins, prefs.plugin_safe_mode)
        }) {
            Ok(registry) => {
                self.plugins = registry;
                self.plugin_error = None;
            }
            Err(e) => {
                self.plugin_error = Some(e.to_string());
                if prefs.plugin_safe_mode {
                    self.plugins = Default::default();
                }
            }
        }
        self.ui.scene_control_kind = 0;
        self.ui.camera_ease = 0;
        self.sync_plugin_colors();
        self.chart.bind_stage(self.plugins.stage_library());
        self.chart.bind_curves(self.plugins.curve_library());
        self.check_chart_plugins();
    }

    pub(in crate::platform) fn check_chart_plugins(&mut self) {
        let missing = arco_aff::plugin_colors(self.chart.editor.chart())
            .find(|key| !self.playfield.note_skin.plugin_colors.contains_key(*key))
            .copied()
            .or_else(|| {
                self.chart.editor.chart().entries().find_map(|(_, event)| {
                    let arco_chart::EventKind::Arc(arc) = &event.kind else {
                        return None;
                    };
                    let curve = arc.spec.plugin_curve.as_ref()?;
                    curve.samples().is_none().then_some(curve.key)
                })
            });
        let missing = missing.or_else(|| {
            let chart = self.chart.editor.chart();
            chart
                .entries()
                .filter_map(|(_, event)| event.kind.stage_key())
                .find(|key| chart.stage_library().get(key).is_none())
        });
        if let Some(key) = missing {
            self.announce_warning(format!(
                "{} · {}",
                Text::MissingPlugin.get(self.preferences.ui_locale),
                key.as_str()
            ));
        }
    }

    pub(in crate::platform) fn sync_plugin_colors(&mut self) {
        self.playfield.note_skin.plugin_colors = self
            .plugins
            .colors
            .iter()
            .map(|c| (c.key, c.gradient))
            .collect();
    }

    pub(super) fn plugin_action(&mut self, action: Action) -> ProjectResult<()> {
        if self.chart.is_playing() || self.obs.is_recording() || self.has_playback_flow() {
            return Ok(());
        }
        let mut prefs = self.preferences.clone();
        match action {
            Action::PluginSafeMode => prefs.plugin_safe_mode = !prefs.plugin_safe_mode,
            Action::TogglePlugin(i) if !prefs.plugin_safe_mode => {
                let Some(pkg) = self.plugins.packages.get(i) else {
                    return Ok(());
                };
                if pkg.id.is_empty() {
                    return Ok(());
                }
                if prefs.trusted_plugins.get(&pkg.id) == Some(&pkg.digest) {
                    prefs.trusted_plugins.remove(&pkg.id);
                } else if pkg.error.is_none() {
                    prefs
                        .trusted_plugins
                        .insert(pkg.id.clone(), pkg.digest.clone());
                }
            }
            Action::PluginsReload => self.ui.reset_scroll(ScrollKind::Panel),
            _ => return Ok(()),
        }
        if action != Action::PluginsReload {
            prefs.save(&self.preferences_path)?;
            self.preferences = prefs;
        }
        self.scan_plugins();
        self.window.request_redraw();
        Ok(())
    }

    pub(super) fn plugin_settings(&self, frame: &mut Frame, body: Rect) {
        let idle =
            !self.chart.is_playing() && !self.obs.is_recording() && !self.has_playback_flow();
        draw_plugins(
            frame,
            body,
            &self.plugins,
            &self.preferences,
            self.plugin_error.as_deref(),
            idle,
            self.ui.scroll(ScrollKind::Panel),
        );
    }
}

fn draw_plugins(
    frame: &mut Frame,
    body: Rect,
    plugins: &arco_plugins::Registry,
    prefs: &crate::project::Preferences,
    error: Option<&str>,
    idle: bool,
    scroll: super::motion::SmoothScroll,
) {
    let locale = frame.font_locale;
    let safe = prefs.plugin_safe_mode;
    let w = (body.width - 24.) / 3.;
    for (i, action, text, enable) in [
        (0., Action::PluginsFolder, Text::PluginsFolder, true),
        (1., Action::PluginsReload, Text::PluginsReload, idle),
    ] {
        frame.button(
            Rect::new(body.x + i * (w + 12.), body.y, w, 48.),
            action,
            text.get(locale),
            tokens::FONT_BUTTON,
            enable,
            false,
        );
    }
    frame.toggle_row(
        Rect::new(body.right() - w, body.y, w, 48.),
        Text::PluginSafeMode.get(locale),
        Action::PluginSafeMode,
        safe,
        idle,
    );
    let hint = error.unwrap_or_else(|| Text::PluginHelp.get(locale));
    frame.text(
        Rect::new(body.x, body.y + 54., body.width, 36.),
        hint,
        tokens::FONT_CAPTION,
        frame.colors.secondary,
        Align::Left,
    );
    let list = Rect::new(body.x, body.y + 100., body.width - 20., body.height - 100.);
    if plugins.packages.is_empty() {
        frame.text(
            list,
            Text::NoPlugins.get(locale),
            tokens::FONT_BODY,
            frame.colors.secondary,
            Align::Center,
        );
        return;
    }

    let count = plugins.packages.len();
    let pitch = 112.;
    scroll_rows(
        frame,
        list,
        ScrollKind::Panel,
        scroll,
        count,
        pitch,
        |frame, i, y| {
            let p = &plugins.packages[i];
            let area = Rect::new(list.x, y, list.width, pitch - 10.);
            frame.card_section(area);
            let trusted = prefs.trusted_plugins.get(&p.id) == Some(&p.digest);
            let label = frame.label_value(|| format!("{}  {}  ·  {}", p.name, p.version, p.author));
            frame.toggle_row(
                Rect::new(area.x + 18., y + 8., area.width - 36., 48.),
                &label,
                Action::TogglePlugin(i),
                !safe && trusted,
                idle && !safe && (trusted || p.error.is_none()),
            );
            let info = frame.label_value(|| {
                p.error.clone().unwrap_or_else(|| {
                    if p.enabled {
                        format!(
                            "{}  ·  {}",
                            p.id,
                            [
                                (p.colors, Text::PluginColors.get(locale)),
                                (p.curves, Text::PluginCurves.get(locale)),
                                (p.controls, "SceneControl"),
                                (p.cameras, "Camera")
                            ]
                            .into_iter()
                            .filter(|(n, _)| *n > 0)
                            .map(|(n, name)| format!("{n} {name}"))
                            .collect::<Vec<_>>()
                            .join("  ·  ")
                        )
                    } else {
                        p.id.clone()
                    }
                })
            });
            frame.text(
                Rect::new(area.x + 18., y + 55., area.width - 36., 34.),
                &info,
                tokens::FONT_CAPTION,
                if p.error.is_some() {
                    frame.colors.error
                } else {
                    frame.colors.secondary
                },
                Align::Left,
            );
        },
    );
    scroll_bar(
        frame,
        list,
        Action::PanelScroll,
        scroll,
        count as f32 * pitch,
    );
}
