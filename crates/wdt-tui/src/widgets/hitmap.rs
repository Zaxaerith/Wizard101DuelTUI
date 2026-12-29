// SPDX-License-Identifier: GPL-3.0-only

use ratatui::layout::{Position, Rect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Menu(usize),
    Tab(usize),
    Seat(bool, u8),
    Card(usize),
    TcDrawer,
    Arena,
    Button(usize),
    Command(Command),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Cast,
    Draw,
    Piles,
    Inspect,
    Pass,
    Discard,
    Theme,
    Speed,
    Back,
    Confirm,
    Cancel,
    NextStage,
    PlayAgain,
    CoachReview,
    StartBattle,
    Trainer,
    TcShop,
    Spellbook,
    GearRoom,
    EquipGear,
    ToggleTeamUp,
    NewWizard,
    CycleName,
    ToggleQuality,
    ToggleLog,
    ToggleMapView,
    CycleLang,
    CameraLeft,
    CameraRight,
    CameraReset,
    AddCard,
    RemoveCard,
    AutoDeck,
    SaveDeck,
    AddTcToDeck,
    RemoveTcFromDeck,
    PrevStep,
    NextStep,
    RunCoach,
    SkipCinematic,
}

#[derive(Clone, Copy)]
pub struct Hit {
    pub target: Target,
    pub area: Rect,
}

#[derive(Default)]
pub struct UiHitMap {
    hits: Vec<Hit>,
}

impl UiHitMap {
    pub fn add(&mut self, target: Target, area: Rect) {
        if !area.is_empty() {
            self.hits.push(Hit { target, area });
        }
    }

    pub fn hit(&self, position: Position) -> Option<Target> {
        self.hits
            .iter()
            .rev()
            .find(|h| h.area.contains(position))
            .map(|h| h.target)
    }

    pub fn entries(&self) -> &[Hit] {
        &self.hits
    }
}
