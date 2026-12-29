// SPDX-License-Identifier: GPL-3.0-only

mod belief;
mod coach;
mod eval;
mod mcts;
mod solver;
mod team;
mod wdi;

pub use belief::{HiddenWorld, SampledCombatant, sample_hidden_worlds};
pub use coach::{
    CoachEvidence, CoachRating, CoachReport, CoachTag, scan_duel_coach,
    scan_duel_coach_with_progress, tags_from_evidence,
};
pub use eval::{
    PlanSearchResult, StkEvaluation, StkPenalty, choose_plan, choose_plan_cancellable,
    evaluate_stk, should_preserve_high_multiplier_trap,
};
pub use mcts::{AiDifficulty, PuctEdge, SearchConfig, TeamRole, fold_macro_actions, puct_score};
pub use solver::{PuzzleAction, PuzzleSolution, verify_puzzle_solvable};
pub use team::{
    TeamAssignment, assign_roles, choose_companion_plans, choose_team_plans, trap_reserved_targets,
};
pub use wdi::{ENGINE_NAME, WDI_PROTOCOL_VERSION, run_wdi_stdio};

pub use wdt_core::{BotView, CastOrPass, CoreError, ReplayRecord, RoundPlan, SeatId};
pub use wdt_model::{GearCatalog, PuzzleDef, SpellCatalog};
