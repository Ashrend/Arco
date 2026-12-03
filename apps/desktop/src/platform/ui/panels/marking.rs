use arcade_chart::ArcCurve;
use arcade_editor::{NoteAction, Tool};
use arcade_presentation::ui::{Action, Align, Frame, Layout, Rect, Sprite};

use crate::platform::{
    ViewportWindow,
    edit_panel::action_label,
    ui::{MENU_FADE, MarkingMenu, MarkingPage},
};

impl ViewportWindow {
    pub(super) fn draw_marking_menu(&self, frame: &mut Frame, layout: &Layout, menu: MarkingMenu) {
        let pointer = self.pointer.map(|point| layout.logical_point(point));
        let joints: Vec<_> = menu
            .joints
            .into_iter()
            .flatten()
            .chain([menu.origin])
            .collect();
        let trace = [255, 214, 153, 255];
        for (from, to) in joints
            .iter()
            .copied()
            .zip(joints.iter().copied().skip(1).chain(pointer))
        {
            frame.line(from, to, 3., trace);
        }
        for [x, y] in joints {
            frame.tint(Rect::new(x - 7.5, y - 7.5, 15., 15.), Sprite::Knob, trace);
        }
        if let Some([x, y]) = pointer {
            frame.tint(Rect::new(x - 5., y - 5., 10., 10.), Sprite::Knob, trace);
        }

        frame.block(layout.bounds);
        let elapsed = menu.entered.elapsed().as_secs_f32() / MENU_FADE.as_secs_f32();
        let alpha = (255. * (1. - (1. - elapsed.clamp(0., 1.)).powi(2))).round() as u8;
        for (rect, action, label) in self.menu_choices(menu) {
            let color = if pointer.is_some_and(|point| rect.contains(point)) {
                [120, 200, 220, alpha]
            } else {
                [230, 230, 230, alpha]
            };
            frame.tint(
                Rect::new(
                    rect.x - 8.,
                    rect.y - 8.,
                    rect.width + 16.,
                    rect.height + 16.,
                ),
                Sprite::Tool,
                color,
            );
            frame.text(rect, label, 30., [50, 50, 50, alpha], Align::Center);
            frame.region(rect, action);
        }
    }

    pub(in crate::platform::ui) fn menu_choices(
        &self,
        menu: MarkingMenu,
    ) -> Vec<(Rect, Action, &'static str)> {
        use ArcCurve::{B, S, Si, SiSi, SiSo, So, SoSi, SoSo};
        let editor = &self.chart.editor;
        let actions = if editor.has_operation() {
            vec![
                (Action::Note(NoteAction::Cancel), "取消"),
                (Action::ToggleGrid, "网格线"),
            ]
        } else {
            match menu.page {
                MarkingPage::Root => self.root_menu_actions(),
                MarkingPage::Creation => {
                    let mut actions = vec![
                        (Action::IdleCreation, "不创建"),
                        (Action::Create(Tool::Tap), "Tap"),
                        (Action::Create(Tool::Hold), "Hold"),
                        (Action::Create(Tool::Arc), "Arc ·"),
                        (Action::Create(Tool::ArcTap), "ArcTap ·"),
                        (Action::ToggleCreation, "退出"),
                        (Action::ToggleGrid, "网格线"),
                    ];
                    if !editor.selection().is_empty() {
                        actions.push((Action::Note(NoteAction::Delete), "删除"));
                    }
                    actions
                }
                MarkingPage::Arc => vec![
                    (Action::ToggleArcLine, "切换虚实"),
                    (Action::MoreArcCurves, "更多类型 ·"),
                    (Action::ToggleArcColor, "切换颜色"),
                    (Action::SetArcCurve(B), "B"),
                    (Action::SetArcCurve(So), "So"),
                    (Action::SetArcCurve(Si), "Si"),
                    (Action::SetArcCurve(S), "S"),
                ],
                MarkingPage::MoreCurves => vec![
                    (Action::SetArcCurve(SiSi), "SiSi"),
                    (Action::SetArcCurve(SiSo), "SiSo"),
                    (Action::SetArcCurve(SoSi), "SoSi"),
                    (Action::SetArcCurve(SoSo), "SoSo"),
                ],
                MarkingPage::ArcTap => vec![
                    (Action::SetArcTapStandalone(false), "加在 Arc 上"),
                    (Action::SetArcTapStandalone(true), "单独创建"),
                ],
            }
        };
        let count = actions.len();
        let positions = if count > 4 { count + count % 2 } else { count };
        actions
            .into_iter()
            .enumerate()
            .map(|(i, (action, label))| {
                let degrees =
                    (if count > 4 { 180. } else { 0. }) + 360. * i as f32 / positions as f32;
                let angle = menu_degrees(degrees).to_radians();
                let (sin, cos) = angle.sin_cos();
                let span = 60. + 10. * positions.max(6) as f32;
                let rise = 50. + 12. * positions.max(3) as f32;
                let radius = span * rise / (rise * cos).hypot(span * sin);
                let center = [menu.origin[0] + cos * radius, menu.origin[1] - sin * radius];
                let width = label
                    .chars()
                    .map(|ch| if ch.is_ascii() { 17. } else { 30. })
                    .sum::<f32>()
                    + 32.;
                let size = [width.max(52.), 57.];
                (
                    Rect::new(
                        center[0] - size[0] / 2.,
                        center[1] - size[1] / 2.,
                        size[0],
                        size[1],
                    ),
                    action,
                    label,
                )
            })
            .collect()
    }

    fn root_menu_actions(&self) -> Vec<(Action, &'static str)> {
        use NoteAction::*;
        let valid = self.chart.editor.note_actions(self.chart.show_grid);
        let allowed = |action| {
            valid
                .contains(&action)
                .then(|| (Action::Note(action), action_label(action)))
        };
        [
            allowed(Copy),
            allowed(Cut),
            Some((Action::ToggleGrid, "网格线")),
            allowed(Delete),
            allowed(SnapTiming),
            allowed(Mirror),
            Some((Action::CreateMenu, "点立得")),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

fn menu_degrees(angle: f32) -> f32 {
    let base = (angle / 180.).floor() * 180.;
    let d = (angle - base) / 90. - 1.;
    base + (1.
        + (std::f32::consts::FRAC_PI_2 * d.abs().powf(1.2))
            .sin()
            .copysign(d))
        * 90.
}
