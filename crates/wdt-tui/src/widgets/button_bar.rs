// SPDX-License-Identifier: GPL-3.0-only

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
};
use unicode_width::UnicodeWidthStr;

use super::hitmap::{Target, UiHitMap};
use crate::{
    renderer::halfblock::{self, BorderStyle},
    theme::Palette,
    widgets::equal_slots,
};

#[derive(Clone, Copy)]
pub struct Button<'a> {
    pub target: Target,
    pub label: &'a str,
    pub selected: bool,
    pub enabled: bool,
}

pub struct ButtonBar<'a> {
    pub buffer: &'a mut Buffer,
    pub hits: &'a mut UiHitMap,
    pub palette: Palette,
    pub hover: Option<Target>,
}

impl ButtonBar<'_> {
    pub fn put(&mut self, area: Rect, button: Button<'_>) {
        if area.is_empty() {
            return;
        }
        if button.enabled {
            self.hits.add(button.target, area);
        }
        let is_selected = button.selected && button.enabled;
        let is_hovered = self.hover == Some(button.target) && button.enabled && !is_selected;

        if area.height >= 3 && area.width >= 6 {
            let (border_style, border_fg, fg, bg) = if is_selected {
                (
                    BorderStyle::Double,
                    self.palette.gold,
                    self.palette.select_fg,
                    self.palette.select_bg,
                )
            } else if is_hovered {
                (
                    BorderStyle::Rounded,
                    self.palette.gold,
                    self.palette.gold,
                    self.palette.panel_alt,
                )
            } else if button.enabled {
                (
                    BorderStyle::Rounded,
                    self.palette.border,
                    self.palette.text,
                    self.palette.panel,
                )
            } else {
                (
                    BorderStyle::Rounded,
                    self.palette.muted,
                    self.palette.muted,
                    self.palette.panel_alt,
                )
            };
            let inner = halfblock::draw_box(self.buffer, area, border_style, border_fg, bg);
            let mid = Rect::new(inner.x, inner.y + inner.height / 2, inner.width, 1);
            let style = if is_selected || is_hovered {
                Style::new().fg(fg).bg(bg).add_modifier(Modifier::BOLD)
            } else {
                Style::new().fg(fg).bg(bg)
            };
            halfblock::centered(self.buffer, mid, button.label, style);
            return;
        }

        let (fg, bg) = if is_selected {
            (self.palette.select_fg, self.palette.select_bg)
        } else if is_hovered {
            (self.palette.gold, self.palette.panel_alt)
        } else if button.enabled {
            (self.palette.text, self.palette.panel)
        } else {
            (self.palette.muted, self.palette.panel_alt)
        };
        halfblock::fill(self.buffer, area, bg);
        if is_selected {
            halfblock::set_cell(self.buffer, area.x, area.y, '▌', self.palette.gold, bg);
            if area.width >= 2 {
                halfblock::set_cell(
                    self.buffer,
                    area.right() - 1,
                    area.y,
                    '▐',
                    self.palette.gold,
                    bg,
                );
            }
        }
        let style = if is_selected || is_hovered {
            Style::new().fg(fg).bg(bg).add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(fg).bg(bg)
        };
        let label_rect = if is_selected && area.width >= 4 {
            Rect::new(area.x + 1, area.y, area.width - 2, 1)
        } else {
            area
        };
        halfblock::centered(self.buffer, label_rect, button.label, style);
    }

    pub fn put_list_row(&mut self, area: Rect, button: Button<'_>) {
        if area.is_empty() {
            return;
        }
        if button.enabled {
            self.hits.add(button.target, area);
        }
        let is_selected = button.selected && button.enabled;
        let is_hovered = self.hover == Some(button.target) && button.enabled && !is_selected;
        let (fg, bg) = if is_selected {
            (self.palette.select_fg, self.palette.select_bg)
        } else if is_hovered {
            (self.palette.gold, self.palette.panel_alt)
        } else if button.enabled {
            (self.palette.text, self.palette.panel)
        } else {
            (self.palette.muted, self.palette.panel_alt)
        };
        halfblock::fill(self.buffer, area, bg);
        if is_selected {
            halfblock::set_cell(self.buffer, area.x, area.y, '▌', self.palette.gold, bg);
        } else if is_hovered {
            halfblock::set_cell(self.buffer, area.x, area.y, '▌', self.palette.border, bg);
        }
        let prefix = if is_selected || is_hovered {
            " ▸ "
        } else {
            "   "
        };
        let line = format!("{prefix}{}", button.label);
        let style = if is_selected || is_hovered {
            Style::new().fg(fg).bg(bg).add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(fg).bg(bg)
        };
        let text_area = if area.width >= 2 {
            Rect::new(area.x + 1, area.y, area.width - 1, 1)
        } else {
            area
        };
        halfblock::text(self.buffer, text_area, &line, style);
    }

    pub fn row(&mut self, area: Rect, buttons: &[Button<'_>]) {
        if area.is_empty() || buttons.is_empty() {
            return;
        }
        let total: u16 = buttons
            .iter()
            .map(|b| u16::try_from(b.label.width() + 2).unwrap_or(12))
            .sum::<u16>()
            .saturating_add(u16::try_from(buttons.len().saturating_sub(1)).unwrap_or(0));
        if total > area.width {
            self.row_equal(area, buttons);
            return;
        }
        let mut x = area.x + (area.width.saturating_sub(total)) / 2;
        for button in buttons {
            let width = u16::try_from(button.label.width() + 2)
                .unwrap_or(u16::MAX)
                .min(area.right().saturating_sub(x));
            self.put(Rect::new(x, area.y, width, area.height), *button);
            x = x.saturating_add(width).saturating_add(1);
        }
    }

    pub fn row_equal(&mut self, area: Rect, buttons: &[Button<'_>]) {
        if area.is_empty() || buttons.is_empty() {
            return;
        }
        let slots = equal_slots(area, u16::try_from(buttons.len()).unwrap_or(1));
        for (slot, button) in slots.into_iter().zip(buttons.iter()) {
            let padded = if slot.width >= 3 {
                Rect::new(slot.x, slot.y, slot.width.saturating_sub(1), slot.height)
            } else {
                slot
            };
            self.put(padded, *button);
        }
    }
}
