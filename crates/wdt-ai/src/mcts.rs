// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use wdt_core::pips::{PipPool, can_cast_x, effective_pips};
use wdt_core::{BotView, CastOrPass, RoundPlan, TargetChoice};
use wdt_model::{EffectAtom, PipCost, SpellCatalog, SpellSourceKind, TargetKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiDifficulty {
    Apprentice,
    Initiate,
    Adept,
    Grandmaster,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TeamRole {
    Hitter,
    Buffer,
    Healer,
    Disruptor,
    Flex,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchConfig {
    pub difficulty: AiDifficulty,
    pub time_budget_ms: u64,
    pub samples: u32,
    pub seed: u64,
    pub team_role: TeamRole,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PuctEdge {
    pub visits: u32,
    pub value_sum: f64,
    pub prior: f64,
}

pub fn puct_score(edge: PuctEdge, parent_visits: u32, exploration: f64) -> f64 {
    let mean = if edge.visits == 0 {
        0.0
    } else {
        edge.value_sum / f64::from(edge.visits)
    };
    mean + exploration * edge.prior * f64::from(parent_visits).sqrt() / f64::from(1 + edge.visits)
}

/// Generates macro actions strictly from public + observer-owned hand state in `BotView`.
/// Never fabricates unknown opponent cards.
pub fn fold_macro_actions(view: &BotView) -> Vec<RoundPlan> {
    let spells = SpellCatalog::embedded();
    generate_legal_plans(view, &spells)
}

/// Generates all legal cast actions affordable with observer's current pips, plus optional
/// discard/TC-draw hand-cycling plans and a fallback `Pass` plan.
pub(crate) fn generate_legal_plans(view: &BotView, spells: &SpellCatalog) -> Vec<RoundPlan> {
    let pass = RoundPlan {
        seat: view.observer,
        discards: Vec::new(),
        draw_tc_count: 0,
        action: CastOrPass::Pass,
    };

    let Some(me) = view.combatants.iter().find(|c| c.seat == view.observer) else {
        return vec![pass];
    };
    if me.hp == 0 || me.stun_rounds > 0 {
        return vec![pass];
    }

    let pips = PipPool {
        white: me.white_pips,
        power: me.power_pips,
    };
    let team_count = view
        .combatants
        .iter()
        .filter(|c| c.seat.team == me.seat.team)
        .count();

    let mut plans = Vec::new();
    let mut seen_casts = BTreeSet::new();
    let mut uncastable_clutter: Vec<(usize, wdt_model::SpellId, u8, bool)> = Vec::new();

    for (hand_index, &spell_id) in view.observer_hand.iter().enumerate() {
        let Some(spell) = spells.get(spell_id) else {
            continue;
        };
        let same_school = spell.school == me.school;
        let eff_pips = effective_pips(pips, same_school);
        let affordable = match spell.pip_cost {
            PipCost::Fixed(0) => true,
            PipCost::Fixed(cost) => eff_pips >= cost,
            PipCost::AllPips => can_cast_x(pips),
        };
        if !affordable {
            let source = view
                .observer_hand_source
                .get(hand_index)
                .copied()
                .unwrap_or(spell.source_kind);
            let is_reshuffle = spell
                .effects
                .iter()
                .any(|e| matches!(e, EffectAtom::Reshuffle));
            if source != SpellSourceKind::TreasureCard && !is_reshuffle {
                let deficit = match spell.pip_cost {
                    PipCost::Fixed(cost) => cost.saturating_sub(eff_pips),
                    PipCost::AllPips => 1,
                };
                let is_core_aoe_or_nuke = spell.target_kind == TargetKind::AllEnemies
                    || matches!(spell.pip_cost, PipCost::Fixed(cost) if cost >= 4);
                uncastable_clutter.push((hand_index, spell_id, deficit, is_core_aoe_or_nuke));
            }
            continue;
        }
        // SummonMinion is only guaranteed legal in BotView when fewer than 4 ally seats are occupied.
        if spell
            .effects
            .iter()
            .any(|e| matches!(e, EffectAtom::SummonMinion { .. }))
            && team_count >= 4
        {
            continue;
        }
        for target in legal_targets_from_view(view, me.seat, spell.target_kind) {
            let key = (spell_id, format!("{target:?}"));
            if seen_casts.insert(key) {
                plans.push(RoundPlan {
                    seat: view.observer,
                    discards: Vec::new(),
                    draw_tc_count: 0,
                    action: CastOrPass::Cast { hand_index, target },
                });
            }
        }
    }

    // Add optional TC draw fallback when sideboard has TCs and hand has room.
    if !view.observer_sideboard.is_empty() && view.observer_hand.len() < 7 {
        plans.push(RoundPlan {
            seat: view.observer,
            discards: Vec::new(),
            draw_tc_count: 1,
            action: CastOrPass::Pass,
        });
    }

    // Add smart hand-cycling discard plan when hand is cluttered or bricked with uncastable cards.
    // Preserve at least one near-affordable core AOE/nuke (deficit <= 3) so Bosses keep finishers.
    if !uncastable_clutter.is_empty() && (view.observer_hand.len() >= 5 || plans.is_empty()) {
        let mut seen_unaffordable_ids = BTreeSet::new();
        let mut kept_core = false;
        let mut prioritized: Vec<(u8, usize)> = Vec::new();
        for (hand_index, spell_id, deficit, is_core) in uncastable_clutter {
            let is_duplicate = !seen_unaffordable_ids.insert(spell_id);
            if is_core && !is_duplicate && deficit <= 3 && !kept_core {
                kept_core = true;
                continue;
            }
            let priority = if is_duplicate {
                3
            } else if deficit >= 4 {
                2
            } else {
                1
            };
            prioritized.push((priority, hand_index));
        }
        prioritized.sort_unstable_by(|a, b| b.cmp(a));
        let mut discards: Vec<usize> = prioritized
            .into_iter()
            .take(2)
            .map(|(_, idx)| idx)
            .collect();
        if !discards.is_empty() {
            // Sort descending so sequential discard_hand_card calls remain index-safe.
            discards.sort_unstable_by(|a, b| b.cmp(a));
            let remaining_after = view.observer_hand.len() - discards.len();
            let draw_tc_count = if !view.observer_sideboard.is_empty() && remaining_after < 7 {
                1
            } else {
                0
            };
            plans.push(RoundPlan {
                seat: view.observer,
                discards,
                draw_tc_count,
                action: CastOrPass::Pass,
            });
        }
    }

    plans.push(pass);
    plans
}

fn legal_targets_from_view(
    view: &BotView,
    caster: wdt_core::SeatId,
    kind: TargetKind,
) -> Vec<TargetChoice> {
    match kind {
        TargetKind::SingleEnemy => view
            .combatants
            .iter()
            .filter(|c| c.seat.team != caster.team && c.hp > 0)
            .map(|c| TargetChoice::Seat(c.seat))
            .collect(),
        TargetKind::AllEnemies => {
            if view
                .combatants
                .iter()
                .any(|c| c.seat.team != caster.team && c.hp > 0)
            {
                vec![TargetChoice::AllEnemies]
            } else {
                Vec::new()
            }
        }
        TargetKind::SingleAlly => view
            .combatants
            .iter()
            .filter(|c| c.seat.team == caster.team && c.hp > 0)
            .map(|c| TargetChoice::Seat(c.seat))
            .collect(),
        TargetKind::AllAllies => vec![TargetChoice::AllAllies],
        TargetKind::SelfOnly => vec![TargetChoice::SelfSeat],
        // BotView does not expose minion_owner; skip OwnMinion spells to never emit illegal plans.
        TargetKind::OwnMinion => Vec::new(),
        TargetKind::GlobalField => vec![TargetChoice::Global],
    }
}

impl SearchConfig {
    pub(crate) fn effective_budget(self) -> u64 {
        let tier_budget = match self.difficulty {
            AiDifficulty::Apprentice => 60,
            AiDifficulty::Initiate => 140,
            AiDifficulty::Adept => 280,
            AiDifficulty::Grandmaster => 500,
        };
        if self.time_budget_ms == 100 {
            tier_budget
        } else {
            self.time_budget_ms.max(1).min(tier_budget)
        }
    }

    pub(crate) fn effective_samples(self) -> u32 {
        let tier_samples = match self.difficulty {
            AiDifficulty::Apprentice => 4,
            AiDifficulty::Initiate => 8,
            AiDifficulty::Adept => 16,
            AiDifficulty::Grandmaster => 32,
        };
        self.samples.max(1).min(tier_samples)
    }
}

impl Default for SearchConfig {
    fn default() -> Self {
        Self {
            difficulty: AiDifficulty::Apprentice,
            time_budget_ms: 100,
            samples: 64,
            seed: 0,
            team_role: TeamRole::Flex,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use wdt_core::TeamSide;

    #[test]
    fn masked_macro_generation_never_invents_cards() {
        let view = BotView {
            observer: wdt_core::SeatId {
                team: TeamSide::Player,
                slot: 0,
            },
            round: 1,
            first_team: TeamSide::Player,
            globals: Vec::new(),
            combatants: Vec::new(),
            observer_hand: Vec::new(),
            observer_hand_source: Vec::new(),
            observer_sideboard: Vec::new(),
            observer_draw_counts: BTreeMap::new(),
        };
        let macros = fold_macro_actions(&view);
        assert_eq!(macros.len(), 1);
        assert!(matches!(macros[0].action, CastOrPass::Pass));
        assert!(macros[0].discards.is_empty());
    }
}
