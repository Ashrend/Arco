use std::f32::consts::{PI, TAU};

use arco_presentation::ui::{Action, Color, Font, Frame, RadialAction, Rect, Sector, tokens};

use crate::platform::radial_menu::MenuItem;

pub(in crate::platform::ui) const MENU_RADIUS_COMPACT: f32 = 182.;
pub(in crate::platform::ui) const MENU_RADIUS_LARGE: f32 = 212.;
pub(in crate::platform::ui) const PREVIEW_RADIUS: f32 = 212.;

#[derive(Clone, Copy, PartialEq, Eq)]
enum WheelMode {
    Runtime,
    Trial,
    Edit,
}

pub(in crate::platform::ui) struct Wheel {
    pub ring: Sector,
    pub hub: Sector,
    pub slices: Vec<WheelSlice>,
    fixed_editor: bool,
    mode: WheelMode,
}

pub(in crate::platform::ui) struct WheelSlice {
    pub sector: Sector,
    pub item: Option<usize>,
}

impl Wheel {
    pub fn for_menu(items: &[MenuItem], origin: [f32; 2], bounds: Rect) -> Self {
        let radius = if items.len() > 8 {
            MENU_RADIUS_LARGE
        } else {
            MENU_RADIUS_COMPACT
        };
        Self::layout(items, origin, bounds, radius, false, WheelMode::Runtime)
    }

    pub fn for_preview(items: &[MenuItem], canvas: Rect) -> Self {
        Self::layout(
            items,
            canvas.center(),
            canvas.inset(4.),
            PREVIEW_RADIUS,
            false,
            WheelMode::Trial,
        )
    }

    pub fn for_editor(items: &[MenuItem], canvas: Rect, fixed: bool) -> Self {
        Self::layout(
            items,
            canvas.center(),
            canvas.inset(4.),
            PREVIEW_RADIUS,
            fixed,
            WheelMode::Edit,
        )
    }

    fn layout(
        items: &[MenuItem],
        origin: [f32; 2],
        bounds: Rect,
        radius: f32,
        fixed_editor: bool,
        mode: WheelMode,
    ) -> Self {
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
        let ring_inner = radius * 0.41;
        let ring = Sector {
            center,
            inner: ring_inner,
            outer: radius,
            angle: 0.,
            half_angle: PI,
        };
        // Leave a clear transparent annular gap between the outer ring and the floating center hub.
        let hub_gap = (radius * 0.065).clamp(7., 12.);
        let hub = Sector {
            center,
            inner: 0.,
            outer: (ring_inner - hub_gap).max(0.),
            angle: 0.,
            half_angle: PI,
        };
        let fixed = fixed_editor || items.iter().any(|item| item.item.direction.is_some());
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
        let pad = (radius * 0.025).clamp(3., 5.);
        let sector_inner = (ring_inner + pad).min(radius);
        let sector_outer = (radius - pad).max(sector_inner);
        let gap = (5.5 / radius.max(1.)).min(step * 0.16);
        let slices = slots
            .into_iter()
            .enumerate()
            .map(|(slot, item)| WheelSlice {
                sector: Sector {
                    center,
                    inner: sector_inner,
                    outer: sector_outer,
                    angle: start + slot as f32 * step,
                    half_angle: (step - gap) * 0.5,
                },
                item,
            })
            .collect();
        Self {
            ring,
            hub,
            slices,
            fixed_editor,
            mode,
        }
    }

    pub fn item_at(&self, point: [f32; 2]) -> Option<usize> {
        self.slices
            .iter()
            .find(|slice| slice.sector.contains(point))
            .and_then(|slice| slice.item)
    }

    pub fn add_direction_at(&self, point: [f32; 2]) -> Option<u8> {
        self.fixed_editor
            .then(|| {
                self.slices
                    .iter()
                    .position(|slice| slice.item.is_none() && slice.sector.contains(point))
                    .map(|slot| slot as u8)
            })
            .flatten()
    }

    pub fn draw_add_targets(&self, frame: &mut Frame, hovered: Option<u8>) {
        if !self.fixed_editor {
            return;
        }
        for (slot, slice) in self
            .slices
            .iter()
            .enumerate()
            .filter(|(_, slice)| slice.item.is_none())
        {
            let slot = slot as u8;
            let sector = slice.sector;
            let [x, y] = sector.midpoint();
            let anchor = Rect::new(x - 15., y - 15., 30., 30.);
            frame.sector_region(
                sector,
                anchor,
                Action::Radial(RadialAction::AddAtDirection(slot)),
            );
            if frame.paints() {
                let active = hovered == Some(slot);
                let color = if active {
                    frame.colors.accent
                } else {
                    frame.colors.secondary
                };
                let stroke = if active {
                    color
                } else {
                    with_opacity(color, 128)
                };
                if active {
                    frame.sector(sector, 0., frame.colors.selected);
                }
                dashed_outline(frame, sector, stroke);
                frame.fitted_text(anchor, "+", 27., color, Font::Semibold);
            }
        }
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
        let dark = palette.surface[0] < 128;

        // Annular drop shadow so the center hole stays completely airy and transparent.
        let ring_shade = Sector {
            center: [self.ring.center[0], self.ring.center[1] + 4.],
            ..self.ring
        };
        frame.sector(
            ring_shade,
            -16.,
            with_opacity(palette.shadow_flyout, opacity),
        );

        // Translucent Fluent 2 acrylic-style outer ring track.
        let ring_fill = if dark {
            [28, 27, 33, 214]
        } else {
            [244, 243, 248, 206]
        };
        let ring_stroke = if dark {
            [255, 255, 255, 30]
        } else {
            [205, 202, 214, 215]
        };
        frame.acrylic_sector(self.ring, with_opacity(ring_fill, opacity));
        frame.sector(self.ring, 1.5, with_opacity(ring_stroke, opacity));

        // Floating translucent center hub separated by the open annular gap.
        let has_active_highlight = selected.is_some()
            || hovered.is_some_and(|index| {
                self.mode == WheelMode::Edit || items[index].availability.is_enabled()
            });
        let hub_shade = Sector {
            center: [self.hub.center[0], self.hub.center[1] + 3.],
            ..self.hub
        };
        frame.sector(
            hub_shade,
            -10.,
            with_opacity(
                [0, 0, 0, (u16::from(palette.shadow_flyout[3]) * 2 / 3) as u8],
                opacity,
            ),
        );
        let hub_fill = if dark {
            [30, 29, 36, 222]
        } else {
            [252, 251, 255, 220]
        };
        let hub_stroke = if has_active_highlight {
            [palette.accent[0], palette.accent[1], palette.accent[2], 185]
        } else if dark {
            [255, 255, 255, 36]
        } else {
            [206, 204, 214, 220]
        };
        frame.acrylic_sector(self.hub, with_opacity(hub_fill, opacity));
        frame.sector(
            self.hub,
            if has_active_highlight { 1.8 } else { 1.2 },
            with_opacity(hub_stroke, opacity),
        );

        for slice in &self.slices {
            let Some(index) = slice.item else {
                if !self.fixed_editor {
                    let empty_stroke = if dark {
                        [255, 255, 255, 22]
                    } else {
                        [170, 168, 180, 64]
                    };
                    frame.sector(slice.sector, 1., with_opacity(empty_stroke, opacity));
                }
                continue;
            };
            let item = &items[index];
            let enabled = self.mode == WheelMode::Edit || item.availability.is_enabled();
            let is_selected = selected == Some(index);
            let highlighted = is_selected || hovered == Some(index) && enabled;
            let (fill, stroke, text) = match (highlighted, enabled) {
                (true, true) => (palette.selected, palette.accent, palette.accent),
                (true, false) => (
                    if dark {
                        [44, 42, 50, 215]
                    } else {
                        [244, 240, 250, 220]
                    },
                    palette.accent,
                    palette.disabled,
                ),
                (false, true) => (
                    if dark {
                        [48, 47, 54, 230]
                    } else {
                        [255, 255, 255, 236]
                    },
                    if dark {
                        [255, 255, 255, 24]
                    } else {
                        [216, 214, 224, 185]
                    },
                    palette.text,
                ),
                (false, false) => (
                    if dark {
                        [36, 36, 40, 170]
                    } else {
                        [242, 242, 245, 175]
                    },
                    if dark {
                        [255, 255, 255, 16]
                    } else {
                        [210, 210, 216, 130]
                    },
                    palette.disabled,
                ),
            };
            let label = label_rect(slice.sector);
            frame.sector(slice.sector, 0., with_opacity(fill, opacity));
            frame.sector(
                slice.sector,
                if highlighted { 1.8 } else { 1. },
                with_opacity(stroke, opacity),
            );
            if highlighted && enabled {
                let indicator = Sector {
                    inner: (slice.sector.outer - 3.6).max(slice.sector.inner),
                    outer: slice.sector.outer - 0.6,
                    half_angle: slice.sector.half_angle * 0.62,
                    ..slice.sector
                };
                frame.sector(indicator, 0., with_opacity(palette.accent, opacity));
            }
            frame.sector_region(slice.sector, label, action(index));
            if frame.paints() {
                let title = if self.mode != WheelMode::Runtime {
                    let label = item.item.label.trim_end_matches([' ', '·']);
                    if label.is_ascii()
                        && label.len() > 12
                        && let Some((first, rest)) = label.split_once(' ')
                    {
                        format!("{first}\n{rest}")
                    } else {
                        label.to_owned()
                    }
                } else if item.item.submenu.is_some() {
                    format!("{} ›", item.item.label.trim_end_matches([' ', '·']))
                } else {
                    item.item.label.clone()
                };
                frame.fitted_text(
                    label,
                    title,
                    tokens::FONT_BUTTON,
                    with_opacity(text, opacity),
                    Font::Semibold,
                );
            }
        }
    }

    pub fn hub_text(&self, frame: &mut Frame, title: &str, detail: &str, opacity: u8) {
        let [x, y] = self.hub.center;
        let radius = self.hub.outer;
        let half = radius * 0.78;
        if self.mode != WheelMode::Runtime {
            frame.fitted_text(
                Rect::new(x - half, y - half * 0.5, 2. * half, half),
                title,
                tokens::FONT_BODY,
                with_opacity(frame.colors.text, opacity),
                Font::Semibold,
            );
            return;
        }
        frame.fitted_text(
            Rect::new(x - half, y - radius * 0.56, 2. * half, radius * 0.60),
            title,
            (radius * 0.32).min(24.),
            with_opacity(frame.colors.text, opacity),
            Font::Semibold,
        );
        frame.fitted_text(
            Rect::new(x - half, y + radius * 0.12, 2. * half, radius * 0.32),
            detail,
            (radius * 0.23).min(17.),
            with_opacity(frame.colors.secondary, opacity),
            Font::Regular,
        );
    }

    pub fn hub_action(&self, frame: &mut Frame, action: Action) {
        let [x, y] = self.hub.center;
        let radius = self.hub.outer * 0.60;
        let anchor = Rect::new(x - radius, y - radius, radius * 2., radius * 2.);
        frame.sector_region(self.hub, anchor, action);
    }
}

fn dashed_outline(frame: &mut Frame, sector: Sector, color: Color) {
    let start = sector.angle - sector.half_angle;
    let end = sector.angle + sector.half_angle;
    let point = |angle: f32, radius: f32| {
        let (sin, cos) = angle.sin_cos();
        [
            sector.center[0] + cos * radius,
            sector.center[1] + sin * radius,
        ]
    };
    for radius in [sector.inner + 1., sector.outer - 1.] {
        let step = (end - start) / 10.;
        for dash in 0..10 {
            let angle = start + step * dash as f32;
            frame.line(
                point(angle, radius),
                point(angle + step * 0.6, radius),
                1.4,
                color,
            );
        }
    }
    for angle in [start + 0.009, end - 0.009] {
        let step = (sector.outer - sector.inner) / 7.;
        for dash in 0..7 {
            let radius = sector.inner + step * dash as f32;
            frame.line(
                point(angle, radius),
                point(angle, radius + step * 0.6),
                1.4,
                color,
            );
        }
    }
}

fn label_rect(sector: Sector) -> Rect {
    let band = (sector.outer - sector.inner).max(0.);
    let inset = Sector {
        inner: sector.inner + 2.5,
        outer: sector.outer - 3.5,
        half_angle: (sector.half_angle - 2. / sector.inner.max(1.)).max(0.),
        ..sector
    };
    let max_h = (band * 0.84).min(sector.outer * 0.52);
    let (sin, cos) = sector.angle.sin_cos();
    let mut best = Rect::new(sector.midpoint()[0], sector.midpoint()[1], 0., 0.);
    let mut best_score = -1.;
    for radial_t in [0.52, 0.58, 0.64] {
        let radius = sector.inner + band * radial_t;
        let x = sector.center[0] + cos * radius;
        let y = sector.center[1] + sin * radius;
        for height_t in [0.22, 0.30, 0.40, 0.52, 0.66, 0.82] {
            let height = max_h * height_t;
            let half_h = height * 0.5;
            let mut low = 0.;
            let mut high = sector.outer * 0.90;
            for _ in 0..8 {
                let half_w = (low + high) * 0.5;
                let nearest_x = ((x - sector.center[0]).abs() - half_w).max(0.);
                let nearest_y = ((y - sector.center[1]).abs() - half_h).max(0.);
                if nearest_x.hypot(nearest_y) >= inset.inner
                    && [-half_w, half_w].into_iter().all(|dx| {
                        [-half_h, half_h]
                            .into_iter()
                            .all(|dy| inset.contains([x + dx, y + dy]))
                    })
                {
                    low = half_w;
                } else {
                    high = half_w;
                }
            }
            let width = 2. * low;
            // Favor wide horizontal boxes so CJK and mixed labels stay readable on diagonal slices.
            let score = width * height.min(width * 0.72);
            if score > best_score {
                best_score = score;
                best = Rect::new(x - low, y - half_h, width, height);
            }
        }
    }
    best
}

fn with_opacity(mut color: Color, opacity: u8) -> Color {
    color[3] = (u16::from(color[3]) * u16::from(opacity) / 255) as u8;
    color
}
