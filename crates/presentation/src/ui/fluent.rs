//! Reusable Fluent 2 desktop UI components and layout helpers.
//!
//! Every desktop control outside the skin-authored play/pause button and song info panel
//! should compose from these primitives so spacing, borders, elevation, hover/press states,
//! and typography stay uniform across rails, side panels, dialogs, settings, and extensions.

use super::{Action, Align, Color, Elevation, Font, Frame, Layout, Paint, Rect, Sprite};

/// Shared Fluent 2 spacing, sizing, and typography tokens (in design units; 1.5 units = 1 px at 100%).
pub mod tokens {
    use super::Color;

    pub const SCRIM: Color = [12, 10, 18, 96];
    pub const PANEL_PAD: f32 = 16.;
    pub const DIALOG_PAD: f32 = 28.;
    pub const HEADER_HEIGHT: f32 = 54.;
    pub const ROW_GAP: f32 = 10.;
    pub const CONTROL_GAP: f32 = 8.;
    pub const SETTING_CARD_HEIGHT: f32 = 88.;
    pub const SETTING_CARD_PITCH: f32 = 99.;
    pub const TOGGLE_WIDTH: f32 = 60.;
    pub const TOGGLE_HEIGHT: f32 = 30.;
    pub const FOOTER_MARGIN: f32 = 24.;
    pub const FOOTER_GAP: f32 = 12.;
    pub const FOOTER_WIDTH: f32 = 180.;
    pub const FOOTER_HEIGHT: f32 = 48.;
    pub const FONT_DIALOG_TITLE: f32 = 32.;
    pub const FONT_PANEL_TITLE: f32 = 26.;
    pub const FONT_CARD_TITLE: f32 = 25.;
    pub const FONT_BODY: f32 = 22.;
    pub const FONT_SUBTITLE: f32 = 19.;
    pub const FONT_BUTTON: f32 = 18.;
    pub const FONT_CAPTION: f32 = 16.;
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

/// Splits `rect` horizontally into `columns` equal-width cells separated by `gap`.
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
            let hovered = self.pointer.is_some_and(|p| rect.contains(p));
            if enabled
                && (active || hovered || self.pressure(action) > 0. || self.down == Some(action))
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
            self.text(rect.inset(4.), label, size, color, Align::Center);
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
            });
        }
    }

    /// Uniform Fluent 2 inner card section (`Sprite::Card` with `control` fill and hairline stroke).
    pub fn card_section(&mut self, rect: Rect) {
        self.surface_fill(rect, self.colors.control);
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

    /// Draws a standard panel header with title and optional top-right subtle `"×"` close button.
    /// Returns the inner content rectangle below the header.
    pub fn panel_header(&mut self, panel: Rect, title: &str, show_close: bool) -> Rect {
        let pad = tokens::PANEL_PAD;
        let title_right = if show_close { 52. } else { pad };
        self.text(
            Rect::new(
                panel.x + pad,
                panel.y + 12.,
                (panel.width - pad - title_right).max(0.),
                36.,
            ),
            title,
            tokens::FONT_PANEL_TITLE,
            self.colors.text,
            Align::Left,
        );
        if show_close {
            self.close_button(Rect::new(panel.right() - 48., panel.y + 12., 36., 36.));
        }
        Rect::new(
            panel.x + pad,
            panel.y + tokens::HEADER_HEIGHT,
            (panel.width - pad * 2.).max(0.),
            (panel.height - tokens::HEADER_HEIGHT - pad).max(0.),
        )
    }

    /// Standard Fluent 2 subtle `"×"` close button for panels and dialogs.
    pub fn close_button(&mut self, rect: Rect) {
        self.subtle_button(rect, Action::Close, "×", 26., false, true);
    }

    /// Draws a subtle section heading caption inside a panel or dialog.
    pub fn section_label(&mut self, rect: Rect, title: &str) {
        self.text(
            rect,
            title,
            tokens::FONT_BUTTON,
            self.colors.secondary,
            Align::Left,
        );
    }

    /// Fluent 2 segmented control / tab bar: recessed rounded track + active accent pill.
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
        for (cell, item) in cells.into_iter().zip(items.iter().copied()) {
            if item.active {
                self.button(cell, item.action, item.label, font_size, item.enabled, true);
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
        }
    }

    /// Fluent 2 Settings Card (88 units tall, 99-unit pitch) with title and secondary description.
    pub fn setting_card(
        &mut self,
        body: Rect,
        index: usize,
        title: &str,
        description: &str,
    ) -> Rect {
        let rect = Rect::new(
            body.x,
            body.y + index as f32 * tokens::SETTING_CARD_PITCH,
            body.width,
            tokens::SETTING_CARD_HEIGHT,
        );
        self.card_section(rect);
        self.text(
            Rect::new(rect.x + 24., rect.y + 10., 430., 36.),
            title,
            tokens::FONT_CARD_TITLE,
            self.colors.text,
            Align::Left,
        );
        self.text(
            Rect::new(rect.x + 24., rect.y + 46., 440., 29.),
            description,
            tokens::FONT_SUBTITLE,
            self.colors.secondary,
            Align::Left,
        );
        rect
    }

    /// Standard right-aligned value control slot inside a `setting_card`.
    pub fn setting_value_rect(&self, card: Rect) -> Rect {
        Rect::new(card.right() - 222., card.y + 22., 198., 44.)
    }

    /// Standard right-aligned Fluent 2 ToggleSwitch inside a `setting_card`.
    pub fn setting_toggle(&mut self, card: Rect, action: Action, on: bool) {
        self.toggle(
            Rect::new(
                card.right() - 85.,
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
    /// left-aligned title, and optional top-right subtle close button.
    pub fn dialog_backdrop(&mut self, layout: &Layout, rect: Rect, title: &str, show_close: bool) {
        self.block(layout.bounds);
        self.fill(layout.bounds, tokens::SCRIM);
        self.shadow(rect, Elevation::Dialog);
        self.surface(rect);
        let title_width = rect.width - tokens::DIALOG_PAD * 2. - if show_close { 48. } else { 0. };
        self.text(
            Rect::new(
                rect.x + tokens::DIALOG_PAD,
                rect.y + 6.,
                title_width.max(0.),
                64.,
            ),
            title,
            tokens::FONT_DIALOG_TITLE,
            self.colors.text,
            Align::Left,
        );
        if show_close {
            self.close_button(Rect::new(rect.right() - 58., rect.y + 16., 40., 40.));
        }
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
