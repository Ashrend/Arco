//! Reusable Fluent 2 desktop UI components and layout helpers.
//!
//! Every desktop control outside the skin-authored play/pause button and song info panel
//! should compose from these primitives so spacing, borders, elevation, hover/press states,
//! and typography stay uniform across rails, side panels, dialogs, settings, and extensions.

use super::{Action, Align, Corners, Elevation, Font, Frame, Layout, Paint, Rect, Sprite};

/// Shared Fluent 2 spacing, sizing, and typography tokens (in design units; 1.5 units = 1 px at 100%).
pub mod tokens {

    pub const PANEL_PAD: f32 = 22.;
    pub const DIALOG_PAD: f32 = 32.;
    pub const HEADER_HEIGHT: f32 = 66.;
    pub const ROW_GAP: f32 = 14.;
    pub const CONTROL_GAP: f32 = 12.;
    pub const SETTING_CARD_HEIGHT: f32 = 100.;
    pub const SETTING_CARD_PITCH: f32 = 112.;
    pub const TOGGLE_WIDTH: f32 = 66.;
    pub const TOGGLE_HEIGHT: f32 = 34.;
    pub const FOOTER_MARGIN: f32 = 28.;
    pub const FOOTER_GAP: f32 = 14.;
    pub const FOOTER_WIDTH: f32 = 200.;
    pub const FOOTER_HEIGHT: f32 = 50.;
    pub const FONT_PAGE_TITLE: f32 = 44.;
    pub const FONT_DIALOG_TITLE: f32 = 34.;
    pub const FONT_PANEL_TITLE: f32 = 28.;
    pub const FONT_CARD_TITLE: f32 = 26.;
    pub const FONT_BODY: f32 = 24.;
    pub const FONT_BUTTON: f32 = 22.;
    pub const FONT_SUBTITLE: f32 = 21.;
    pub const FONT_CAPTION: f32 = 20.;
}

/// One option inside a Fluent 2 segmented control or tab strip.
#[derive(Clone, Copy, Debug)]
pub struct SegmentedItem<'a> {
    pub action: Action,
    pub label: &'a str,
    pub active: bool,
    pub enabled: bool,
}

impl<'a> SegmentedItem<'a> {
    pub const fn new(action: Action, label: &'a str, active: bool) -> Self {
        Self {
            action,
            label,
            active,
            enabled: true,
        }
    }

    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// Lightweight vertical flow helper that eliminates manual `y += ...` coordinate arithmetic.
#[derive(Clone, Copy, Debug)]
pub struct FluentColumn {
    bounds: Rect,
    cursor_y: f32,
    gap: f32,
}

impl FluentColumn {
    pub fn new(bounds: Rect, gap: f32) -> Self {
        Self {
            bounds,
            cursor_y: bounds.y,
            gap,
        }
    }

    /// Allocates the next vertical slot of `height` units, advancing the cursor by `height + gap`.
    pub fn next(&mut self, height: f32) -> Rect {
        let rect = Rect::new(self.bounds.x, self.cursor_y, self.bounds.width, height);
        self.cursor_y += height + self.gap;
        rect
    }

    /// Adds extra vertical spacing without allocating a widget.
    pub fn skip(&mut self, space: f32) {
        self.cursor_y += space;
    }

    /// Returns whether another `height` slot still fits inside the column bounds.
    pub fn fits(&self, height: f32) -> bool {
        self.cursor_y + height <= self.bounds.bottom()
    }

    /// Returns the remaining vertical rectangle for a list or scroll container.
    pub fn remaining(&self) -> Rect {
        Rect::new(
            self.bounds.x,
            self.cursor_y,
            self.bounds.width,
            (self.bounds.bottom() - self.cursor_y).max(0.),
        )
    }

    /// Allocates a row of `height` and splits it horizontally into `columns` equal cells.
    pub fn split_row(&mut self, height: f32, columns: usize, gap: f32) -> Vec<Rect> {
        let row = self.next(height);
        split_horizontal(row, columns, gap)
    }
}

/// Computes a centered dialog rectangle clamped safely inside the window bounds at any aspect ratio.
pub fn dialog_rect(layout: &Layout, ideal_width: f32, ideal_height: f32) -> Rect {
    let margin_x = 32.;
    let margin_y = 24.;
    let width = ideal_width
        .min((layout.bounds.width - margin_x * 2.).max(320.))
        .max(320.);
    let height = ideal_height
        .min((layout.bounds.height - margin_y * 2.).max(220.))
        .max(220.);
    Rect::new(
        ((layout.bounds.width - width) * 0.5).max(0.),
        ((layout.bounds.height - height) * 0.5).max(0.),
        width,
        height,
    )
}

/// Seat a drawer flush with the inner edge of its toolbar.
pub fn drawer_rect(layout: &Layout, width: f32, top: f32, left: bool) -> Rect {
    let available = layout.bounds.width - layout.left_rail - layout.right_rail;
    let width = width.min(available).max(0.);
    let x = if left {
        layout.left_rail
    } else {
        layout.bounds.width - layout.right_rail - width
    };
    Rect::new(
        x,
        top,
        width,
        (layout.bounds.height - layout.bar_height - 8. - top).max(0.),
    )
}

pub fn split_horizontal(rect: Rect, columns: usize, gap: f32) -> Vec<Rect> {
    let count = columns.max(1);
    let cell_w = (rect.width - gap * (count - 1) as f32).max(0.) / count as f32;
    (0..count)
        .map(|i| {
            Rect::new(
                rect.x + i as f32 * (cell_w + gap),
                rect.y,
                cell_w,
                rect.height,
            )
        })
        .collect()
}

impl Frame {
    /// Fluent 2 subtle (borderless) text button: transparent at rest, rounded hover/press fill.
    pub fn subtle_button(
        &mut self,
        rect: Rect,
        action: Action,
        label: &str,
        size: f32,
        active: bool,
        enabled: bool,
    ) {
        if self.paints() {
            let hovered = self.hover_amount(rect, action);
            if enabled
                && (active
                    || hovered > 0.
                    || self.pressure(action) > 0.
                    || self.down == Some(action))
            {
                let pressed = self.pressed_rect(rect, action);
                self.tint(
                    pressed,
                    Sprite::Control,
                    self.subtle_tint(rect, action, enabled, active),
                );
            }
            let color = if !enabled {
                self.colors.disabled
            } else if active {
                self.colors.accent
            } else {
                self.colors.text
            };
            if active {
                self.strong_text(rect.inset(5.), label, size, color, Align::Center);
            } else {
                self.text(rect.inset(5.), label, size, color, Align::Center);
            }
        }
        self.control(rect, action, enabled);
    }

    /// Fluent 2 NavigationRail text button shared by both left and right rails.
    #[allow(clippy::too_many_arguments)]
    pub fn rail_button(
        &mut self,
        rect: Rect,
        action: Action,
        label: &str,
        size: f32,
        font: Font,
        inset: f32,
        active: bool,
        enabled: bool,
    ) {
        self.tool_button(rect, action, active, enabled);
        if self.paints() {
            let color = if !enabled {
                self.colors.disabled
            } else if active {
                self.colors.accent
            } else {
                self.colors.text
            };
            self.paint.push(Paint::Label {
                rect: rect.inset(inset),
                value: label.into(),
                size,
                font,
                color,
                align: Align::Center,
                edit: None,
                fit: false,
            });
        }
    }

    /// A hairline around a content card on the current floating surface.
    pub fn card_section(&mut self, rect: Rect) {
        if self.acrylic_enabled() {
            self.matte(rect, Corners::All, self.colors.acrylic_card);
            self.ring(
                rect,
                super::RADIUS_CARD,
                1.5,
                self.colors.acrylic_card_stroke,
            );
        } else {
            self.surface_fill(rect, self.colors.control);
        }
    }

    /// Uniform Fluent 2 docked or floating side panel (`Properties`, `Timing`, `Groups`, `AgentMcp`).
    pub fn side_panel(&mut self, rect: Rect, docked: bool) {
        if docked {
            self.surface(rect);
            self.block(rect);
        } else {
            self.flyout(rect);
        }
    }

    pub fn drawer_side(&mut self, rect: Rect, title: &str, is_left: bool) -> Rect {
        let corners = if is_left {
            Corners::Right
        } else {
            Corners::Left
        };
        self.shadow_with_corners(rect, Elevation::Drawer, corners);
        self.acrylic_with_corners(rect, corners);
        self.block(rect);
        self.panel_header(rect, title, true)
    }

    pub fn dialog_footer(&mut self, rect: Rect, height: f32) {
        let strip = Rect::new(rect.x, rect.bottom() - height, rect.width, height);
        let fill = if self.acrylic_enabled() {
            self.colors.acrylic_card
        } else {
            self.colors.control
        };
        self.matte(strip, Corners::Bottom, fill);
        self.divider(Rect::new(strip.x, strip.y, strip.width, 1.5));
    }

    /// Draws a subtle 1-unit hairline divider.
    pub fn divider(&mut self, rect: Rect) {
        self.fill(
            Rect::new(rect.x, rect.center()[1], rect.width, 1.5),
            self.colors.stroke,
        );
    }

    /// Draws a standard panel header with Semibold title, bottom hairline divider, and optional
    /// top-right subtle `"×"` close button. Returns the inner content rectangle below the header.
    pub fn panel_header(&mut self, panel: Rect, title: &str, show_close: bool) -> Rect {
        let pad = tokens::PANEL_PAD;
        let title_right = if show_close { 60. } else { pad };
        self.strong_text(
            Rect::new(
                panel.x + pad,
                panel.y + 13.,
                (panel.width - pad - title_right).max(0.),
                40.,
            ),
            title,
            tokens::FONT_PANEL_TITLE,
            self.colors.text,
            Align::Left,
        );
        if show_close {
            self.close_button(Rect::new(panel.right() - 56., panel.y + 13., 40., 40.));
        }
        self.fill(
            Rect::new(
                panel.x + 1.,
                panel.y + tokens::HEADER_HEIGHT - 1.5,
                panel.width - 2.,
                1.5,
            ),
            self.colors.stroke,
        );
        let top_gap = 14.;
        Rect::new(
            panel.x + pad,
            panel.y + tokens::HEADER_HEIGHT + top_gap,
            (panel.width - pad * 2.).max(0.),
            (panel.height - tokens::HEADER_HEIGHT - top_gap - pad).max(0.),
        )
    }

    /// Standard Fluent 2 subtle `"×"` close button for panels and dialogs.
    pub fn close_button(&mut self, rect: Rect) {
        self.subtle_button(rect, Action::Close, "×", 28., false, true);
    }

    /// Draws a crisp Semibold section heading caption inside a panel or dialog.
    pub fn section_label(&mut self, rect: Rect, title: &str) {
        self.strong_text(
            rect,
            title,
            tokens::FONT_CAPTION,
            self.colors.secondary,
            Align::Left,
        );
    }

    /// Fluent 2 segmented control / tab bar: recessed rounded track + Semibold active accent pill.
    pub fn segmented_control(&mut self, rect: Rect, items: &[SegmentedItem<'_>], font_size: f32) {
        if items.is_empty() {
            return;
        }
        if self.paints() {
            self.emit(Paint::Surface {
                rect,
                sprite: Sprite::Control,
                fill: self.colors.surface,
                stroke: self.colors.stroke,
            });
        }
        let inner = rect.inset(3.);
        let cells = split_horizontal(inner, items.len(), 4.);
        let from = items.iter().position(|item| item.active);

        for (cell, item) in cells.into_iter().zip(items.iter().copied()) {
            if item.active {
                if self.paints() {
                    let pressed = self.pressed_rect(cell, item.action);
                    let mut pill = pressed;
                    if let Some((action, from, left)) = self.segment_motion
                        && action == item.action
                    {
                        let pitch = cell.width + 4.;
                        let current = ((cell.x - inner.x) / pitch).round();
                        pill.x += (from as f32 - current) * pitch * left;
                    }
                    self.emit(Paint::Surface {
                        rect: pill,
                        sprite: Sprite::Control,
                        fill: self.control_tint(pressed, item.action, item.enabled, true),
                        stroke: if item.enabled {
                            self.colors.accent
                        } else {
                            self.colors.stroke
                        },
                    });
                    let ink = if item.enabled {
                        self.colors.on_accent
                    } else {
                        self.colors.disabled
                    };
                    self.strong_text(pressed.inset(4.), item.label, font_size, ink, Align::Center);
                }
                self.control(cell, item.action, item.enabled);
            } else {
                self.subtle_button(
                    cell,
                    item.action,
                    item.label,
                    font_size,
                    false,
                    item.enabled,
                );
            }
            if item.enabled {
                self.mark_segment(from);
            }
        }
    }

    /// Fluent 2 Settings Card with Semibold title, secondary description, and responsive text width.
    pub fn setting_card(
        &mut self,
        body: Rect,
        index: usize,
        title: &str,
        description: &str,
    ) -> Rect {
        self.setting_card_reserved(body, index, title, description, 236.)
    }

    /// Fluent 2 Settings Card that reserves `right_reserve` design units on the right for controls,
    /// guaranteeing titles and descriptions never collide with trailing widgets at any aspect ratio.
    pub fn setting_card_reserved(
        &mut self,
        body: Rect,
        index: usize,
        title: &str,
        description: &str,
        right_reserve: f32,
    ) -> Rect {
        let rect = Rect::new(
            body.x,
            body.y + index as f32 * tokens::SETTING_CARD_PITCH,
            body.width,
            tokens::SETTING_CARD_HEIGHT,
        );
        self.setting_card_in(rect, title, description, right_reserve);
        rect
    }

    pub fn setting_card_in(
        &mut self,
        rect: Rect,
        title: &str,
        description: &str,
        right_reserve: f32,
    ) {
        self.card_section(rect);
        let text_w = (rect.width - 28. - right_reserve - 20.).max(140.);
        let height = rect.height / tokens::SETTING_CARD_HEIGHT;
        let title_height = 36. * height;
        let title_y = if description.is_empty() {
            rect.center()[1] - title_height * 0.5
        } else {
            rect.y + 14. * height
        };
        self.strong_text(
            Rect::new(rect.x + 26., title_y, text_w, title_height),
            title,
            tokens::FONT_CARD_TITLE,
            self.colors.text,
            Align::Left,
        );
        if !description.is_empty() {
            self.text(
                Rect::new(rect.x + 26., rect.y + 54. * height, text_w, 30. * height),
                description,
                tokens::FONT_SUBTITLE,
                self.colors.secondary,
                Align::Left,
            );
        }
    }

    /// Standard right-aligned value control slot inside a `setting_card`.
    pub fn setting_value_rect(&self, card: Rect) -> Rect {
        Rect::new(
            card.right() - 252.,
            card.y + (card.height - 48.) * 0.5,
            226.,
            48.,
        )
    }

    /// Standard right-aligned Fluent 2 ToggleSwitch inside a `setting_card`.
    pub fn setting_toggle(&mut self, card: Rect, action: Action, on: bool) {
        self.toggle(
            Rect::new(
                card.right() - 92.,
                card.y + (card.height - tokens::TOGGLE_HEIGHT) * 0.5,
                tokens::TOGGLE_WIDTH,
                tokens::TOGGLE_HEIGHT,
            ),
            action,
            on,
        );
    }

    /// Compact Fluent 2 toggle row for dialogs and side panels: left label + right pill ToggleSwitch.
    pub fn toggle_row(&mut self, rect: Rect, label: &str, action: Action, on: bool, enabled: bool) {
        self.text(
            Rect::new(
                rect.x,
                rect.y,
                (rect.width - tokens::TOGGLE_WIDTH - 16.).max(0.),
                rect.height,
            ),
            label,
            tokens::FONT_BODY,
            if enabled {
                self.colors.text
            } else {
                self.colors.disabled
            },
            Align::Left,
        );
        let switch = Rect::new(
            rect.right() - tokens::TOGGLE_WIDTH,
            rect.center()[1] - tokens::TOGGLE_HEIGHT * 0.5,
            tokens::TOGGLE_WIDTH,
            tokens::TOGGLE_HEIGHT,
        );
        if enabled {
            self.toggle(switch, action, on);
        } else {
            if self.paints() {
                self.emit(Paint::Surface {
                    rect: switch,
                    sprite: Sprite::Thumb,
                    fill: self.colors.surface,
                    stroke: self.colors.stroke,
                });
                let knob = 18.;
                let x = if on {
                    switch.right() - 6. - knob
                } else {
                    switch.x + 6.
                };
                self.tint(
                    Rect::new(x, switch.center()[1] - knob * 0.5, knob, knob),
                    Sprite::Thumb,
                    self.colors.disabled,
                );
            }
            self.block(switch);
        }
    }

    /// Unified modal dialog chrome: scrim backdrop, `Elevation::Dialog` shadow, rounded surface,
    /// left-aligned Semibold title, and optional top-right subtle close button.
    pub fn dialog_backdrop(&mut self, rect: Rect, title: &str, show_close: bool) {
        self.shadow(rect, Elevation::Dialog);
        self.acrylic(rect);
        self.block(rect);
        let title_width = rect.width - tokens::DIALOG_PAD * 2. - if show_close { 56. } else { 0. };
        self.strong_text(
            Rect::new(
                rect.x + tokens::DIALOG_PAD,
                rect.y + 16.,
                title_width.max(0.),
                48.,
            ),
            title,
            tokens::FONT_DIALOG_TITLE,
            self.colors.text,
            Align::Left,
        );
        if show_close {
            self.close_button(Rect::new(rect.right() - 64., rect.y + 18., 44., 44.));
        }
        self.fill(
            Rect::new(rect.x + 1., rect.y + 78., rect.width - 2., 1.5),
            self.colors.stroke,
        );
    }

    /// Computes the `index`-th bottom-right dialog footer button rectangle (0 = rightmost).
    pub fn footer_button_rect(&self, dialog: Rect, index: usize) -> Rect {
        Rect::new(
            dialog.right()
                - tokens::FOOTER_MARGIN
                - tokens::FOOTER_WIDTH
                - index as f32 * (tokens::FOOTER_WIDTH + tokens::FOOTER_GAP),
            dialog.bottom() - tokens::FOOTER_MARGIN - tokens::FOOTER_HEIGHT,
            tokens::FOOTER_WIDTH,
            tokens::FOOTER_HEIGHT,
        )
    }

    /// Fluent 2 elevated pill button for floating radial/marking menus.
    pub fn flyout_pill(
        &mut self,
        rect: Rect,
        action: Action,
        label: &str,
        size: f32,
        hovered: bool,
        alpha: u8,
    ) {
        if self.paints() {
            let mut shadow = self.colors.shadow_card;
            shadow[3] = ((u32::from(shadow[3]) * u32::from(alpha)) / 255) as u8;
            self.emit(Paint::Shadow {
                rect: Rect::new(rect.x, rect.y + 3., rect.width, rect.height),
                radius: super::RADIUS_CONTROL,
                corners: Corners::All,
                blur: 12.,
                color: shadow,
            });
            let mut fill = if hovered {
                self.colors.selected
            } else {
                self.colors.layer
            };
            fill[3] = alpha;
            let mut stroke = if hovered {
                self.colors.accent
            } else {
                self.colors.stroke
            };
            stroke[3] = alpha;
            self.emit(Paint::Surface {
                rect,
                sprite: Sprite::Control,
                fill,
                stroke,
            });
            let mut ink = if hovered {
                self.colors.accent
            } else {
                self.colors.text
            };
            ink[3] = alpha;
            self.text(rect.inset(6.), label, size, ink, Align::Center);
        }
        self.region(rect, action);
    }
}

#[cfg(test)]
#[test]
fn drawers_share_rail_insets_and_leave_the_bottom_bar_clear() {
    let layout = Layout::new([1280, 720], 0.).unwrap();
    let right = drawer_rect(&layout, 460., 240., false);
    let left = drawer_rect(&layout, 440., 130., true);
    assert_eq!(right.width, 460.);
    assert_eq!(right.right(), layout.bounds.right() - layout.right_rail);
    assert_eq!(left.x, layout.left_rail);
    assert_eq!(left.width, 440.);
    assert_eq!(right.bottom(), left.bottom());
    assert_eq!(
        right.bottom(),
        layout.bounds.bottom() - layout.bar_height - 8.
    );
}
