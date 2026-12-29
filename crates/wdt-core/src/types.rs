// SPDX-License-Identifier: GPL-3.0-only

use crate::state::DuelState;
use serde::{Deserialize, Serialize};
use wdt_model::{GearStats, School, SpellId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum TeamSide {
    Player,
    Enemy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SeatId {
    pub team: TeamSide,
    pub slot: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DuelPhase {
    Planning,
    Resolving,
    Finished,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TargetChoice {
    Seat(SeatId),
    AllEnemies,
    AllAllies,
    SelfSeat,
    OwnMinion,
    Global,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoundPlan {
    pub seat: SeatId,
    pub discards: Vec<usize>,
    pub draw_tc_count: u8,
    pub action: CastOrPass,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CastOrPass {
    Pass,
    Cast {
        hand_index: usize,
        target: TargetChoice,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HangingEffect {
    pub spell_id: SpellId,
    pub source_kind: wdt_model::SpellSourceKind,
    pub school: School,
    pub value_bp: i32,
    pub kind: HangingEffectKind,
    pub remaining: Option<u16>,
    #[serde(default)]
    pub prism_to: Option<School>,
    #[serde(default)]
    pub charges: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HangingEffectKind {
    Charm,
    Trap,
    Shield,
    Prism,
    Absorb,
    Dispel,
    Accuracy,
    HealModifier,
    StunBlock,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveOverTime {
    pub source: SeatId,
    pub applied_round: u32,
    pub school: School,
    pub remaining_rounds: u8,
    pub amount_per_tick: u16,
    pub is_heal: bool,
    #[serde(default)]
    pub initial_pending: bool,
    #[serde(default)]
    pub drain_pct: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CombatantState {
    pub seat: SeatId,
    pub school: School,
    pub hp: u16,
    pub max_hp: u16,
    pub gear: GearStats,
    pub white_pips: u8,
    pub power_pips: u8,
    pub hand: Vec<SpellId>,
    #[serde(default)]
    pub hand_source: Vec<wdt_model::SpellSourceKind>,
    pub charms: Vec<HangingEffect>,
    pub wards: Vec<HangingEffect>,
    pub over_time: Vec<ActiveOverTime>,
    pub stun_rounds: u8,
    #[serde(default)]
    pub stun_immune: bool,
    #[serde(default)]
    pub draw_pile: Vec<SpellId>,
    #[serde(default)]
    pub sideboard: Vec<SpellId>,
    #[serde(default)]
    pub discard_pile: Vec<SpellId>,
    #[serde(default)]
    pub spent_tc_pile: Vec<SpellId>,
    #[serde(default)]
    pub minion_owner: Option<SeatId>,
}

impl CombatantState {
    pub fn is_alive(&self) -> bool {
        self.hp > 0
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlobalEffect {
    pub school: School,
    pub kind: wdt_model::GlobalKind,
    pub value_bp: i32,
    pub source: SeatId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DuelSetup {
    pub seed: u32,
    pub combatants: Vec<CombatantState>,
    pub first_team: TeamSide,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CoreError {
    #[error("seat is not present in the duel")]
    UnknownSeat,
    #[error("invalid duel setup")]
    InvalidSetup,
    #[error("hand index is out of range")]
    InvalidHandIndex,
    #[error("duel is not accepting plans")]
    InvalidPhase,
    #[error("operation is not implemented in the Wave 0 skeleton")]
    NotImplemented,
    #[error("invalid WDPos encoding")]
    InvalidWdpos,
    #[error("masked WDPos contains private state")]
    LeakedPrivateState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ResolutionEvent {
    RoundStarted,
    CardDiscarded {
        seat: SeatId,
        spell_id: SpellId,
    },
    TreasureCardDrawn {
        seat: SeatId,
        spell_id: SpellId,
    },
    Passed {
        seat: SeatId,
    },
    SpellCast {
        seat: SeatId,
        spell_id: SpellId,
    },
    StunSkipped {
        seat: SeatId,
    },
    SpellFizzled {
        seat: SeatId,
    },
    SpellDispelled {
        seat: SeatId,
    },
    Damage {
        source: SeatId,
        target: SeatId,
        amount: u16,
    },
    Healed {
        source: SeatId,
        target: SeatId,
        amount: u16,
    },
    Finished(DuelOutcome),
    OverTimeTick {
        source: SeatId,
        target: SeatId,
        amount: u16,
        is_heal: bool,
    },
    EffectAdded {
        target: SeatId,
        kind: HangingEffectKind,
    },
    EffectRemoved {
        target: SeatId,
        kind: HangingEffectKind,
    },
    MinionSummoned {
        owner: SeatId,
        minion: SeatId,
    },
    MinionDismissed {
        owner: SeatId,
        minion: SeatId,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DamageEstimate {
    pub min_dmg: u16,
    pub max_dmg: u16,
    pub triggered_steps: Vec<String>,
    pub final_school: School,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DuelOutcome {
    PlayerWin,
    EnemyWin,
    Draw,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ResolutionStepKind {
    RoundStart,
    SeatCast {
        spell_id: SpellId,
        target: TargetChoice,
        resolved_targets: Vec<SeatId>,
        fizzled: bool,
        dispelled: bool,
    },
    SeatPass,
    SeatStunned,
    RoundEnd,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolutionStep {
    pub actor: Option<SeatId>,
    pub kind: ResolutionStepKind,
    pub events: Vec<ResolutionEvent>,
    pub post_step_state: DuelState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoundTrace {
    pub steps: Vec<ResolutionStep>,
    pub events: Vec<ResolutionEvent>,
}
