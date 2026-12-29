// SPDX-License-Identifier: GPL-3.0-only

use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Position;

use crate::{
    input::InputAction,
    widgets::hitmap::{Target, UiHitMap},
};

pub fn action(event: MouseEvent) -> Option<InputAction> {
    let pos = Position::new(event.column, event.row);
    match event.kind {
        MouseEventKind::Moved => Some(InputAction::Hover(pos)),
        MouseEventKind::Down(MouseButton::Left) => Some(InputAction::Click(pos)),
        MouseEventKind::Down(MouseButton::Right) => Some(InputAction::RightClick(pos)),
        MouseEventKind::Drag(MouseButton::Left | MouseButton::Right) => {
            Some(InputAction::DragMove(pos))
        }
        MouseEventKind::Up(_) => Some(InputAction::DragEnd(pos)),
        MouseEventKind::ScrollUp => Some(InputAction::ScrollUp(pos)),
        MouseEventKind::ScrollDown => Some(InputAction::ScrollDown(pos)),
        _ => None,
    }
}

#[derive(Default)]
pub struct MouseState {
    pub hover: Option<Target>,
}

impl MouseState {
    pub fn handle_hover(&mut self, pos: Position, hits: &UiHitMap) {
        self.hover = hits.hit(pos);
    }
}
