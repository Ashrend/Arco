use std::f32::consts::{PI, TAU};

use arcade_presentation::ui::{Action, Color, Font, Frame, Rect, Sector};

use crate::platform::radial_menu::MenuItem;

pub(in crate::platform::ui) struct Wheel {
    pub hub: Sector,
    pub slices: Vec<WheelSlice>,
}

pub(in crate::platform::ui) struct WheelSlice {
    pub sector: Sector,
    pub item: Option<usize>,
}

impl Wheel {
    pub fn for_menu(items: &[MenuItem], origin: [f32; 2], bounds: Rect) -> Self {
        let radius = if items.len() > 8 { 202. } else { 168. };
        Self::layout(items, origin, bounds, radius)
    }

    pub fn for_preview(items: &[MenuItem], canvas: Rect) -> Self {
        Self::layout(items, canvas.center(), canvas.inset(3.), 124.)
    }

    fn layout(items: &[MenuItem], origin: [f32; 2], bounds: Rect, radius: f32) -> Self {
        let margin = 8.;
        let radius = radius
            .min(bounds.width.min(bounds.height) * 0.5 - margin)
            .max(0.);
        let left = bounds.x + radius + margin;
        let top = bounds.y + radius + margin;
        let center = if radius > 0. {
            [
                origin[0].clamp(left, (bounds.right() - radius - margin).max(left)),
                origin[1].clamp(top, (bounds.bottom() - radius - margin).max(top)),
            ]
        } else {
            bounds.center()
        };
        let inner = radius * 0.47;
        let hub = Sector {
            center,
            inner: 0.,
            outer: (inner - 4.).max(0.),
            angle: 0.,
            half_angle: PI,
        };
        let fixed = items.iter().any(|item| item.item.direction.is_some());
        let count = items.len();
        let (start, mut slots) = if fixed {
            (-PI / 2., vec![None; 8])
        } else if count > 4 {
            (PI, vec![None; count.next_multiple_of(2)])
        } else {
            (0., vec![None; count.max(2)])
        };
        for (index, item) in items.iter().enumerate() {
            let slot = item.item.direction.map_or(index, usize::from);
            slots[slot] = Some(index);
        }
        let step = TAU / slots.len() as f32;
        let gap = (4. / radius.max(1.)).min(step * 0.18);
        let slices = slots
            .into_iter()
            .enumerate()
            .map(|(slot, item)| WheelSlice {
                sector: Sector {
                    center,
                    inner,
                    outer: radius,
                    angle: start + slot as f32 * step,
                    half_angle: (step - gap) * 0.5,
                },
                item,
            })
            .collect();
        Self { hub, slices }
    }

    pub fn item_at(&self, point: [f32; 2]) -> Option<usize> {
        self.slices
            .iter()
            .find(|slice| slice.sector.contains(point))
            .and_then(|slice| slice.item)
    }

    pub fn draw(
        &self,
        frame: &mut Frame,
        items: &[MenuItem],
        selected: Option<usize>,
        hovered: Option<usize>,
        opacity: u8,
        action: impl Fn(usize) -> Action,
    ) {
        let palette = frame.colors;
        let disk = Sector {
            outer: self
                .slices
                .first()
                .map_or(self.hub.outer, |slice| slice.sector.outer),
            ..self.hub
        };
        let shade = Sector {
            center: [disk.center[0], disk.center[1] + 3.],
            ..disk
        };
        frame.sector(shade, -15., with_opacity(palette.shadow_flyout, opacity));
        frame.sector(
            disk,
            0.,
            with_opacity(
                [
                    palette.surface[0],
                    palette.surface[1],
                    palette.surface[2],
                    238,
                ],
                opacity,
            ),
        );
        frame.sector(disk, 1., with_opacity(palette.stroke, opacity));
        frame.sector(self.hub, 0., with_opacity(palette.layer, opacity));
        frame.sector(self.hub, 1., with_opacity(palette.stroke, opacity));
        for slice in &self.slices {
            let Some(index) = slice.item else {
                let mut empty = palette.stroke;
                empty[3] = 72;
                frame.sector(slice.sector, 0., with_opacity(empty, opacity));
                continue;
            };
            let item = &items[index];
            let enabled = item.availability.is_enabled();
            let is_selected = selected == Some(index);
            let highlighted = is_selected || hovered == Some(index) && enabled;
            let (fill, stroke, text) = match (highlighted, enabled) {
                (true, true) => (palette.selected, palette.accent, palette.accent),
                (true, false) => (palette.layer, palette.accent, palette.disabled),
                (false, true) => (palette.control, palette.stroke, palette.text),
                (false, false) => (palette.layer, palette.stroke, palette.disabled),
            };
            let label = label_rect(slice.sector);
            frame.sector(slice.sector, 0., with_opacity(fill, opacity));
            frame.sector(
                slice.sector,
                if highlighted { 2. } else { 1. },
                with_opacity(stroke, opacity),
            );
            frame.sector_region(slice.sector, label, action(index));
            if frame.paints() {
                let title = if item.item.submenu.is_some() {
                    format!("{} ›", item.item.label.trim_end_matches([' ', '·']))
                } else {
                    item.item.label.clone()
                };
                frame.fitted_text(
                    label,
                    title,
                    22.,
                    with_opacity(text, opacity),
                    Font::Semibold,
                );
            }
        }
    }

    pub fn hub_text(&self, frame: &mut Frame, title: &str, detail: &str, opacity: u8) {
        let [x, y] = self.hub.center;
        let radius = self.hub.outer;
        let half = radius * 0.76;
        frame.fitted_text(
            Rect::new(x - half, y - radius * 0.58, 2. * half, radius * 0.64),
            title,
            (radius * 0.29).min(24.),
            with_opacity(frame.colors.text, opacity),
            Font::Semibold,
        );
        frame.fitted_text(
            Rect::new(x - half, y + radius * 0.12, 2. * half, radius * 0.31),
            detail,
            (radius * 0.22).min(17.),
            with_opacity(frame.colors.secondary, opacity),
            Font::Regular,
        );
    }

    pub fn hub_action(&self, frame: &mut Frame, action: Action) {
        let [x, y] = self.hub.center;
        let radius = self.hub.outer * 0.55;
        let anchor = Rect::new(x - radius, y - radius, radius * 2., radius * 2.);
        frame.sector_region(self.hub, anchor, action);
    }
}

fn label_rect(sector: Sector) -> Rect {
    let [x, y] = sector.midpoint();
    let height =
        (sector.outer * 0.30).min((sector.inner + sector.outer) * sector.half_angle.sin() * 0.78);
    let inset = Sector {
        inner: sector.inner + 3.,
        outer: sector.outer - 3.,
        half_angle: (sector.half_angle - 3. / sector.inner.max(1.)).max(0.),
        ..sector
    };
    let mut low = 0.;
    let mut high = sector.outer * 0.84;
    for _ in 0..8 {
        let half = (low + high) * 0.5;
        let nearest_x = ((x - sector.center[0]).abs() - half).max(0.);
        let nearest_y = ((y - sector.center[1]).abs() - height * 0.5).max(0.);
        if nearest_x.hypot(nearest_y) >= inset.inner
            && [-half, half].into_iter().all(|dx| {
                [-height * 0.5, height * 0.5]
                    .into_iter()
                    .all(|dy| inset.contains([x + dx, y + dy]))
            })
        {
            low = half;
        } else {
            high = half;
        }
    }
    Rect::new(x - low, y - height * 0.5, 2. * low, height)
}

fn with_opacity(mut color: Color, opacity: u8) -> Color {
    color[3] = (u16::from(color[3]) * u16::from(opacity) / 255) as u8;
    color
}
