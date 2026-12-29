// SPDX-License-Identifier: GPL-3.0-only

pub mod button_bar;
pub mod dossier;
pub mod hand_dock;
pub mod hitmap;
pub mod inspector;
pub mod seat_card;

use ratatui::layout::{Constraint, Flex, Layout, Rect};

pub fn equal_slots(area: Rect, count: u16) -> Vec<Rect> {
    if count == 0 || area.is_empty() {
        return Vec::new();
    }
    let width = area.width / count;
    Layout::horizontal(vec![Constraint::Length(width); usize::from(count)])
        .flex(Flex::Center)
        .split(area)
        .to_vec()
}

pub fn row(area: Rect, y: u16) -> Rect {
    Rect::new(
        area.x,
        area.y.saturating_add(y),
        area.width,
        if y < area.height { 1 } else { 0 },
    )
}

pub fn inset(area: Rect, horizontal: u16, vertical: u16) -> Rect {
    area.inner(ratatui::layout::Margin::new(horizontal, vertical))
}

pub fn centered_rect(area: Rect, width: u16, height: u16) -> Rect {
    let w = area.width.min(width);
    let h = area.height.min(height);
    Rect::new(
        area.x + (area.width.saturating_sub(w)) / 2,
        area.y + (area.height.saturating_sub(h)) / 2,
        w,
        h,
    )
}
