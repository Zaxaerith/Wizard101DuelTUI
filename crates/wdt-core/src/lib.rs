// SPDX-License-Identifier: GPL-3.0-only

pub mod bot_view;
pub mod lifo;
pub mod pips;
pub mod replay;
pub mod rng;
pub mod state;
pub mod types;
pub mod wdpos;

pub use bot_view::{BotView, estimate_damage_range};
pub use lifo::{
    DedupKey, EffectStack, HitInput, HitResult, add_hanging_effect, apply_damage_pipeline,
    apply_healing_pipeline, resolve_hit,
};
pub use pips::{PipPool, PipSpend, can_cast_x, effective_pips, spend_all_pips, spend_pips};
pub use replay::{ReplayPlayer, ReplayRecord, ReplayRecorder};
pub use rng::Mulberry32;
pub use state::DuelState;
pub use types::{
    ActiveOverTime, CastOrPass, CombatantState, CoreError, DamageEstimate, DuelOutcome, DuelPhase,
    DuelSetup, GlobalEffect, HangingEffect, HangingEffectKind, ResolutionEvent, ResolutionStep,
    ResolutionStepKind, RoundPlan, RoundTrace, SeatId, TargetChoice, TeamSide,
};
pub use wdpos::WDPos;
