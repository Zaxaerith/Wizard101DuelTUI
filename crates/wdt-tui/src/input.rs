// SPDX-License-Identifier: GPL-3.0-only

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use gilrs::{Button, EventType, Gilrs};
use ratatui::layout::Position;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputAction {
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    JumpFirst,
    JumpLast,
    StepPrev,
    StepNext,
    ToggleMapView,
    NextTab,
    PreviousTab,
    Confirm,
    Back,
    Pass,
    Discard,
    Draw,
    Piles,
    Inspect,
    Theme,
    Speed,
    Reload,
    Quit,
    PassStart,
    PassEnd,
    CameraOrbitLeft,
    CameraOrbitRight,
    CameraReset,
    ToggleRenderQuality,
    ToggleCombatLog,
    SelectSlot(usize),
    Hover(Position),
    Click(Position),
    RightClick(Position),
    DragStart(Position),
    DragMove(Position),
    DragEnd(Position),
    ScrollUp(Position),
    ScrollDown(Position),
}

pub fn keyboard_action(key: KeyEvent) -> Option<InputAction> {
    use InputAction as A;
    if key.kind == KeyEventKind::Release {
        return None;
    }
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        return match key.code {
            KeyCode::Char('r') | KeyCode::Char('R') => Some(A::Reload),
            KeyCode::Char('c') | KeyCode::Char('C') => Some(A::Quit),
            _ => None,
        };
    }
    Some(match key.code {
        KeyCode::Up => A::Up,
        KeyCode::Down => A::Down,
        KeyCode::Left => A::Left,
        KeyCode::Right => A::Right,
        KeyCode::PageUp => A::PageUp,
        KeyCode::PageDown => A::PageDown,
        KeyCode::Home => A::JumpFirst,
        KeyCode::End => A::JumpLast,
        KeyCode::Char('[') => A::StepPrev,
        KeyCode::Char(']') => A::StepNext,
        KeyCode::Char('m') | KeyCode::Char('M') => A::ToggleMapView,
        KeyCode::Tab => A::NextTab,
        KeyCode::BackTab => A::PreviousTab,
        KeyCode::Enter | KeyCode::Char(' ') => A::Confirm,
        KeyCode::Esc | KeyCode::Backspace => A::Back,
        KeyCode::Char('1') => A::SelectSlot(0),
        KeyCode::Char('2') => A::SelectSlot(1),
        KeyCode::Char('3') => A::SelectSlot(2),
        KeyCode::Char('4') => A::SelectSlot(3),
        KeyCode::Char('5') => A::SelectSlot(4),
        KeyCode::Char('6') => A::SelectSlot(5),
        KeyCode::Char('7') => A::SelectSlot(6),
        KeyCode::Char('p') | KeyCode::Char('P') => A::Pass,
        KeyCode::Char('d') | KeyCode::Char('D') => A::Discard,
        KeyCode::Char('t') | KeyCode::Char('y') | KeyCode::Char('Y') => A::Draw,
        KeyCode::Char('T') => A::Theme,
        KeyCode::Char('v') | KeyCode::Char('V') => A::Piles,
        KeyCode::Char('i') | KeyCode::Char('I') => A::Inspect,
        KeyCode::Char('f') | KeyCode::Char('F') => A::Speed,
        KeyCode::Char('q') | KeyCode::Char('Q') => A::CameraOrbitLeft,
        KeyCode::Char('e') | KeyCode::Char('E') => A::CameraOrbitRight,
        KeyCode::Char('0') | KeyCode::Char('r') | KeyCode::Char('R') => A::CameraReset,
        KeyCode::Char('g') | KeyCode::Char('G') => A::ToggleRenderQuality,
        KeyCode::Char('l') | KeyCode::Char('L') => A::ToggleCombatLog,
        _ => return None,
    })
}

pub struct Gamepads {
    gilrs: Option<Gilrs>,
    #[cfg(windows)]
    legacy: u32,
}

impl Gamepads {
    pub fn new() -> Self {
        Self {
            gilrs: Gilrs::new().ok(),
            #[cfg(windows)]
            legacy: 0,
        }
    }

    pub fn poll(&mut self, focused: bool) -> Vec<InputAction> {
        let mut actions = Vec::new();
        if let Some(gilrs) = self.gilrs.as_mut() {
            while let Some(event) = gilrs.next_event() {
                if focused
                    && let EventType::ButtonPressed(button, _) = event.event
                    && let Some(action) = button_action(button)
                {
                    actions.push(action);
                }
            }
        }
        #[cfg(windows)]
        if self
            .gilrs
            .as_ref()
            .is_none_or(|gilrs| gilrs.gamepads().next().is_none())
        {
            let mask = winmm_mask();
            let pressed = mask & !self.legacy;
            self.legacy = mask;
            if focused {
                actions.extend(
                    [
                        Button::South,
                        Button::East,
                        Button::West,
                        Button::North,
                        Button::DPadUp,
                        Button::DPadRight,
                        Button::DPadDown,
                        Button::DPadLeft,
                    ]
                    .into_iter()
                    .enumerate()
                    .filter_map(|(i, b)| {
                        if pressed & (1 << i) == 0 {
                            None
                        } else {
                            button_action(b)
                        }
                    }),
                );
            }
        }
        actions
    }
}

impl Default for Gamepads {
    fn default() -> Self {
        Self::new()
    }
}

fn button_action(button: Button) -> Option<InputAction> {
    use InputAction as A;
    Some(match button {
        Button::DPadUp => A::Up,
        Button::DPadDown => A::Down,
        Button::DPadLeft => A::Left,
        Button::DPadRight => A::Right,
        Button::South => A::Confirm,
        Button::East => A::Back,
        Button::North => A::Draw,
        Button::West => A::Pass,
        Button::Select => A::Inspect,
        Button::LeftTrigger => A::CameraOrbitLeft,
        Button::RightTrigger => A::CameraOrbitRight,
        Button::LeftTrigger2 => A::PreviousTab,
        Button::RightTrigger2 => A::NextTab,
        _ => return None,
    })
}

#[cfg(windows)]
fn winmm_mask() -> u32 {
    #[link(name = "winmm")]
    unsafe extern "system" {
        fn joyGetPosEx(id: u32, info: *mut u32) -> u32;
    }
    // JOYINFOEX is thirteen DWORDs; request buttons and the POV hat.
    let mut info = [52, 0x90, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    if unsafe { joyGetPosEx(0, info.as_mut_ptr()) } != 0 {
        return 0;
    }
    let mut mask = info[8] & 0x0f;
    if info[10] < 36_000 {
        let direction = (info[10] + 2_250) / 4_500 % 8;
        mask |= 1 << (4 + direction / 2);
        if !direction.is_multiple_of(2) {
            mask |= 1 << (4 + (direction / 2 + 1) % 4);
        }
    }
    mask
}
