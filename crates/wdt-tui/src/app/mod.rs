// SPDX-License-Identifier: GPL-3.0-only

use std::{collections::BTreeSet, sync::Arc, time::Instant};

use ratatui::{
    buffer::Buffer,
    layout::{Constraint, Flex, Layout, Position, Rect},
};
use wdt_core::{CastOrPass, DuelOutcome, ReplayRecord, SeatId, TeamSide};
use wdt_model::{
    CareerState, DeckList, GearCatalog, I18nCatalog, PuzzleCatalog, SpellCatalog, SpellSourceKind,
    TargetKind, TutorialCatalog, WizardProfile, WorldCatalog,
};

use crate::{
    cli::CliOptions,
    input::{Gamepads, InputAction},
    loc::{self, next_lang, normalize_lang, pick, prev_lang, tr},
    presenter::Speed,
    renderer::{camera3d::Camera3D, subpixel::RenderQuality},
    sprites::SpriteStore,
    storage::{self, Storage},
    theme::{SCHOOLS, ThemeId},
    widgets::{
        button_bar::ButtonBar,
        hitmap::{Command, Target, UiHitMap},
    },
};
use battle::{Battle, BattleMode, DuelConfig};
use workshop::{CoachWorker, WorkshopState};

pub mod battle;
pub mod career;
pub mod duel_circle;
pub mod engine;
pub mod gear_room;
pub mod modals;
pub mod mouse;
pub mod spellbook;
pub mod spiral_map;
pub mod title_hub;
pub mod trainers_shop;
pub mod wizard_create;
pub mod workshop;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NextStageTarget {
    Career { world_idx: usize, enc_idx: usize },
    Puzzle(usize),
    Tutorial(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Title,
    WizardCreate,
    Hub(usize),
    Duel,
    Spellbook,
    Gear,
    Records,
    Settings,
    Career,
    Trainers,
    TcShop,
}

pub struct App {
    pub options: CliOptions,
    input: Gamepads,
    sprites: SpriteStore,
    storage: Storage,
    spells: Arc<SpellCatalog>,
    gear: GearCatalog,
    deck: DeckList,
    worlds: WorldCatalog,
    puzzles: PuzzleCatalog,
    tutorials: TutorialCatalog,
    i18n: I18nCatalog,
    language: String,
    theme: ThemeId,
    speed: Speed,
    render_quality: RenderQuality,
    career: CareerState,
    progress: storage::Progress,
    screen: Screen,
    return_screen: Screen,
    focus: Target,
    hover: Option<Target>,
    hits: UiHitMap,
    modal: Option<modals::Modal>,
    terminal_focused: bool,
    config: DuelConfig,
    selection: usize,
    career_button_focus: Option<usize>,
    career_map_view: bool,
    spellbook_filter: usize,
    gear_tab: usize,
    wizard_create: wizard_create::WizardCreateState,
    notice: Option<String>,
    battle: Option<Battle>,
    last_replay: Option<ReplayRecord>,
    selected_world: usize,
    workshop: WorkshopState,
    title_camera: Camera3D,
    last_update: Instant,
    last_mouse_pos: Option<Position>,
    drag_last: Option<Position>,
    right_drag_opened_pause: bool,
}

impl App {
    pub fn new(options: CliOptions) -> std::io::Result<Self> {
        let storage = Storage::new(
            options
                .save_dir
                .clone()
                .unwrap_or_else(storage::default_save_dir),
        );
        let loaded = storage.load()?;
        let sprites = SpriteStore::new(options.assets_dir.as_deref(), options.original_art_only)?;
        let theme = options
            .theme
            .as_deref()
            .and_then(|slug| ThemeId::ALL.into_iter().find(|id| id.slug() == slug))
            .unwrap_or(loaded.settings.theme);
        let language = options
            .lang
            .as_deref()
            .map(normalize_lang)
            .unwrap_or_else(|| normalize_lang(&loaded.settings.lang));
        let spells = Arc::new(SpellCatalog::embedded());
        let gear = GearCatalog::embedded();
        let mut career = loaded.career;
        battle::normalize_career(&mut career, &spells);
        let deck = loaded.deck.unwrap_or_else(|| {
            battle::build_starter_deck(
                career.wizard.school,
                career.wizard.level,
                &spells,
                &gear,
                Some(&career.wizard.learned_spells),
            )
        });
        let replay_files = storage.replays().unwrap_or_default();
        let mut workshop = WorkshopState {
            replay_files,
            ..WorkshopState::default()
        };
        if let Some(first) = workshop.replay_files.first().cloned()
            && let Ok((Some(rec), _)) = storage.read::<ReplayRecord>(&first)
        {
            workshop.replay_cursor = rec.events.len();
            workshop.loaded_replay = Some(rec);
        }

        let screen = if options.preview {
            Screen::Spellbook
        } else {
            Screen::Title
        };
        Ok(Self {
            options,
            input: Gamepads::new(),
            sprites,
            storage,
            spells,
            gear,
            deck,
            worlds: WorldCatalog::embedded(),
            puzzles: PuzzleCatalog::embedded(),
            tutorials: TutorialCatalog::embedded(),
            i18n: I18nCatalog::embedded(),
            language,
            theme,
            speed: loaded.settings.speed,
            render_quality: loaded.settings.render_quality,
            career,
            progress: loaded.progress,
            screen,
            return_screen: Screen::Title,
            focus: Target::Menu(0),
            hover: None,
            hits: UiHitMap::default(),
            modal: None,
            terminal_focused: true,
            config: DuelConfig::default(),
            selection: 0,
            career_button_focus: None,
            career_map_view: true,
            spellbook_filter: 0,
            gear_tab: 0,
            wizard_create: wizard_create::WizardCreateState::default(),
            notice: None,
            battle: None,
            last_replay: None,
            selected_world: 0,
            workshop,
            title_camera: Camera3D::title_showcase(),
            last_update: Instant::now(),
            last_mouse_pos: None,
            drag_last: None,
            right_drag_opened_pause: false,
        })
    }

    pub fn language(&self) -> &str {
        &self.language
    }

    pub fn theme(&self) -> ThemeId {
        self.theme
    }

    pub fn render_quality(&self) -> RenderQuality {
        self.render_quality
    }

    pub fn set_render_quality(&mut self, quality: RenderQuality) {
        self.render_quality = quality;
    }

    pub fn battle(&self) -> Option<&Battle> {
        self.battle.as_ref()
    }

    pub fn battle_mut(&mut self) -> Option<&mut Battle> {
        self.battle.as_mut()
    }

    pub fn hits(&self) -> &UiHitMap {
        &self.hits
    }

    pub fn is_wizard_created(&self) -> bool {
        self.career.wizard.created || !self.career.completed_encounters.is_empty()
    }

    fn save_settings(&self) -> std::io::Result<()> {
        self.storage.write(
            storage::SETTINGS,
            &storage::Settings {
                theme: self.theme,
                speed: self.speed,
                lang: self.language.clone(),
                render_quality: self.render_quality,
            },
        )
    }

    fn save_career(&self) -> std::io::Result<()> {
        self.storage.write(storage::CAREER, &self.career)
    }

    fn save_deck(&self) -> std::io::Result<()> {
        self.storage.write(storage::DECK, &self.deck)
    }

    fn refresh_replays(&mut self) {
        self.workshop.replay_files = self.storage.replays().unwrap_or_default();
    }

    fn load_selected_replay(&mut self) {
        let idx = self.workshop.selection;
        let Some(path) = self.workshop.replay_files.get(idx).cloned() else {
            return;
        };
        if let Ok((Some(rec), _)) = self.storage.read::<ReplayRecord>(&path) {
            self.workshop.replay_cursor = rec.events.len();
            self.workshop.loaded_replay = Some(rec);
            self.workshop.coach_report = None;
            self.workshop.coach_error = None;
            self.workshop.coach_worker = None;
        }
    }

    fn spawn_coach(&mut self) {
        if let Some(record) = self.workshop.loaded_replay.clone() {
            self.workshop.coach_report = None;
            self.workshop.coach_error = None;
            self.workshop.coach_worker = Some(CoachWorker::spawn(
                record,
                Arc::clone(&self.spells),
                self.gear.clone(),
            ));
        }
    }

    fn handle(&mut self, action: InputAction) -> std::io::Result<bool> {
        match action {
            InputAction::Hover(pos) => {
                // Ignore stationary duplicate Hover events so an unmoved mouse never steals keyboard focus!
                if self.last_mouse_pos == Some(pos) {
                    return Ok(false);
                }
                self.last_mouse_pos = Some(pos);
                let hit = self.hits.hit(pos);
                self.hover = hit;
                if let Some(target) = hit {
                    if let Some(modal) = self.modal.as_mut() {
                        match (modal, target) {
                            (
                                modals::Modal::Confirm { focus_confirm, .. },
                                Target::Command(Command::Confirm),
                            ) => {
                                *focus_confirm = true;
                                self.focus = target;
                            }
                            (
                                modals::Modal::Confirm { focus_confirm, .. },
                                Target::Command(Command::Cancel),
                            ) => {
                                *focus_confirm = false;
                                self.focus = target;
                            }
                            (modals::Modal::Pause { button_focus }, Target::Command(cmd)) => {
                                *button_focus = match cmd {
                                    Command::Cancel => 0,
                                    Command::Theme => 1,
                                    Command::Speed => 2,
                                    _ => 3,
                                };
                                self.focus = target;
                            }
                            (modals::Modal::DuelResult(res), Target::Command(cmd)) => {
                                res.button_focus = if res.shows_next_stage() {
                                    match cmd {
                                        Command::NextStage => 0,
                                        Command::PlayAgain => 1,
                                        Command::CoachReview => 2,
                                        _ => 3,
                                    }
                                } else {
                                    match cmd {
                                        Command::PlayAgain => 0,
                                        Command::CoachReview => 1,
                                        _ => 2,
                                    }
                                };
                                self.focus = target;
                            }
                            _ => {}
                        }
                    } else {
                        match (self.screen, target) {
                            (
                                Screen::Title | Screen::Hub(1) | Screen::Settings | Screen::Records,
                                Target::Menu(_),
                            ) => {
                                self.focus = target;
                            }
                            (Screen::WizardCreate, Target::Menu(idx)) if idx < SCHOOLS.len() => {
                                self.wizard_create.school_idx = idx;
                                self.focus = target;
                            }
                            (
                                Screen::WizardCreate,
                                Target::Command(
                                    Command::CycleName | Command::Confirm | Command::Back,
                                ),
                            ) => {
                                self.focus = target;
                            }
                            (Screen::Hub(0), Target::Menu(idx)) => {
                                if idx < self.worlds.worlds.len() {
                                    self.selected_world = idx;
                                    self.focus = target;
                                }
                            }
                            (
                                Screen::Hub(0),
                                Target::Command(Command::Confirm | Command::GearRoom),
                            ) => {
                                self.focus = target;
                            }
                            (Screen::Hub(2), Target::Menu(idx)) => {
                                self.workshop.selection = idx;
                                self.focus = target;
                            }
                            (Screen::Career, Target::Menu(idx)) => {
                                self.career_button_focus = None;
                                self.selection = idx;
                                self.focus = target;
                            }
                            (Screen::Career, Target::Command(cmd)) => {
                                if cmd != Command::ToggleMapView {
                                    self.career_button_focus = match cmd {
                                        Command::StartBattle => Some(0),
                                        Command::Trainer => Some(1),
                                        Command::TcShop => Some(2),
                                        Command::Spellbook => Some(3),
                                        Command::GearRoom => Some(4),
                                        Command::ToggleTeamUp => Some(5),
                                        _ => self.career_button_focus,
                                    };
                                    self.focus = target;
                                }
                            }
                            (
                                Screen::Spellbook
                                | Screen::Gear
                                | Screen::Trainers
                                | Screen::TcShop,
                                Target::Menu(idx),
                            ) => {
                                self.selection = idx;
                                self.focus = target;
                            }
                            (
                                Screen::Gear,
                                Target::Command(
                                    Command::EquipGear
                                    | Command::AddTcToDeck
                                    | Command::RemoveTcFromDeck
                                    | Command::Back,
                                ),
                            ) => {
                                self.focus = target;
                            }
                            (Screen::Duel, Target::Seat(is_player, slot)) => {
                                if let Some(b) = self.battle.as_mut()
                                    && !b.is_resolving_cinematic()
                                {
                                    let seat = SeatId {
                                        team: if is_player {
                                            TeamSide::Player
                                        } else {
                                            TeamSide::Enemy
                                        },
                                        slot,
                                    };
                                    if b.shown()
                                        .combatants
                                        .iter()
                                        .any(|c| c.seat == seat && c.is_alive())
                                    {
                                        b.target = Some(seat);
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            InputAction::Click(pos) => {
                self.right_drag_opened_pause = false;
                if self.screen == Screen::Duel && self.modal.is_none() {
                    self.drag_last = Some(pos);
                }
                if let Some(target) = self.hits.hit(pos) {
                    return self.handle_click(target);
                }
            }
            InputAction::RightClick(pos) => {
                self.right_drag_opened_pause = false;
                if self.modal.is_some() {
                    self.back()?;
                    return Ok(false);
                }
                if self.screen == Screen::Duel {
                    self.drag_last = Some(pos);
                    if let Some(Target::Card(idx)) = self.hits.hit(pos) {
                        if let Some(b) = self.battle.as_mut() {
                            b.selected = Some(idx);
                        }
                        self.focus = Target::Card(idx);
                        self.request_discard()?;
                        return Ok(false);
                    }
                    self.right_drag_opened_pause = true;
                }
                self.back()?;
            }
            InputAction::DragStart(pos) => {
                self.drag_last = Some(pos);
                if self.screen == Screen::Duel
                    && let Some(b) = self.battle.as_mut()
                {
                    b.camera.orbit_manual(0.0, 0.0);
                }
            }
            InputAction::DragMove(pos) => {
                if self.screen == Screen::Duel {
                    // If a right-button drag triggered Pause on MouseDown, smoothly cancel Pause & orbit!
                    if self.right_drag_opened_pause
                        && matches!(self.modal, Some(modals::Modal::Pause { .. }))
                    {
                        self.modal = None;
                        self.right_drag_opened_pause = false;
                    }
                    if self.modal.is_none()
                        && let Some(b) = self.battle.as_mut()
                    {
                        if let Some(last) = self.drag_last {
                            let dx = i32::from(pos.x) - i32::from(last.x);
                            let dy = i32::from(pos.y) - i32::from(last.y);
                            if dx != 0 || dy != 0 {
                                b.camera.orbit_manual(dx as f32 * 0.045, dy as f32 * 0.025);
                            }
                        } else {
                            b.camera.orbit_manual(0.0, 0.0);
                        }
                        self.drag_last = Some(pos);
                    }
                }
            }
            InputAction::DragEnd(_) => {
                self.drag_last = None;
                self.right_drag_opened_pause = false;
            }
            InputAction::CameraOrbitLeft => {
                if self.screen == Screen::Duel
                    && let Some(b) = self.battle.as_mut()
                {
                    b.camera.orbit_manual(-0.30, 0.0);
                } else if self.screen == Screen::Title {
                    self.title_camera.orbit_manual(-0.30, 0.0);
                } else if self.screen == Screen::Hub(2) && self.workshop.sub_tab % 3 == 2 {
                    self.workshop.replay_cursor = self.workshop.replay_cursor.saturating_sub(1);
                }
            }
            InputAction::CameraOrbitRight => {
                if self.screen == Screen::Duel
                    && let Some(b) = self.battle.as_mut()
                {
                    b.camera.orbit_manual(0.30, 0.0);
                } else if self.screen == Screen::Title {
                    self.title_camera.orbit_manual(0.30, 0.0);
                } else if self.screen == Screen::Hub(2)
                    && self.workshop.sub_tab % 3 == 2
                    && let Some(rec) = &self.workshop.loaded_replay
                    && self.workshop.replay_cursor < rec.events.len()
                {
                    self.workshop.replay_cursor += 1;
                }
            }
            InputAction::StepPrev => {
                if self.screen == Screen::Hub(2) && self.workshop.sub_tab % 3 == 2 {
                    self.workshop.replay_cursor = self.workshop.replay_cursor.saturating_sub(1);
                }
            }
            InputAction::StepNext => {
                if self.screen == Screen::Hub(2)
                    && self.workshop.sub_tab % 3 == 2
                    && let Some(rec) = &self.workshop.loaded_replay
                    && self.workshop.replay_cursor < rec.events.len()
                {
                    self.workshop.replay_cursor += 1;
                }
            }
            InputAction::ToggleMapView => {
                if self.screen == Screen::Career {
                    self.career_map_view = !self.career_map_view;
                }
            }
            InputAction::PageUp => self.jump_list(-6),
            InputAction::PageDown => self.jump_list(6),
            InputAction::JumpFirst => self.jump_list_edge(false),
            InputAction::JumpLast => self.jump_list_edge(true),
            InputAction::CameraReset => {
                if self.screen == Screen::Duel
                    && let Some(b) = self.battle.as_mut()
                {
                    b.camera.reset_auto();
                }
            }
            InputAction::ToggleRenderQuality => {
                self.render_quality = self.render_quality.toggle();
                self.save_settings()?;
            }
            InputAction::ToggleCombatLog => {
                if self.screen == Screen::Duel
                    && let Some(b) = self.battle.as_mut()
                {
                    b.show_log = !b.show_log;
                } else if self.screen == Screen::Title {
                    self.language = next_lang(&self.language);
                    self.save_settings()?;
                }
            }
            InputAction::ScrollUp(_) => self.scroll(-1),
            InputAction::ScrollDown(_) => self.scroll(1),
            InputAction::Up => self.navigate(-1),
            InputAction::Down => self.navigate(1),
            InputAction::Left => self.change(-1),
            InputAction::Right => self.change(1),
            InputAction::NextTab => self.cycle_tab(1),
            InputAction::PreviousTab => self.cycle_tab(-1),
            InputAction::SelectSlot(slot) => self.select_slot(slot)?,
            InputAction::Confirm => return self.confirm_current(),
            InputAction::Back => self.back()?,
            InputAction::Quit => return Ok(true),
            InputAction::Theme => {
                self.theme = self.theme.next();
                self.save_settings()?;
            }
            InputAction::Speed => {
                self.speed = self.speed.next();
                self.save_settings()?;
            }
            InputAction::Reload => self.sprites.reload()?,
            InputAction::Draw => {
                if self.screen == Screen::Duel {
                    self.draw_tc()?;
                } else {
                    // Outside Duel, lowercase `[t]` smoothly cycles Color Theme (matching footer hint `[T] Theme`)!
                    self.theme = self.theme.next();
                    self.save_settings()?;
                }
            }
            InputAction::Piles => self.show_piles(),
            InputAction::Inspect => {
                if let Some(b) = self.battle.as_mut() {
                    b.inspect = !b.inspect;
                }
            }
            InputAction::Discard => self.request_discard()?,
            InputAction::Pass | InputAction::PassStart => self.request_pass(),
            InputAction::PassEnd => {}
        }
        Ok(false)
    }

    fn handle_click(&mut self, target: Target) -> std::io::Result<bool> {
        if self.modal.is_some() {
            return self.activate_modal_target(target);
        }
        match target {
            Target::Command(_) | Target::Tab(_) | Target::Button(_) | Target::TcDrawer => {
                self.activate(target)
            }
            Target::Arena => {
                if let Some(b) = self.battle.as_mut() {
                    if b.is_resolving_cinematic() {
                        b.skip_cinematic_step(&self.spells, &self.i18n, &self.language);
                    } else if let Some(kind) = b.selected_target_kind(&self.spells)
                        && matches!(
                            kind,
                            TargetKind::SelfOnly
                                | TargetKind::AllEnemies
                                | TargetKind::AllAllies
                                | TargetKind::GlobalField
                                | TargetKind::OwnMinion
                        )
                    {
                        self.attempt_cast_selected();
                    }
                }
                Ok(false)
            }
            Target::Seat(is_player, slot) => {
                let seat = SeatId {
                    team: if is_player {
                        TeamSide::Player
                    } else {
                        TeamSide::Enemy
                    },
                    slot,
                };
                self.focus = target;
                let resolving = self
                    .battle
                    .as_ref()
                    .is_some_and(Battle::is_resolving_cinematic);
                if resolving {
                    if let Some(b) = self.battle.as_mut() {
                        b.skip_cinematic_step(&self.spells, &self.i18n, &self.language);
                    }
                    return Ok(false);
                }
                let is_reshuffle = self
                    .battle
                    .as_ref()
                    .is_some_and(|b| b.selected_is_reshuffle(&self.spells));
                if is_reshuffle {
                    self.modal = Some(modals::Modal::confirm(
                        modals::Confirm::Reshuffle,
                        Instant::now(),
                    ));
                    return Ok(false);
                }
                if let Some(b) = self.battle.as_mut() {
                    b.target = Some(seat);
                    if b.selected.is_some() {
                        b.cast_on_seat(seat, &self.spells);
                    }
                }
                Ok(false)
            }
            Target::Card(i) => {
                self.focus = target;
                let already = self.battle.as_ref().is_some_and(|b| b.selected == Some(i));
                if already {
                    self.attempt_cast_selected();
                } else if let Some(b) = self.battle.as_mut() {
                    b.selected = Some(i);
                    b.snap_target_to_legal(&self.spells);
                }
                Ok(false)
            }
            Target::Menu(i) => match self.screen {
                Screen::Title | Screen::Hub(1) | Screen::Settings | Screen::Records => {
                    self.focus = target;
                    self.activate(target)
                }
                Screen::WizardCreate => {
                    if i < SCHOOLS.len() {
                        self.wizard_create.school_idx = i;
                        self.focus = target;
                    }
                    Ok(false)
                }
                Screen::Hub(0) => {
                    if self.selected_world == i {
                        self.activate(target)
                    } else {
                        self.selected_world = i;
                        self.focus = target;
                        Ok(false)
                    }
                }
                Screen::Career => {
                    self.career_button_focus = None;
                    if self.selection == i {
                        self.activate(target)
                    } else {
                        self.selection = i;
                        self.focus = target;
                        Ok(false)
                    }
                }
                Screen::Spellbook | Screen::Gear | Screen::Trainers | Screen::TcShop => {
                    if self.selection == i {
                        self.activate(target)
                    } else {
                        self.selection = i;
                        self.focus = target;
                        Ok(false)
                    }
                }
                Screen::Hub(_) => {
                    if self.workshop.selection == i {
                        self.activate(target)
                    } else {
                        self.workshop.selection = i;
                        self.focus = target;
                        if self.workshop.sub_tab == 2 {
                            self.load_selected_replay();
                        }
                        Ok(false)
                    }
                }
                Screen::Duel => Ok(false),
            },
        }
    }

    fn select_slot(&mut self, slot: usize) -> std::io::Result<()> {
        if self.modal.is_some() {
            return Ok(());
        }
        if self.screen == Screen::Duel {
            let valid = self
                .battle
                .as_ref()
                .and_then(Battle::player)
                .is_some_and(|p| slot < p.hand.len());
            if valid {
                let already = self
                    .battle
                    .as_ref()
                    .is_some_and(|b| b.selected == Some(slot));
                self.focus = Target::Card(slot);
                if already {
                    self.attempt_cast_selected();
                } else if let Some(b) = self.battle.as_mut() {
                    b.selected = Some(slot);
                    b.snap_target_to_legal(&self.spells);
                }
            }
        } else if matches!(self.screen, Screen::Hub(_)) && slot < 3 {
            self.screen = Screen::Hub(slot);
            self.focus = Target::Menu(0);
            if slot == 2 {
                self.refresh_replays();
            }
        } else if self.screen == Screen::Gear && slot < 2 {
            self.gear_tab = slot;
            self.selection = 0;
            self.focus = Target::Menu(0);
        }
        Ok(())
    }

    fn scroll(&mut self, step: isize) {
        if let Some(modals::Modal::Text { lines, scroll, .. }) = self.modal.as_mut() {
            if step < 0 {
                *scroll = scroll.saturating_sub(1);
            } else if *scroll + 1 < lines.len() {
                *scroll += 1;
            }
            return;
        }
        if self.screen == Screen::Duel {
            if let Some(b) = self.battle.as_mut() {
                if b.show_log {
                    if step < 0 {
                        b.presenter.scroll_up(1);
                    } else {
                        b.presenter.scroll_down(1);
                    }
                } else {
                    b.camera.zoom_manual(step as f32 * 0.85);
                }
            }
            return;
        }
        self.navigate(step);
    }

    fn navigate(&mut self, step: isize) {
        if let Some(modal) = self.modal.as_mut() {
            match modal {
                modals::Modal::Confirm { focus_confirm, .. } => {
                    *focus_confirm = !*focus_confirm;
                }
                modals::Modal::Pause { button_focus } => {
                    *button_focus = button_focus.wrapping_add_signed(step + 4) % 4;
                }
                modals::Modal::DuelResult(res) => {
                    let count = res.button_count();
                    res.button_focus =
                        res.button_focus.wrapping_add_signed(step + count as isize) % count;
                }
                modals::Modal::Text { lines, scroll, .. } => {
                    if step < 0 {
                        *scroll = scroll.saturating_sub(1);
                    } else if *scroll + 1 < lines.len() {
                        *scroll += 1;
                    }
                }
            }
            return;
        }

        if self.screen == Screen::Duel {
            if let Some(b) = self.battle.as_mut() {
                let hand_len = b.player().map_or(0, |p| p.hand.len());
                if hand_len == 0 {
                    return;
                }
                match self.focus {
                    Target::Seat(_, _) if step > 0 => {
                        let idx = b.selected.unwrap_or(0).min(hand_len - 1);
                        b.selected = Some(idx);
                        self.focus = Target::Card(idx);
                    }
                    Target::Card(_) if step < 0 => {
                        if let Some(sel) = b.selected {
                            let legal = b.legal_target_seats(sel, &self.spells);
                            if !legal.is_empty() {
                                b.snap_target_to_legal(&self.spells);
                                if let Some(t) = b.target {
                                    self.focus = Target::Seat(t.team == TeamSide::Player, t.slot);
                                }
                            }
                        }
                    }
                    _ => {
                        let cur = b.selected.unwrap_or(0);
                        let next = cur.wrapping_add_signed(step + hand_len as isize) % hand_len;
                        b.selected = Some(next);
                        b.snap_target_to_legal(&self.spells);
                        self.focus = Target::Card(next);
                    }
                }
            }
            return;
        }

        if self.screen == Screen::WizardCreate {
            let len = SCHOOLS.len();
            self.wizard_create.school_idx = self
                .wizard_create
                .school_idx
                .wrapping_add_signed(step + len as isize)
                % len;
            self.focus = Target::Menu(self.wizard_create.school_idx);
            return;
        }

        let length = match self.screen {
            Screen::Title => title_hub::TITLE_MENU_COUNT,
            Screen::Hub(0) => self.worlds.worlds.len(),
            Screen::Hub(1) => title_hub::START + 1,
            Screen::Hub(2) => match self.workshop.sub_tab % 3 {
                0 => self.puzzles.puzzles.len(),
                1 => self.tutorials.lessons.len(),
                _ => self.workshop.replay_files.len(),
            },
            Screen::Hub(_) => 0,
            Screen::Settings => 6,
            Screen::Records => 2,
            Screen::Spellbook => {
                spellbook::filtered_indices(&self.spells, self.spellbook_filter).len()
            }
            Screen::Gear => {
                if self.gear_tab % 2 == 0 {
                    gear_room::ordered_gear(&self.gear, &self.career).len()
                } else {
                    gear_room::owned_tc_list(&self.career, &self.deck).len()
                }
            }
            Screen::Career => {
                self.career_button_focus = None;
                self.worlds
                    .worlds
                    .get(self.selected_world)
                    .map_or(0, |w| career::encounters(&self.worlds, &w.id).len())
            }
            Screen::Trainers => {
                let wid = self.current_world_id().to_owned();
                trainers_shop::trainer_offers(&self.worlds, &wid, &self.spells).len()
            }
            Screen::TcShop => {
                let wid = self.current_world_id().to_owned();
                trainers_shop::tc_shop_offers(&self.worlds, &wid, &self.spells).len()
            }
            Screen::Duel | Screen::WizardCreate => 0,
        };
        if length == 0 {
            return;
        }
        let current = match self.screen {
            Screen::Hub(0) => self.selected_world,
            Screen::Hub(2) => self.workshop.selection,
            Screen::Career
            | Screen::Spellbook
            | Screen::Gear
            | Screen::Trainers
            | Screen::TcShop => self.selection,
            _ => match self.focus {
                Target::Menu(i) => i,
                _ => 0,
            },
        };
        let next = current.wrapping_add_signed(step + length as isize) % length;
        self.focus = Target::Menu(next);
        match self.screen {
            Screen::Hub(0) => self.selected_world = next,
            Screen::Hub(2) => {
                self.workshop.selection = next;
                if self.workshop.sub_tab == 2 {
                    self.load_selected_replay();
                }
            }
            Screen::Career
            | Screen::Spellbook
            | Screen::Gear
            | Screen::Trainers
            | Screen::TcShop => {
                self.selection = next;
                self.notice = None;
            }
            _ => {}
        }
    }

    fn change(&mut self, step: isize) {
        if let Some(modal) = self.modal.as_mut() {
            match modal {
                modals::Modal::Confirm { focus_confirm, .. } => {
                    *focus_confirm = !*focus_confirm;
                }
                modals::Modal::DuelResult(res) => {
                    let count = res.button_count();
                    res.button_focus =
                        res.button_focus.wrapping_add_signed(step + count as isize) % count;
                }
                _ => {}
            }
            return;
        }

        match self.screen {
            Screen::WizardCreate => {
                // Keep focus visibly anchored on the selected school while cycling wizard name!
                self.wizard_create.cycle_name(step);
                self.focus = Target::Menu(self.wizard_create.school_idx);
            }
            Screen::Hub(0) => {
                let count = self.worlds.worlds.len();
                if count > 0 {
                    self.selected_world = self
                        .selected_world
                        .wrapping_add_signed(step + count as isize)
                        % count;
                    self.focus = Target::Menu(self.selected_world);
                }
            }
            Screen::Hub(1) => self.config.change(
                match self.focus {
                    Target::Menu(i) => i,
                    _ => 0,
                },
                step,
            ),
            Screen::Hub(2) => {
                // Left/Right ALWAYS switches Workshop sub-tabs (Puzzles <-> Tutorials <-> Replays);
                // replay timeline stepping uses `[` / `]` or `Q` / `E` so the keyboard is never trapped!
                self.workshop.sub_tab = self.workshop.sub_tab.wrapping_add_signed(step + 3) % 3;
                self.workshop.selection = 0;
                if self.workshop.sub_tab == 2 {
                    self.refresh_replays();
                    self.load_selected_replay();
                }
            }
            Screen::Career => {
                let count = if self.selected_encounter_has_team_up() {
                    6usize
                } else {
                    5usize
                };
                if self.career_button_focus == Some(0) && step < 0 {
                    self.career_button_focus = None;
                    self.focus = Target::Menu(self.selection);
                } else {
                    let cur = self
                        .career_button_focus
                        .map_or(if step > 0 { 0 } else { count - 1 }, |idx| {
                            idx.wrapping_add_signed(step + count as isize) % count
                        });
                    self.career_button_focus = Some(cur);
                }
            }
            Screen::Spellbook => {
                self.spellbook_filter = self
                    .spellbook_filter
                    .wrapping_add_signed(step + spellbook::FILTER_COUNT as isize)
                    % spellbook::FILTER_COUNT;
                self.selection = 0;
                self.focus = Target::Menu(0);
            }
            Screen::Gear => {
                self.gear_tab = (self.gear_tab + 1) % 2;
                self.selection = 0;
                self.notice = None;
                self.focus = Target::Menu(0);
            }
            Screen::Settings => {
                let row = match self.focus {
                    Target::Menu(i) => i,
                    _ => 0,
                };
                self.adjust_setting(row, step);
            }
            Screen::Records => {
                let cur = match self.focus {
                    Target::Menu(i) => i,
                    _ => 0,
                };
                self.focus = Target::Menu(cur.wrapping_add_signed(step + 2) % 2);
            }
            Screen::Duel => {
                if let Some(b) = self.battle.as_mut() {
                    if matches!(self.focus, Target::Seat(_, _)) {
                        // Strictly cycle ONLY legal seat targets for the currently selected spell!
                        let seats = b
                            .selected
                            .map(|sel| b.legal_target_seats(sel, &self.spells))
                            .filter(|list| !list.is_empty())
                            .unwrap_or_else(|| {
                                b.state
                                    .combatants
                                    .iter()
                                    .filter(|c| c.seat.team == TeamSide::Enemy && c.is_alive())
                                    .map(|c| c.seat)
                                    .collect()
                            });
                        if !seats.is_empty() {
                            let cur = b
                                .target
                                .and_then(|t| seats.iter().position(|e| *e == t))
                                .unwrap_or(0);
                            let next =
                                cur.wrapping_add_signed(step + seats.len() as isize) % seats.len();
                            b.target = Some(seats[next]);
                            self.focus = Target::Seat(
                                seats[next].team == TeamSide::Player,
                                seats[next].slot,
                            );
                        }
                    } else if let Some(player) = b.player() {
                        let len = player.hand.len();
                        if len > 0 {
                            let cur = b.selected.unwrap_or(0);
                            let next = cur.wrapping_add_signed(step + len as isize) % len;
                            b.selected = Some(next);
                            b.snap_target_to_legal(&self.spells);
                            self.focus = Target::Card(next);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn adjust_setting(&mut self, row: usize, step: isize) {
        match row {
            0 => {
                self.language = if step >= 0 {
                    next_lang(&self.language)
                } else {
                    prev_lang(&self.language)
                };
                let _ = self.save_settings();
            }
            1 => {
                self.theme = if step >= 0 {
                    self.theme.next()
                } else {
                    self.theme.prev()
                };
                let _ = self.save_settings();
            }
            2 => {
                self.speed = if step >= 0 {
                    self.speed.next()
                } else {
                    self.speed.prev()
                };
                let _ = self.save_settings();
            }
            3 => {
                self.render_quality = self.render_quality.toggle();
                let _ = self.save_settings();
            }
            4 => {
                let idx = SCHOOLS
                    .iter()
                    .position(|&s| s == self.career.wizard.school)
                    .unwrap_or(0);
                let next =
                    SCHOOLS[idx.wrapping_add_signed(step + SCHOOLS.len() as isize) % SCHOOLS.len()];
                self.career.wizard.school = next;
                self.career.wizard.equipped_gear_id = format!(
                    "gear_wizard_city_{}_lv1",
                    crate::theme::school_name(next).to_ascii_lowercase()
                );
                battle::normalize_career(&mut self.career, &self.spells);
                self.deck = battle::build_starter_deck(
                    next,
                    self.career.wizard.level,
                    &self.spells,
                    &self.gear,
                    Some(&self.career.wizard.learned_spells),
                );
                let _ = self.save_career();
                let _ = self.save_deck();
            }
            _ => {}
        }
    }

    fn cycle_tab(&mut self, step: isize) {
        if self.modal.is_some() {
            self.change(step);
            return;
        }
        match self.screen {
            Screen::Hub(current) => {
                let next = current.wrapping_add_signed(step + 3) % 3;
                self.screen = Screen::Hub(next);
                self.focus = Target::Menu(0);
                if next == 2 {
                    self.refresh_replays();
                    self.load_selected_replay();
                }
            }
            Screen::Spellbook => {
                self.spellbook_filter = self
                    .spellbook_filter
                    .wrapping_add_signed(step + spellbook::FILTER_COUNT as isize)
                    % spellbook::FILTER_COUNT;
                self.selection = 0;
                self.focus = Target::Menu(0);
            }
            Screen::Gear => {
                self.gear_tab = (self.gear_tab + 1) % 2;
                self.selection = 0;
                self.notice = None;
                self.focus = Target::Menu(0);
            }
            Screen::Career => {
                let count = if self.selected_encounter_has_team_up() {
                    6usize
                } else {
                    5usize
                };
                self.career_button_focus = match self.career_button_focus {
                    None => Some(0),
                    Some(i) => Some(i.wrapping_add_signed(step + count as isize) % count),
                };
            }
            Screen::Duel => {
                // Tab enters Aiming State and strictly cycles legal seat targets for the selected spell!
                if let Some(b) = self.battle.as_mut() {
                    let targets = b
                        .selected
                        .map(|sel| b.legal_target_seats(sel, &self.spells))
                        .filter(|list| !list.is_empty())
                        .unwrap_or_else(|| {
                            b.state
                                .combatants
                                .iter()
                                .filter(|c| c.seat.team == TeamSide::Enemy && c.is_alive())
                                .map(|c| c.seat)
                                .collect()
                        });
                    if !targets.is_empty() {
                        let already_aiming = matches!(self.focus, Target::Seat(_, _));
                        let cur = b
                            .target
                            .and_then(|t| targets.iter().position(|e| *e == t))
                            .unwrap_or(0);
                        let next = if already_aiming {
                            cur.wrapping_add_signed(step + targets.len() as isize) % targets.len()
                        } else {
                            cur
                        };
                        b.target = Some(targets[next]);
                        self.focus = Target::Seat(
                            targets[next].team == TeamSide::Player,
                            targets[next].slot,
                        );
                    }
                }
            }
            _ => {}
        }
    }

    fn confirm_current(&mut self) -> std::io::Result<bool> {
        if self.modal.is_some() {
            let cmd = match self.modal.as_ref() {
                Some(modals::Modal::Confirm { focus_confirm, .. }) => {
                    if *focus_confirm {
                        Command::Confirm
                    } else {
                        Command::Cancel
                    }
                }
                Some(modals::Modal::Pause { button_focus }) => match button_focus % 4 {
                    0 => Command::Cancel,
                    1 => Command::Theme,
                    2 => Command::Speed,
                    _ => Command::Back,
                },
                Some(modals::Modal::DuelResult(res)) => res.selected_command(),
                Some(modals::Modal::Text { .. }) => Command::Cancel,
                None => Command::Cancel,
            };
            return self.activate_modal_target(Target::Command(cmd));
        }

        if self.screen == Screen::WizardCreate {
            return match self.focus {
                Target::Command(Command::CycleName) => {
                    self.wizard_create.cycle_name(1);
                    Ok(false)
                }
                Target::Command(Command::Back) => {
                    self.back()?;
                    Ok(false)
                }
                _ => {
                    self.complete_wizard_creation()?;
                    Ok(false)
                }
            };
        }

        if self.screen == Screen::Career
            && let Some(btn) = self.career_button_focus
        {
            let cmd = match btn % 6 {
                0 => Command::StartBattle,
                1 => Command::Trainer,
                2 => Command::TcShop,
                3 => Command::Spellbook,
                4 => Command::GearRoom,
                _ => Command::ToggleTeamUp,
            };
            return self.activate(Target::Command(cmd));
        }

        if self.screen == Screen::Duel {
            if let Some(b) = self.battle.as_mut()
                && b.is_resolving_cinematic()
            {
                b.skip_cinematic_step(&self.spells, &self.i18n, &self.language);
                return Ok(false);
            }
            if let Some(sel) = self.battle.as_ref().and_then(|b| b.selected) {
                let already_aiming = matches!(self.focus, Target::Seat(_, _));
                let legal_seats = self
                    .battle
                    .as_ref()
                    .map(|b| b.legal_target_seats(sel, &self.spells))
                    .unwrap_or_default();
                if !already_aiming && legal_seats.len() >= 2 {
                    // Two-step keyboard aiming: first Enter enters Aiming State on first legal target!
                    if let Some(b) = self.battle.as_mut() {
                        b.snap_target_to_legal(&self.spells);
                        if let Some(t) = b.target {
                            self.focus = Target::Seat(t.team == TeamSide::Player, t.slot);
                        }
                    }
                } else {
                    self.attempt_cast_selected();
                }
            } else if let Some(b) = self.battle.as_mut()
                && b.player().is_some_and(|p| !p.hand.is_empty())
            {
                b.selected = Some(0);
                b.snap_target_to_legal(&self.spells);
                self.focus = Target::Card(0);
            }
            return Ok(false);
        }

        let target = match self.screen {
            Screen::Hub(0) => Target::Menu(self.selected_world),
            Screen::Hub(2) => Target::Menu(self.workshop.selection),
            Screen::Career
            | Screen::Spellbook
            | Screen::Gear
            | Screen::Trainers
            | Screen::TcShop => Target::Menu(self.selection),
            _ => self.focus,
        };
        self.activate(target)
    }

    fn complete_wizard_creation(&mut self) -> std::io::Result<()> {
        let school = self.wizard_create.school();
        let name = self.wizard_create.wizard_name(&self.language).to_owned();
        let wizard = WizardProfile::initialize_for_school(name, school, &self.spells, &self.gear);
        self.career = CareerState {
            wizard,
            completed_encounters: BTreeSet::new(),
        };
        self.deck = battle::build_starter_deck(
            school,
            self.career.wizard.level,
            &self.spells,
            &self.gear,
            Some(&self.career.wizard.learned_spells),
        );
        self.save_career()?;
        self.save_deck()?;
        self.selected_world = 0;
        self.screen = Screen::Hub(0);
        self.focus = Target::Menu(0);
        Ok(())
    }

    fn activate_modal_target(&mut self, target: Target) -> std::io::Result<bool> {
        let Some(modal) = self.modal.take() else {
            return Ok(false);
        };
        match (modal, target) {
            (
                modals::Modal::Confirm {
                    kind: modals::Confirm::Pass,
                    ..
                },
                Target::Command(Command::Confirm),
            ) => {
                if let Some(b) = self.battle.as_mut() {
                    b.lock(CastOrPass::Pass);
                }
            }
            (
                modals::Modal::Confirm {
                    kind: modals::Confirm::Discard(i),
                    ..
                },
                Target::Command(Command::Confirm),
            ) => {
                self.discard(i)?;
            }
            (
                modals::Modal::Confirm {
                    kind: modals::Confirm::Reshuffle,
                    ..
                },
                Target::Command(Command::Confirm),
            ) => {
                if let Some(b) = self.battle.as_mut() {
                    b.cast(&self.spells);
                }
            }
            (modals::Modal::Confirm { .. }, Target::Command(Command::Cancel | Command::Back)) => {}
            (modals::Modal::Pause { .. }, Target::Command(Command::Cancel)) => {}
            (modals::Modal::Pause { button_focus }, Target::Command(Command::Theme)) => {
                self.theme = self.theme.next();
                self.save_settings()?;
                self.modal = Some(modals::Modal::Pause { button_focus });
            }
            (modals::Modal::Pause { button_focus }, Target::Command(Command::Speed)) => {
                self.speed = self.speed.next();
                self.save_settings()?;
                self.modal = Some(modals::Modal::Pause { button_focus });
            }
            (modals::Modal::Pause { .. }, Target::Command(Command::Back)) => {
                self.battle = None;
                self.screen = self.return_screen;
                self.focus = Target::Menu(self.selection);
            }
            (modals::Modal::DuelResult(_), Target::Command(Command::NextStage)) => {
                self.advance_to_next_stage()?;
            }
            (modals::Modal::DuelResult(_), Target::Command(Command::PlayAgain)) => {
                self.replay_current_battle()?;
            }
            (modals::Modal::DuelResult(_), Target::Command(Command::CoachReview)) => {
                let rec = self
                    .battle
                    .as_ref()
                    .map(|b| b.replay().clone())
                    .or_else(|| self.last_replay.clone());
                self.battle = None;
                self.refresh_replays();
                self.workshop.sub_tab = 2;
                self.workshop.selection = 0;
                if let Some(record) = rec {
                    self.workshop.replay_cursor = record.events.len();
                    self.workshop.loaded_replay = Some(record);
                }
                self.spawn_coach();
                self.screen = Screen::Hub(2);
                self.focus = Target::Menu(0);
            }
            (modals::Modal::DuelResult(_), Target::Command(Command::Back | Command::Cancel)) => {
                self.battle = None;
                self.screen = self.return_screen;
                self.focus = Target::Menu(self.selection);
            }
            (modals::Modal::Text { .. }, _) => {}
            (other, _) => {
                self.modal = Some(other);
            }
        }
        Ok(false)
    }

    fn activate(&mut self, target: Target) -> std::io::Result<bool> {
        self.focus = target;
        match target {
            Target::Menu(i) => match self.screen {
                Screen::Title => match i {
                    0 => {
                        if !self.is_wizard_created() {
                            self.return_screen = Screen::Title;
                            self.screen = Screen::WizardCreate;
                            self.focus = Target::Menu(self.wizard_create.school_idx);
                        } else {
                            self.screen = Screen::Hub(0);
                            self.focus = Target::Menu(self.selected_world);
                        }
                    }
                    1 => {
                        self.return_screen = Screen::Title;
                        self.screen = Screen::WizardCreate;
                        self.focus = Target::Menu(self.wizard_create.school_idx);
                    }
                    2 => {
                        self.return_screen = Screen::Title;
                        self.screen = Screen::Spellbook;
                        self.selection = 0;
                        self.notice = None;
                    }
                    3 => {
                        self.return_screen = Screen::Title;
                        self.screen = Screen::Gear;
                        self.gear_tab = 0;
                        self.selection = 0;
                        self.notice = None;
                        self.focus = Target::Menu(0);
                    }
                    4 => {
                        self.refresh_replays();
                        self.screen = Screen::Records;
                        self.focus = Target::Menu(0);
                    }
                    5 => {
                        self.screen = Screen::Settings;
                        self.focus = Target::Menu(0);
                    }
                    _ => return Ok(true),
                },
                Screen::WizardCreate => {
                    if i < SCHOOLS.len() {
                        self.wizard_create.school_idx = i;
                    }
                }
                Screen::Hub(0) => {
                    self.selected_world = i.min(self.worlds.worlds.len().saturating_sub(1));
                    self.screen = Screen::Career;
                    self.selection = 0;
                    self.career_button_focus = None;
                    self.focus = Target::Menu(0);
                }
                Screen::Hub(1) => {
                    if i == title_hub::START {
                        self.start_free_duel()?;
                    } else {
                        self.config.change(i, 1);
                    }
                }
                Screen::Hub(2) => {
                    self.workshop.selection = i;
                    match self.workshop.sub_tab % 3 {
                        0 => self.start_selected_puzzle()?,
                        1 => self.start_selected_tutorial()?,
                        _ => {
                            self.load_selected_replay();
                            self.spawn_coach();
                        }
                    }
                }
                Screen::Hub(_) => {}
                Screen::Career => {
                    self.selection = i;
                    self.start_selected_encounter()?;
                }
                Screen::Trainers => {
                    self.selection = i;
                    self.learn_selected_trainer_spell()?;
                }
                Screen::TcShop => {
                    self.selection = i;
                    self.buy_selected_tc()?;
                }
                Screen::Spellbook => {
                    self.selection = i;
                    self.toggle_filtered_spell(1)?;
                }
                Screen::Gear => {
                    self.selection = i;
                    if self.gear_tab % 2 == 0 {
                        self.equip_selected_gear()?;
                    } else {
                        self.adjust_selected_tc_sideboard(1)?;
                    }
                }
                Screen::Records => {
                    if i == 0 {
                        self.refresh_replays();
                        self.workshop.sub_tab = 2;
                        self.workshop.selection = 0;
                        self.load_selected_replay();
                        self.screen = Screen::Hub(2);
                        self.focus = Target::Menu(0);
                    } else {
                        self.screen = Screen::Title;
                        self.focus = Target::Menu(4);
                    }
                }
                Screen::Settings => {
                    if i == 5 {
                        self.screen = Screen::Title;
                        self.focus = Target::Menu(5);
                    } else {
                        self.adjust_setting(i, 1);
                    }
                }
                Screen::Duel => {}
            },
            Target::Tab(i) => match self.screen {
                Screen::Spellbook => {
                    self.spellbook_filter = i % spellbook::FILTER_COUNT;
                    self.selection = 0;
                    self.focus = Target::Menu(0);
                }
                Screen::Gear => {
                    self.gear_tab = i % 2;
                    self.selection = 0;
                    self.notice = None;
                    self.focus = Target::Menu(0);
                }
                _ => {
                    self.screen = Screen::Hub(i % 3);
                    self.focus = Target::Menu(0);
                    if i % 3 == 2 {
                        self.refresh_replays();
                        self.load_selected_replay();
                    }
                }
            },
            Target::Button(i) => {
                if self.screen == Screen::Hub(2) {
                    self.workshop.sub_tab = i % 3;
                    self.workshop.selection = 0;
                    if self.workshop.sub_tab == 2 {
                        self.refresh_replays();
                        self.load_selected_replay();
                    }
                }
            }
            Target::TcDrawer => self.draw_tc()?,
            Target::Arena => {}
            Target::Card(i) => {
                if let Some(b) = self.battle.as_mut() {
                    if b.selected == Some(i) {
                        self.attempt_cast_selected();
                    } else {
                        b.selected = Some(i);
                    }
                }
            }
            Target::Seat(is_player, slot) => {
                if let Some(b) = self.battle.as_mut() {
                    b.target = Some(SeatId {
                        team: if is_player {
                            TeamSide::Player
                        } else {
                            TeamSide::Enemy
                        },
                        slot,
                    });
                }
            }
            Target::Command(cmd) => match cmd {
                Command::Cast => self.attempt_cast_selected(),
                Command::Draw => self.draw_tc()?,
                Command::Piles => self.show_piles(),
                Command::Inspect => {
                    if let Some(b) = self.battle.as_mut() {
                        b.inspect = !b.inspect;
                    }
                }
                Command::Pass => self.request_pass(),
                Command::Discard => self.request_discard()?,
                Command::Theme => {
                    self.theme = self.theme.next();
                    self.save_settings()?;
                }
                Command::CycleLang => {
                    self.language = next_lang(&self.language);
                    self.save_settings()?;
                    if self.screen == Screen::Title {
                        self.focus = Target::Menu(0);
                    }
                }
                Command::Speed => {
                    self.speed = self.speed.next();
                    self.save_settings()?;
                }
                Command::ToggleQuality => {
                    self.render_quality = self.render_quality.toggle();
                    self.save_settings()?;
                }
                Command::ToggleLog => {
                    if let Some(b) = self.battle.as_mut() {
                        b.show_log = !b.show_log;
                    }
                }
                Command::ToggleMapView => {
                    if self.screen == Screen::Career {
                        self.career_map_view = !self.career_map_view;
                        self.focus = Target::Menu(self.selection);
                    }
                }
                Command::CameraLeft => {
                    if let Some(b) = self.battle.as_mut() {
                        b.camera.orbit_manual(-0.30, 0.0);
                    }
                }
                Command::CameraRight => {
                    if let Some(b) = self.battle.as_mut() {
                        b.camera.orbit_manual(0.30, 0.0);
                    }
                }
                Command::CameraReset => {
                    if let Some(b) = self.battle.as_mut() {
                        b.camera.reset_auto();
                    }
                }
                Command::SkipCinematic => {
                    if let Some(b) = self.battle.as_mut() {
                        b.skip_cinematic_step(&self.spells, &self.i18n, &self.language);
                    }
                }
                Command::StartBattle => match self.screen {
                    Screen::Career => self.start_selected_encounter()?,
                    Screen::Hub(2) => match self.workshop.sub_tab % 3 {
                        0 => self.start_selected_puzzle()?,
                        1 => self.start_selected_tutorial()?,
                        _ => self.spawn_coach(),
                    },
                    _ => {}
                },
                Command::Trainer => {
                    self.screen = Screen::Trainers;
                    self.selection = 0;
                    self.notice = None;
                    self.focus = Target::Menu(0);
                }
                Command::TcShop => {
                    self.screen = Screen::TcShop;
                    self.selection = 0;
                    self.notice = None;
                    self.focus = Target::Menu(0);
                }
                Command::Spellbook => {
                    self.return_screen = self.screen;
                    self.screen = Screen::Spellbook;
                    self.selection = 0;
                    self.notice = None;
                    self.focus = Target::Menu(0);
                }
                Command::GearRoom => {
                    self.return_screen = self.screen;
                    self.screen = Screen::Gear;
                    self.gear_tab = 0;
                    self.selection = 0;
                    self.notice = None;
                    self.focus = Target::Menu(0);
                }
                Command::EquipGear => self.equip_selected_gear()?,
                Command::AddTcToDeck => self.adjust_selected_tc_sideboard(1)?,
                Command::RemoveTcFromDeck => self.adjust_selected_tc_sideboard(-1)?,
                Command::ToggleTeamUp => self.cycle_team_up()?,
                Command::NewWizard => {
                    self.return_screen = self.screen;
                    self.screen = Screen::WizardCreate;
                    self.focus = Target::Menu(self.wizard_create.school_idx);
                }
                Command::CycleName => {
                    self.wizard_create.cycle_name(1);
                }
                Command::AddCard => self.toggle_filtered_spell(1)?,
                Command::RemoveCard => self.toggle_filtered_spell(-1)?,
                Command::AutoDeck => {
                    self.deck = battle::build_starter_deck(
                        self.career.wizard.school,
                        self.career.wizard.level,
                        &self.spells,
                        &self.gear,
                        Some(&self.career.wizard.learned_spells),
                    );
                    self.save_deck()?;
                    self.notice = Some(
                        pick(
                            &self.language,
                            "● 已生成当前学派推荐卡组并保存",
                            "● 已生成當前學派推薦卡組並保存",
                            "● Auto-built recommended deck & saved",
                            "● 推奨デッキを自動編成し保存しました",
                        )
                        .to_owned(),
                    );
                }
                Command::SaveDeck => {
                    self.save_deck()?;
                    self.notice = Some(
                        pick(
                            &self.language,
                            "● 卡组已原子保存至本地",
                            "● 卡組已原子保存至本地",
                            "● Deck saved atomically",
                            "● デッキを保存しました",
                        )
                        .to_owned(),
                    );
                }
                Command::PrevStep => {
                    self.workshop.replay_cursor = self.workshop.replay_cursor.saturating_sub(1);
                }
                Command::NextStep => {
                    if let Some(rec) = &self.workshop.loaded_replay
                        && self.workshop.replay_cursor < rec.events.len()
                    {
                        self.workshop.replay_cursor += 1;
                    }
                }
                Command::RunCoach => self.spawn_coach(),
                Command::Confirm => match self.screen {
                    Screen::WizardCreate => self.complete_wizard_creation()?,
                    Screen::Hub(0) => {
                        self.screen = Screen::Career;
                        self.selection = 0;
                        self.career_button_focus = None;
                        self.focus = Target::Menu(0);
                    }
                    Screen::Trainers => self.learn_selected_trainer_spell()?,
                    Screen::TcShop => self.buy_selected_tc()?,
                    _ => {}
                },
                Command::Back | Command::Cancel => self.back()?,
                Command::NextStage | Command::PlayAgain | Command::CoachReview => {}
            },
        }
        Ok(false)
    }

    fn current_world_id(&self) -> &str {
        self.worlds
            .worlds
            .get(self.selected_world)
            .map_or("wizard_city", |w| w.id.as_str())
    }

    fn selected_encounter_has_team_up(&self) -> bool {
        let Some(world) = self.worlds.worlds.get(self.selected_world) else {
            return false;
        };
        let entries = career::encounters(&self.worlds, &world.id);
        entries
            .get(self.selection.min(entries.len().saturating_sub(1)))
            .is_some_and(|e| e.optional_ally_seats > 0)
    }

    fn cycle_team_up(&mut self) -> std::io::Result<()> {
        let Some(world) = self.worlds.worlds.get(self.selected_world) else {
            return Ok(());
        };
        let entries = career::encounters(&self.worlds, &world.id);
        let max_allies = entries
            .get(self.selection.min(entries.len().saturating_sub(1)))
            .map_or(0, |e| e.optional_ally_seats.min(3));
        if max_allies == 0 {
            return Ok(());
        }
        self.career.wizard.companion_count =
            (self.career.wizard.companion_count + 1) % (max_allies + 1);
        self.save_career()?;
        Ok(())
    }

    fn equip_selected_gear(&mut self) -> std::io::Result<()> {
        let presets = gear_room::ordered_gear(&self.gear, &self.career);
        let Some(&chosen) = presets.get(self.selection.min(presets.len().saturating_sub(1))) else {
            return Ok(());
        };
        let id = chosen.id.clone();
        let name = tr(&self.i18n, &self.language, &chosen.name_key);
        if self.career.equip_gear(&id, &self.gear) {
            self.save_career()?;
            self.notice = Some(format!(
                "● {}: {name}",
                pick(
                    &self.language,
                    "已穿戴装备",
                    "已穿戴裝備",
                    "Equipped",
                    "装備完了"
                )
            ));
        } else {
            self.notice = Some(
                pick(
                    &self.language,
                    "× 该装备尚未解锁",
                    "× 該裝備尚未解鎖",
                    "× Gear not unlocked yet",
                    "× 未解放の装備です",
                )
                .to_owned(),
            );
        }
        Ok(())
    }

    fn adjust_selected_tc_sideboard(&mut self, delta: isize) -> std::io::Result<()> {
        let tc_ids = gear_room::owned_tc_list(&self.career, &self.deck);
        let Some(&sid) = tc_ids.get(self.selection.min(tc_ids.len().saturating_sub(1))) else {
            return Ok(());
        };
        let max_tc = self
            .gear
            .deck(&self.deck.deck_gear_id)
            .map_or(8, |d| d.max_tc);
        let owned = self
            .career
            .wizard
            .tc_inventory
            .get(&sid)
            .copied()
            .unwrap_or(0)
            .min(u16::from(max_tc)) as u8;
        let used: u8 = self
            .deck
            .sideboard_tc
            .iter()
            .map(|(_, c)| *c)
            .fold(0u8, u8::saturating_add);
        if delta > 0 && used >= max_tc {
            self.notice = Some(
                pick(
                    &self.language,
                    "× 卡组备牌槽已满",
                    "× 卡組備牌槽已滿",
                    "× TC sideboard is full",
                    "× TC編成枠が満杯です",
                )
                .to_owned(),
            );
            return Ok(());
        }
        let max_copies = owned.max(1);
        adjust_card_copies(&mut self.deck.sideboard_tc, sid, delta, max_copies);
        self.save_deck()?;
        if let Some(sp) = self.spells.get(sid) {
            self.notice = Some(format!(
                "● {}",
                loc::spell_name(sp, &self.i18n, &self.language)
            ));
        }
        Ok(())
    }

    fn attempt_cast_selected(&mut self) {
        let is_reshuffle = self
            .battle
            .as_ref()
            .is_some_and(|b| b.selected_is_reshuffle(&self.spells));
        if is_reshuffle {
            self.modal = Some(modals::Modal::confirm(
                modals::Confirm::Reshuffle,
                Instant::now(),
            ));
            return;
        }
        if let Some(b) = self.battle.as_mut()
            && b.cast(&self.spells)
        {
            if b.player().is_some_and(|p| !p.hand.is_empty()) {
                b.selected = Some(0);
                b.snap_target_to_legal(&self.spells);
            }
            self.focus = Target::Card(0);
        }
    }

    fn request_pass(&mut self) {
        if self.screen == Screen::Duel && self.battle.as_ref().and_then(Battle::player).is_some() {
            self.modal = Some(modals::Modal::confirm(
                modals::Confirm::Pass,
                Instant::now(),
            ));
        }
    }

    fn request_discard(&mut self) -> std::io::Result<()> {
        let Some((i, needs_confirm)) = self.battle.as_ref().and_then(|b| {
            b.selected.and_then(|i| {
                b.player().and_then(|p| {
                    let is_tc = p
                        .hand_source
                        .get(i)
                        .is_some_and(|s| *s == SpellSourceKind::TreasureCard);
                    let is_reshuffle = p
                        .hand
                        .get(i)
                        .and_then(|id| self.spells.get(*id))
                        .is_some_and(|sp| {
                            sp.effects
                                .iter()
                                .any(|e| matches!(e, wdt_model::EffectAtom::Reshuffle))
                        });
                    (i < p.hand.len()).then_some((i, is_tc || is_reshuffle))
                })
            })
        }) else {
            return Ok(());
        };
        if needs_confirm {
            self.modal = Some(modals::Modal::confirm(
                modals::Confirm::Discard(i),
                Instant::now(),
            ));
        } else {
            self.discard(i)?;
        }
        Ok(())
    }

    fn discard(&mut self, i: usize) -> std::io::Result<()> {
        if let Some(b) = self.battle.as_mut() {
            b.discard(i, &self.spells, &self.i18n, &self.language)
                .map_err(std::io::Error::other)?;
        }
        Ok(())
    }

    fn draw_tc(&mut self) -> std::io::Result<()> {
        if let Some(b) = self.battle.as_mut() {
            b.draw(&self.spells, &self.i18n, &self.language)
                .map_err(std::io::Error::other)?;
        }
        Ok(())
    }

    fn show_piles(&mut self) {
        if let Some(p) = self.battle.as_ref().and_then(Battle::player) {
            let mut lines = Vec::new();
            battle::pile(
                pick(&self.language, "抽牌堆", "抽牌堆", "Draw Pile", "山札"),
                &p.draw_pile,
                &self.spells,
                &self.i18n,
                &self.language,
                &mut lines,
            );
            battle::pile(
                pick(&self.language, "弃牌堆", "棄牌堆", "Discard Pile", "捨て札"),
                &p.discard_pile,
                &self.spells,
                &self.i18n,
                &self.language,
                &mut lines,
            );
            battle::pile(
                pick(
                    &self.language,
                    "已消耗宝藏卡",
                    "已消耗寶藏卡",
                    "Spent TC Pile",
                    "消費済みTC",
                ),
                &p.spent_tc_pile,
                &self.spells,
                &self.i18n,
                &self.language,
                &mut lines,
            );
            self.modal = Some(modals::Modal::text(
                pick(
                    &self.language,
                    "牌堆详情",
                    "牌堆詳情",
                    "DECK PILES",
                    "山札・捨て札詳細",
                ),
                lines,
            ));
        }
    }

    fn start_free_duel(&mut self) -> std::io::Result<()> {
        let mut config = self.config.clone();
        if self.options.engine_enemy {
            config.external = self.options.engine_command.clone();
        }
        let b = Battle::new(config, &self.spells, &self.gear, &self.i18n, &self.language)
            .map_err(std::io::Error::other)?;
        self.enter_battle(b, Screen::Hub(1));
        Ok(())
    }

    fn start_selected_encounter(&mut self) -> std::io::Result<()> {
        let Some(world) = self.worlds.worlds.get(self.selected_world) else {
            return Ok(());
        };
        let entries = career::encounters(&self.worlds, &world.id);
        let idx = self.selection.min(entries.len().saturating_sub(1));
        if !career::unlocked(
            &self.worlds,
            self.selected_world,
            &entries,
            idx,
            &self.career,
        ) {
            return Ok(());
        }
        let Some(encounter) = entries.get(idx).copied().cloned() else {
            return Ok(());
        };
        let external = self
            .options
            .engine_enemy
            .then(|| self.options.engine_command.clone())
            .flatten();
        let b = Battle::new_encounter(
            &encounter,
            &self.career,
            &self.deck,
            &self.spells,
            &self.gear,
            external,
            &self.i18n,
            &self.language,
        )
        .map_err(std::io::Error::other)?;
        self.enter_battle(b, Screen::Career);
        Ok(())
    }

    fn start_selected_puzzle(&mut self) -> std::io::Result<()> {
        let Some(puzzle) = self.puzzles.puzzles.get(self.workshop.selection).cloned() else {
            return Ok(());
        };
        let b = Battle::new_puzzle(
            &puzzle,
            &self.spells,
            &self.gear,
            &self.i18n,
            &self.language,
        )
        .map_err(std::io::Error::other)?;
        self.enter_battle(b, Screen::Hub(2));
        Ok(())
    }

    fn start_selected_tutorial(&mut self) -> std::io::Result<()> {
        let Some(lesson) = self.tutorials.lessons.get(self.workshop.selection).cloned() else {
            return Ok(());
        };
        let b = Battle::new_tutorial(
            &lesson,
            0,
            &self.spells,
            &self.gear,
            &self.i18n,
            &self.language,
        )
        .map_err(std::io::Error::other)?;
        self.enter_battle(b, Screen::Hub(2));
        Ok(())
    }

    fn next_stage_target(&self, mode: &BattleMode) -> Option<(NextStageTarget, String)> {
        match mode {
            BattleMode::CareerEncounter { encounter, .. } => {
                let world_idx = self
                    .worlds
                    .worlds
                    .iter()
                    .position(|w| w.id == encounter.world_id)?;
                let entries = career::encounters(&self.worlds, &encounter.world_id);
                let enc_idx = entries.iter().position(|e| e.id == encounter.id)?;
                if enc_idx + 1 < entries.len() {
                    return Some((
                        NextStageTarget::Career {
                            world_idx,
                            enc_idx: enc_idx + 1,
                        },
                        pick(
                            &self.language,
                            "▸ 下一关",
                            "▸ 下一關",
                            "▸ Next Stage",
                            "▸ 次の戦",
                        )
                        .to_owned(),
                    ));
                }
                let next_world = world_idx + 1;
                if let Some(world) = self.worlds.worlds.get(next_world)
                    && spiral_map::world_unlocked(&self.worlds, next_world, &self.career)
                    && !career::encounters(&self.worlds, &world.id).is_empty()
                {
                    return Some((
                        NextStageTarget::Career {
                            world_idx: next_world,
                            enc_idx: 0,
                        },
                        pick(
                            &self.language,
                            "▸ 下一世界",
                            "▸ 下一世界",
                            "▸ Next World",
                            "▸ 次の世界",
                        )
                        .to_owned(),
                    ));
                }
                None
            }
            BattleMode::Puzzle { puzzle } => {
                let idx = self
                    .puzzles
                    .puzzles
                    .iter()
                    .position(|p| p.id == puzzle.id)?;
                (idx + 1 < self.puzzles.puzzles.len()).then(|| {
                    (
                        NextStageTarget::Puzzle(idx + 1),
                        pick(
                            &self.language,
                            "▸ 下一题",
                            "▸ 下一題",
                            "▸ Next Puzzle",
                            "▸ 次のパズル",
                        )
                        .to_owned(),
                    )
                })
            }
            BattleMode::Tutorial { lesson_id, .. } => {
                let idx = self
                    .tutorials
                    .lessons
                    .iter()
                    .position(|l| l.id == *lesson_id)?;
                (idx + 1 < self.tutorials.lessons.len()).then(|| {
                    (
                        NextStageTarget::Tutorial(idx + 1),
                        pick(
                            &self.language,
                            "▸ 下一课",
                            "▸ 下一課",
                            "▸ Next Lesson",
                            "▸ 次の演習",
                        )
                        .to_owned(),
                    )
                })
            }
            BattleMode::FreeDuel(_) => None,
        }
    }

    fn advance_to_next_stage(&mut self) -> std::io::Result<()> {
        let Some(mode) = self.battle.as_ref().map(|b| b.mode.clone()) else {
            return Ok(());
        };
        let Some((target, _)) = self.next_stage_target(&mode) else {
            self.battle = None;
            self.screen = self.return_screen;
            self.focus = Target::Menu(self.selection);
            return Ok(());
        };
        match target {
            NextStageTarget::Career { world_idx, enc_idx } => {
                self.selected_world = world_idx;
                self.selection = enc_idx;
                self.start_selected_encounter()?;
            }
            NextStageTarget::Puzzle(next_idx) => {
                self.workshop.sub_tab = 0;
                self.workshop.selection = next_idx;
                self.start_selected_puzzle()?;
            }
            NextStageTarget::Tutorial(next_idx) => {
                self.workshop.sub_tab = 1;
                self.workshop.selection = next_idx;
                self.start_selected_tutorial()?;
            }
        }
        Ok(())
    }

    fn replay_current_battle(&mut self) -> std::io::Result<()> {
        let Some(mode) = self.battle.as_ref().map(|b| b.mode.clone()) else {
            return Ok(());
        };
        let return_to = self.return_screen;
        let next_battle = match mode {
            BattleMode::FreeDuel(cfg) => {
                Battle::new(cfg, &self.spells, &self.gear, &self.i18n, &self.language)
            }
            BattleMode::CareerEncounter {
                encounter,
                external,
            } => Battle::new_encounter(
                &encounter,
                &self.career,
                &self.deck,
                &self.spells,
                &self.gear,
                external,
                &self.i18n,
                &self.language,
            ),
            BattleMode::Puzzle { puzzle } => Battle::new_puzzle(
                &puzzle,
                &self.spells,
                &self.gear,
                &self.i18n,
                &self.language,
            ),
            BattleMode::Tutorial { lesson_id, .. } => {
                let lesson = self
                    .tutorials
                    .lessons
                    .iter()
                    .find(|l| l.id == lesson_id)
                    .or_else(|| self.tutorials.lessons.first())
                    .cloned()
                    .ok_or_else(|| std::io::Error::other("Missing tutorial"))?;
                Battle::new_tutorial(
                    &lesson,
                    0,
                    &self.spells,
                    &self.gear,
                    &self.i18n,
                    &self.language,
                )
            }
        }
        .map_err(std::io::Error::other)?;
        self.enter_battle(next_battle, return_to);
        Ok(())
    }

    fn enter_battle(&mut self, mut battle: Battle, return_to: Screen) {
        if battle.player().is_some_and(|p| !p.hand.is_empty()) {
            battle.selected = Some(0);
            battle.snap_target_to_legal(&self.spells);
        }
        self.battle = Some(battle);
        self.return_screen = return_to;
        self.screen = Screen::Duel;
        self.focus = Target::Card(0);
        self.modal = None;
        self.drag_last = None;
    }

    fn learn_selected_trainer_spell(&mut self) -> std::io::Result<()> {
        let wid = self.current_world_id().to_owned();
        let offers = trainers_shop::trainer_offers(&self.worlds, &wid, &self.spells);
        let Some(offer) = offers.get(self.selection) else {
            return Ok(());
        };
        let Some(spell) = self.spells.get(offer.spell_id) else {
            return Ok(());
        };
        let (learned, msg) = trainers_shop::learn_trainer_spell(
            &mut self.career,
            spell,
            &self.spells,
            &self.i18n,
            &self.language,
        );
        self.notice = Some(msg);
        if learned {
            self.save_career()?;
        }
        Ok(())
    }

    fn buy_selected_tc(&mut self) -> std::io::Result<()> {
        let wid = self.current_world_id().to_owned();
        let offers = trainers_shop::tc_shop_offers(&self.worlds, &wid, &self.spells);
        let Some(&spell_id) = offers.get(self.selection) else {
            return Ok(());
        };
        let Some(spell) = self.spells.get(spell_id) else {
            return Ok(());
        };
        let (bought, msg) =
            trainers_shop::buy_tc(&mut self.career, spell, &self.i18n, &self.language);
        self.notice = Some(msg);
        if bought {
            self.save_career()?;
        }
        Ok(())
    }

    fn toggle_filtered_spell(&mut self, delta: isize) -> std::io::Result<()> {
        let indices = spellbook::filtered_indices(&self.spells, self.spellbook_filter);
        let Some(&catalog_idx) = indices.get(self.selection) else {
            return Ok(());
        };
        let Some(spell) = self.spells.spells.get(catalog_idx) else {
            return Ok(());
        };
        let max_copies = self
            .gear
            .deck(&self.deck.deck_gear_id)
            .map_or(4, |d| d.max_copies_per_spell)
            .min(spell.max_copies)
            .max(1);
        match spell.source_kind {
            SpellSourceKind::ItemCard => {
                if let Some(pos) = self
                    .deck
                    .disabled_item_cards
                    .iter()
                    .position(|id| *id == spell.id)
                {
                    self.deck.disabled_item_cards.remove(pos);
                } else {
                    self.deck.disabled_item_cards.push(spell.id);
                }
            }
            SpellSourceKind::TreasureCard => {
                adjust_card_copies(&mut self.deck.sideboard_tc, spell.id, delta, max_copies);
            }
            SpellSourceKind::Trained | SpellSourceKind::PetCard => {
                adjust_card_copies(&mut self.deck.main_cards, spell.id, delta, max_copies);
            }
        }
        self.save_deck()?;
        self.notice = Some(format!(
            "● {}",
            loc::spell_name(spell, &self.i18n, &self.language)
        ));
        Ok(())
    }

    fn back(&mut self) -> std::io::Result<()> {
        if let Some(modal) = self.modal.take() {
            if matches!(modal, modals::Modal::DuelResult(_)) {
                self.battle = None;
                self.screen = self.return_screen;
                self.focus = Target::Menu(self.selection);
            }
            return Ok(());
        }
        match self.screen {
            Screen::Duel => {
                if self.battle.as_ref().is_some_and(Battle::finished) {
                    self.battle = None;
                    self.screen = self.return_screen;
                    self.focus = Target::Menu(self.selection);
                } else if matches!(self.focus, Target::Seat(_, _)) {
                    // Cancel Aiming State gracefully back to Hand Selection without opening Pause!
                    let card_idx = self.battle.as_ref().and_then(|b| b.selected).unwrap_or(0);
                    self.focus = Target::Card(card_idx);
                } else {
                    self.modal = Some(modals::Modal::Pause { button_focus: 0 });
                }
            }
            Screen::Trainers | Screen::TcShop => {
                self.screen = Screen::Career;
                self.notice = None;
                self.focus = Target::Menu(self.selection);
            }
            Screen::Spellbook | Screen::Gear | Screen::WizardCreate => {
                self.screen = self.return_screen;
                self.notice = None;
                self.focus = Target::Menu(0);
            }
            Screen::Career => {
                self.screen = Screen::Hub(0);
                self.career_button_focus = None;
                self.focus = Target::Menu(self.selected_world);
            }
            Screen::Hub(_) | Screen::Records | Screen::Settings => {
                self.screen = Screen::Title;
                self.focus = Target::Menu(0);
            }
            Screen::Title => {}
        }
        Ok(())
    }

    fn list_length_for_paging(&self) -> usize {
        match self.screen {
            Screen::Spellbook => {
                spellbook::filtered_indices(&self.spells, self.spellbook_filter).len()
            }
            Screen::Gear => {
                if self.gear_tab % 2 == 0 {
                    gear_room::ordered_gear(&self.gear, &self.career).len()
                } else {
                    gear_room::owned_tc_list(&self.career, &self.deck).len()
                }
            }
            Screen::Career => self
                .worlds
                .worlds
                .get(self.selected_world)
                .map_or(0, |w| career::encounters(&self.worlds, &w.id).len()),
            Screen::Trainers => {
                let wid = self.current_world_id().to_owned();
                trainers_shop::trainer_offers(&self.worlds, &wid, &self.spells).len()
            }
            Screen::TcShop => {
                let wid = self.current_world_id().to_owned();
                trainers_shop::tc_shop_offers(&self.worlds, &wid, &self.spells).len()
            }
            Screen::Hub(2) => match self.workshop.sub_tab % 3 {
                0 => self.puzzles.puzzles.len(),
                1 => self.tutorials.lessons.len(),
                _ => self.workshop.replay_files.len(),
            },
            _ => 0,
        }
    }

    fn jump_list(&mut self, delta: isize) {
        if self.modal.is_some() {
            return;
        }
        let len = self.list_length_for_paging();
        if len == 0 {
            return;
        }
        let cur = if self.screen == Screen::Hub(2) {
            self.workshop.selection
        } else {
            self.selection
        };
        let next = if delta < 0 {
            cur.saturating_sub(delta.unsigned_abs())
        } else {
            cur.saturating_add(delta as usize).min(len - 1)
        };
        self.apply_paged_index(next);
    }

    fn jump_list_edge(&mut self, to_end: bool) {
        if self.modal.is_some() {
            return;
        }
        let len = self.list_length_for_paging();
        if len == 0 {
            return;
        }
        let next = if to_end { len - 1 } else { 0 };
        self.apply_paged_index(next);
    }

    fn apply_paged_index(&mut self, next: usize) {
        self.focus = Target::Menu(next);
        if self.screen == Screen::Hub(2) {
            self.workshop.selection = next;
            if self.workshop.sub_tab % 3 == 2 {
                self.load_selected_replay();
            }
        } else {
            if self.screen == Screen::Career {
                self.career_button_focus = None;
            }
            self.selection = next;
            self.notice = None;
        }
    }

    pub fn handle_input(&mut self, action: InputAction) -> std::io::Result<bool> {
        self.handle(action)
    }

    pub fn input_focus(&mut self, focused: bool) {
        self.terminal_focused = focused;
    }

    pub fn update(&mut self, now: Instant) -> std::io::Result<()> {
        let dt = now
            .saturating_duration_since(self.last_update)
            .as_secs_f32()
            .clamp(0.0, 0.1);
        self.last_update = now;
        if self.screen == Screen::Title {
            self.title_camera.step(dt);
        }
        self.workshop.poll_coach();

        let mut finished_outcome: Option<DuelOutcome> = None;
        if let Some(b) = self.battle.as_mut() {
            let outcome = b
                .tick(
                    now,
                    self.speed,
                    &self.spells,
                    &self.gear,
                    &self.i18n,
                    &self.language,
                )
                .map_err(std::io::Error::other)?;
            if b.finished() && !b.is_resolving_cinematic() && !b.result_shown {
                b.result_shown = true;
                finished_outcome = outcome.or(Some(DuelOutcome::Draw));
            }
        }

        if let Some(outcome) = finished_outcome
            && let Some(b) = self.battle.as_ref()
        {
            match outcome {
                DuelOutcome::PlayerWin => {
                    self.progress.wins += 1;
                    match &b.mode {
                        BattleMode::Puzzle { puzzle } => {
                            self.progress.completed_puzzles.insert(puzzle.id.clone());
                        }
                        BattleMode::Tutorial { lesson_id, .. } => {
                            self.progress.completed_tutorials.insert(lesson_id.clone());
                        }
                        _ => {}
                    }
                }
                DuelOutcome::EnemyWin => self.progress.losses += 1,
                DuelOutcome::Draw => self.progress.draws += 1,
            }
            let mut result_state = battle::apply_battle_rewards(
                b,
                &outcome,
                &mut self.career,
                &self.spells,
                &self.i18n,
                &self.language,
            );
            if outcome == DuelOutcome::PlayerWin
                && let Some((_, next_label)) = self.next_stage_target(&b.mode)
            {
                result_state.has_next_stage = true;
                result_state.next_label = Some(next_label);
            }
            let replay = b.replay().clone();
            self.storage.save_replay(&replay)?;
            self.last_replay = Some(replay);
            self.save_career()?;
            self.storage.write(storage::PROGRESS, &self.progress)?;
            self.modal = Some(modals::Modal::DuelResult(result_state));
        }

        let polled = self.input.poll(self.terminal_focused);
        for action in polled {
            self.handle(action)?;
        }
        Ok(())
    }
}

fn adjust_card_copies(
    list: &mut Vec<(wdt_model::SpellId, u8)>,
    id: wdt_model::SpellId,
    delta: isize,
    max_copies: u8,
) {
    if let Some(pos) = list.iter().position(|(known, _)| *known == id) {
        if delta > 0 {
            if list[pos].1 < max_copies {
                list[pos].1 += 1;
            } else {
                list.remove(pos);
            }
        } else if list[pos].1 > 1 {
            list[pos].1 -= 1;
        } else {
            list.remove(pos);
        }
    } else if delta > 0 {
        list.push((id, 1));
    }
}

pub fn render(buffer: &mut Buffer, area: Rect, app: &mut App) {
    app.hits = UiHitMap::default();
    let palette = app.theme.palette();
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            buffer[(x, y)].reset();
            buffer[(x, y)].set_bg(palette.background);
        }
    }
    let screen = app.screen;
    let hover = app.hover;
    let focus = app.focus;
    let mut bar = ButtonBar {
        buffer,
        hits: &mut app.hits,
        palette,
        hover,
    };
    match screen {
        Screen::Title => {
            title_hub::title(
                &mut bar,
                area,
                title_hub::TitleView {
                    sprites: &app.sprites,
                    career: &app.career,
                    spells: &app.spells,
                    gear: &app.gear,
                    worlds: &app.worlds,
                    progress: &app.progress,
                    i18n: &app.i18n,
                    replay_count: app.workshop.replay_files.len(),
                    camera: &app.title_camera,
                    quality: app.render_quality,
                    focus,
                    lang: &app.language,
                    theme: app.theme,
                },
            );
        }
        Screen::WizardCreate => {
            wizard_create::render(
                &mut bar,
                area,
                wizard_create::WizardCreateView {
                    state: &app.wizard_create,
                    spells: &app.spells,
                    gear: &app.gear,
                    i18n: &app.i18n,
                    lang: &app.language,
                    sprites: &app.sprites,
                    focus,
                },
            );
        }
        Screen::Hub(tab) => {
            title_hub::tabs(&mut bar, area, tab, focus, &app.language);
            match tab {
                0 => spiral_map::render(
                    &mut bar,
                    area,
                    spiral_map::SpiralMapView {
                        sprites: &app.sprites,
                        worlds: &app.worlds,
                        i18n: &app.i18n,
                        lang: &app.language,
                        career: &app.career,
                        selected_world: app.selected_world,
                        quality: app.render_quality,
                        focus,
                    },
                ),
                1 => title_hub::free_duel(
                    &mut bar,
                    area,
                    &app.config,
                    &app.sprites,
                    focus,
                    &app.language,
                ),
                _ => workshop::render(
                    &mut bar,
                    area,
                    workshop::WorkshopView {
                        state: &app.workshop,
                        puzzles: &app.puzzles,
                        tutorials: &app.tutorials,
                        spells: &app.spells,
                        progress: &app.progress,
                        i18n: &app.i18n,
                        lang: &app.language,
                        focus,
                    },
                ),
            }
        }
        Screen::Duel => {
            if let Some(b) = app.battle.as_ref() {
                duel_circle::render(
                    bar.buffer,
                    area,
                    bar.hits,
                    palette,
                    duel_circle::View {
                        battle: b,
                        spells: &app.spells,
                        i18n: &app.i18n,
                        lang: &app.language,
                        sprites: &app.sprites,
                        hover,
                        quality: app.render_quality,
                        aiming: matches!(focus, Target::Seat(_, _)),
                    },
                );
            }
        }
        Screen::Spellbook => spellbook::render(
            &mut bar,
            area,
            spellbook::Book {
                spells: &app.spells,
                words: &app.i18n,
                lang: &app.language,
                sprites: &app.sprites,
                filter: app.spellbook_filter,
                selection: app.selection,
                deck: &app.deck,
                gear: &app.gear,
                profile: &app.career.wizard,
                notice: app.notice.as_deref(),
            },
        ),
        Screen::Gear => gear_room::render(
            &mut bar,
            area,
            gear_room::GearRoomView {
                career: &app.career,
                deck: &app.deck,
                gear: &app.gear,
                spells: &app.spells,
                i18n: &app.i18n,
                lang: &app.language,
                sprites: &app.sprites,
                sub_tab: app.gear_tab,
                selection: app.selection,
                notice: app.notice.as_deref(),
                focus,
            },
        ),
        Screen::Records => title_hub::records(
            &mut bar,
            area,
            &app.progress,
            &app.career,
            app.workshop.replay_files.len(),
            focus,
            &app.language,
        ),
        Screen::Settings => title_hub::settings(
            &mut bar,
            area,
            title_hub::SettingsView {
                sprites: &app.sprites,
                lang: &app.language,
                theme: app.theme,
                speed: app.speed,
                quality: app.render_quality,
                wizard_school: app.career.wizard.school,
                focus,
            },
        ),
        Screen::Career => {
            if let Some(world) = app.worlds.worlds.get(app.selected_world) {
                let entries = career::encounters(&app.worlds, &world.id);
                career::render(
                    &mut bar,
                    area,
                    career::CareerView {
                        worlds: &app.worlds,
                        world_index: app.selected_world,
                        world_id: &world.id,
                        world_name_key: &world.name_key,
                        encounters: &entries,
                        career: &app.career,
                        deck: &app.deck,
                        spells: &app.spells,
                        i18n: &app.i18n,
                        lang: &app.language,
                        sprites: &app.sprites,
                        selection: app.selection,
                        button_focus: app.career_button_focus,
                        map_view: app.career_map_view,
                        quality: app.render_quality,
                        focus,
                    },
                );
            }
        }
        Screen::Trainers => {
            let wid = app
                .worlds
                .worlds
                .get(app.selected_world)
                .map_or("wizard_city", |w| w.id.as_str())
                .to_owned();
            let offers = trainers_shop::trainer_offers(&app.worlds, &wid, &app.spells);
            trainers_shop::render_trainers(
                &mut bar,
                area,
                trainers_shop::TrainerView {
                    worlds: &app.worlds,
                    world_id: &wid,
                    offers: &offers,
                    career: &app.career,
                    spells: &app.spells,
                    i18n: &app.i18n,
                    lang: &app.language,
                    sprites: &app.sprites,
                    selection: app.selection,
                    notice: app.notice.as_deref(),
                    focus,
                },
            );
        }
        Screen::TcShop => {
            let wid = app
                .worlds
                .worlds
                .get(app.selected_world)
                .map_or("wizard_city", |w| w.id.as_str())
                .to_owned();
            let wname = app
                .worlds
                .worlds
                .get(app.selected_world)
                .map(|w| tr(&app.i18n, &app.language, &w.name_key))
                .unwrap_or_else(|| wid.clone());
            let offers = trainers_shop::tc_shop_offers(&app.worlds, &wid, &app.spells);
            trainers_shop::render_tc_shop(
                &mut bar,
                area,
                trainers_shop::TcShopView {
                    world_name: &wname,
                    offers: &offers,
                    career: &app.career,
                    spells: &app.spells,
                    i18n: &app.i18n,
                    lang: &app.language,
                    sprites: &app.sprites,
                    selection: app.selection,
                    notice: app.notice.as_deref(),
                    focus,
                },
            );
        }
    }

    if let Some(modal) = &app.modal {
        modals::render(&mut bar, area, modal, &app.sprites, &app.language);
    }
}

pub fn layout(area: Rect) -> [Rect; 3] {
    Layout::horizontal([Constraint::Length(area.width / 3); 3])
        .flex(Flex::Center)
        .split(area)
        .to_vec()
        .try_into()
        .expect("three columns")
}
