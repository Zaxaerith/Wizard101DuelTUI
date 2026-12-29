// SPDX-License-Identifier: GPL-3.0-only

use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use wdt_core::bot_view::PublicCombatant;
use wdt_core::pips::{PipPool, can_cast_x, effective_pips};
use wdt_core::{
    BotView, CastOrPass, DedupKey, HangingEffectKind, RoundPlan, SeatId, TargetChoice, TeamSide,
    estimate_damage_range,
};
use wdt_model::{
    CharmKind, EffectAtom, GlobalKind, MAX_HAND_SIZE, PipCost, School, SpellCatalog, SpellDef,
    SpellId, TargetKind, WardKind,
};

use crate::{
    AiDifficulty, SearchConfig, TeamRole,
    belief::{HiddenWorld, sample_hidden_worlds},
    mcts::{PuctEdge, generate_legal_plans, puct_score},
    team::{assign_roles, trap_reserved_targets},
};

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PlannerContext<'a> {
    pub reserved_targets: &'a [(SeatId, SeatId)],
    pub human_ally: Option<SeatId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StkPenalty {
    BreaksHighMultiplierTrap,
    BreaksPowerPipTempo,
    IgnoresSchoolResistance,
    DiscardsReshuffleTooEarly,
    UnsafeFizzleRisk,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StkEvaluation {
    pub estimated_damage: u16,
    pub turns_to_lethal: Option<u16>,
    pub penalties: Vec<StkPenalty>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanSearchResult {
    pub plan: RoundPlan,
    pub win_probability_bp: u16,
    pub samples: u32,
    pub principal_variation: Vec<String>,
    pub turns_to_lethal: Option<u16>,
    pub penalties: Vec<StkPenalty>,
}

pub fn evaluate_stk(
    view: &BotView,
    spells: &SpellCatalog,
    caster: SeatId,
    target: SeatId,
) -> StkEvaluation {
    let Some(caster_view) = view.combatants.iter().find(|c| c.seat == caster) else {
        return StkEvaluation {
            estimated_damage: 0,
            turns_to_lethal: None,
            penalties: Vec::new(),
        };
    };
    let Some(target_view) = view.combatants.iter().find(|c| c.seat == target) else {
        return StkEvaluation {
            estimated_damage: 0,
            turns_to_lethal: None,
            penalties: Vec::new(),
        };
    };

    // If evaluating observer's own STK and hand is non-empty, consider hand + school catalog.
    let candidate_ids: Vec<SpellId> = if caster == view.observer && !view.observer_hand.is_empty() {
        let mut ids = view.observer_hand.clone();
        ids.extend(
            spells
                .spells
                .iter()
                .filter(|s| s.school == caster_view.school)
                .map(|s| s.id),
        );
        ids
    } else {
        spells
            .spells
            .iter()
            .filter(|spell| spell.school == caster_view.school)
            .map(|spell| spell.id)
            .collect()
    };

    let (damage, final_school) = candidate_ids
        .into_iter()
        .map(|id| {
            let estimate = estimate_damage_range(view, caster, id, target, spells);
            (estimate.max_dmg, estimate.final_school)
        })
        .max_by_key(|(damage, _)| *damage)
        .unwrap_or((0, caster_view.school));
    let turns = (damage > 0).then(|| target_view.hp.div_ceil(damage).max(1));
    let resist = target_view
        .gear
        .resist_pct
        .get(&final_school)
        .copied()
        .unwrap_or_default();
    let penalties = if resist > 35 {
        vec![StkPenalty::IgnoresSchoolResistance]
    } else {
        Vec::new()
    };
    StkEvaluation {
        estimated_damage: damage,
        turns_to_lethal: turns,
        penalties,
    }
}

pub fn choose_plan(
    view: &BotView,
    spells: &SpellCatalog,
    config: SearchConfig,
) -> Option<PlanSearchResult> {
    choose_plan_cancellable(view, spells, config, &AtomicBool::new(false))
}

pub fn choose_plan_cancellable(
    view: &BotView,
    spells: &SpellCatalog,
    config: SearchConfig,
    cancel: &AtomicBool,
) -> Option<PlanSearchResult> {
    let reserved = trap_reserved_targets(view, spells);
    choose_plan_with_context(
        view,
        spells,
        config,
        PlannerContext {
            reserved_targets: &reserved,
            human_ally: None,
        },
        cancel,
    )
}

pub(crate) fn choose_plan_with_context(
    view: &BotView,
    spells: &SpellCatalog,
    config: SearchConfig,
    ctx: PlannerContext<'_>,
    cancel: &AtomicBool,
) -> Option<PlanSearchResult> {
    if cancel.load(Ordering::Relaxed) {
        return None;
    }

    let budget = config.effective_budget();
    let sample_count = config.effective_samples();
    let started = std::time::Instant::now();
    let worlds = sample_hidden_worlds(view, spells, sample_count);

    let candidates = generate_legal_plans(view, spells);
    let target = view
        .combatants
        .iter()
        .filter(|combatant| combatant.seat.team != view.observer.team && combatant.hp > 0)
        .min_by_key(|combatant| combatant.hp)
        .map(|combatant| combatant.seat);
    let stk = target.map(|t| evaluate_stk(view, spells, view.observer, t));

    let hitter_seat = ctx.human_ally.or_else(|| {
        assign_roles(view)
            .into_iter()
            .find(|a| a.role == TeamRole::Hitter)
            .map(|a| a.seat)
    });

    // Score every legal candidate plan using Wizard101 tactical rules.
    let mut scored: Vec<ScoredCandidate> = candidates
        .into_iter()
        .map(|plan| {
            let eval = score_candidate_plan(view, spells, &plan, config, hitter_seat, ctx);
            ScoredCandidate {
                plan,
                score: eval.score,
                penalties: eval.penalties,
                is_lethal: eval.is_lethal,
            }
        })
        .collect();

    // Build PUCT edges from softmax/normalized priors over tactical scores.
    let max_raw = scored
        .iter()
        .map(|c| c.score)
        .fold(f64::NEG_INFINITY, f64::max);
    let exp_scores: Vec<f64> = scored
        .iter()
        .map(|c| ((c.score - max_raw) / 180.0).clamp(-30.0, 0.0).exp())
        .collect();
    let exp_sum: f64 = exp_scores.iter().sum::<f64>().max(1e-9);
    let mut edges: Vec<PuctEdge> = exp_scores
        .iter()
        .map(|e| PuctEdge {
            visits: 0,
            value_sum: 0.0,
            prior: e / exp_sum,
        })
        .collect();

    let exploration = match config.difficulty {
        AiDifficulty::Apprentice => 0.4,
        AiDifficulty::Initiate => 0.7,
        AiDifficulty::Adept => 1.0,
        AiDifficulty::Grandmaster => 1.25,
    };

    let mut total_visits = 0u32;
    let rollouts_per_world = match config.difficulty {
        AiDifficulty::Apprentice => 1,
        AiDifficulty::Initiate => 2,
        AiDifficulty::Adept => 3,
        AiDifficulty::Grandmaster => 4,
    };

    for world in &worlds {
        for _ in 0..rollouts_per_world {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            if started.elapsed().as_millis() >= u128::from(budget) && total_visits > 0 {
                break;
            }
            let best_idx = (0..edges.len())
                .max_by(|&a, &b| {
                    let sa = puct_score(edges[a], total_visits.max(1), exploration);
                    let sb = puct_score(edges[b], total_visits.max(1), exploration);
                    sa.total_cmp(&sb)
                })
                .unwrap_or(0);
            let value = evaluate_world_rollout(view, spells, world, &scored[best_idx], config);
            edges[best_idx].visits += 1;
            edges[best_idx].value_sum += value;
            total_visits += 1;
        }
        if started.elapsed().as_millis() >= u128::from(budget) && total_visits > 0 {
            break;
        }
    }

    // Add tiny deterministic Apprentice noise ONLY among non-lethal moves with similar tactical quality.
    if config.difficulty == AiDifficulty::Apprentice {
        for (idx, candidate) in scored.iter_mut().enumerate() {
            if !candidate.is_lethal && candidate.score > 0.0 {
                let h = mix_u64(
                    config
                        .seed
                        .wrapping_add(u64::from(view.round) * 31)
                        .wrapping_add(idx as u64 * 131),
                );
                let jitter = ((h % 35) as f64) - 17.0;
                candidate.score += jitter;
            }
        }
    }

    // Select final best action combining tactical score and PUCT rollout value.
    let best_idx = (0..scored.len())
        .max_by(|&a, &b| {
            let qa = if edges[a].visits > 0 {
                edges[a].value_sum / f64::from(edges[a].visits)
            } else {
                0.5
            };
            let qb = if edges[b].visits > 0 {
                edges[b].value_sum / f64::from(edges[b].visits)
            } else {
                0.5
            };
            let combined_a = scored[a].score + qa * 220.0;
            let combined_b = scored[b].score + qb * 220.0;
            combined_a.total_cmp(&combined_b)
        })
        .unwrap_or(0);

    let chosen = scored.swap_remove(best_idx);
    let plan = chosen.plan;
    let best_score = chosen.score;
    let mut penalties = chosen.penalties;
    let is_lethal = chosen.is_lethal;
    let win_prob = if edges[best_idx].visits > 0 {
        ((edges[best_idx].value_sum / f64::from(edges[best_idx].visits)) * 10_000.0)
            .clamp(200.0, 9_900.0) as u16
    } else {
        score_to_wp_bp(view, best_score, is_lethal)
    };
    let turns_to_lethal = if is_lethal {
        Some(1)
    } else {
        stk.as_ref().and_then(|s| s.turns_to_lethal)
    };
    if let Some(s) = stk {
        for p in s.penalties {
            if !penalties.contains(&p) {
                penalties.push(p);
            }
        }
    }

    let pv_token = format_action_token(&plan.action);
    let mut principal_variation = vec![pv_token];
    if let CastOrPass::Cast { hand_index, .. } = plan.action
        && let Some(&spell_id) = view.observer_hand.get(hand_index)
        && let Some(spell) = spells.get(spell_id)
    {
        principal_variation.push(spell.slug.clone());
    }

    Some(PlanSearchResult {
        plan,
        win_probability_bp: win_prob,
        samples: total_visits.max(1),
        principal_variation,
        turns_to_lethal,
        penalties,
    })
}

pub fn should_preserve_high_multiplier_trap(
    view: &BotView,
    target: SeatId,
    first_hit_damage: u16,
) -> bool {
    view.combatants
        .iter()
        .find(|combatant| combatant.seat == target)
        .is_some_and(|combatant| {
            combatant
                .wards
                .iter()
                .any(|ward| ward.kind == HangingEffectKind::Trap && ward.value_bp >= 5_000)
                && first_hit_damage < combatant.hp
        })
}

struct ScoredCandidate {
    plan: RoundPlan,
    score: f64,
    penalties: Vec<StkPenalty>,
    is_lethal: bool,
}

struct CandidateEval {
    score: f64,
    penalties: Vec<StkPenalty>,
    is_lethal: bool,
}

fn score_candidate_plan(
    view: &BotView,
    spells: &SpellCatalog,
    plan: &RoundPlan,
    config: SearchConfig,
    hitter_seat: Option<SeatId>,
    ctx: PlannerContext<'_>,
) -> CandidateEval {
    let Some(me) = view.combatants.iter().find(|c| c.seat == view.observer) else {
        return CandidateEval {
            score: 0.0,
            penalties: Vec::new(),
            is_lethal: false,
        };
    };

    let is_high_diff = matches!(
        config.difficulty,
        AiDifficulty::Adept | AiDifficulty::Grandmaster
    );
    let living_enemies: Vec<&PublicCombatant> = view
        .combatants
        .iter()
        .filter(|c| c.seat.team != me.seat.team && c.hp > 0)
        .collect();
    let living_allies: Vec<&PublicCombatant> = view
        .combatants
        .iter()
        .filter(|c| c.seat.team == me.seat.team && c.hp > 0)
        .collect();
    let human_view = ctx
        .human_ally
        .and_then(|seat| living_allies.iter().copied().find(|c| c.seat == seat));
    let primary_boss = living_enemies
        .iter()
        .copied()
        .max_by_key(|e| (e.max_hp, e.hp, std::cmp::Reverse(e.seat.slot)))
        .map(|e| e.seat);
    let lowest_ally = living_allies
        .iter()
        .copied()
        .min_by_key(|a| {
            let pct = u32::from(a.hp) * 100 / u32::from(a.max_hp.max(1));
            let human_tie = if Some(a.seat) == ctx.human_ally {
                0u8
            } else {
                1u8
            };
            (pct, human_tie, a.seat.slot)
        })
        .map(|a| (a.seat, u32::from(a.hp) * 100 / u32::from(a.max_hp.max(1))));
    let max_enemy_pressure = living_enemies
        .iter()
        .copied()
        .map(enemy_burst_pressure)
        .fold(0.0_f64, f64::max);
    let core_nuke_deficit = near_core_nuke_deficit(view, me, spells, living_enemies.len());

    let CastOrPass::Cast { hand_index, target } = &plan.action else {
        // Fallback Pass (or Discard+TC draw cycle when cluttered/bricked).
        let mut score = 0.0;
        if !plan.discards.is_empty() || plan.draw_tc_count > 0 {
            score += if is_high_diff { 55.0 } else { 24.0 };
        } else {
            let total_pips = me.white_pips + me.power_pips;
            if total_pips >= 7 {
                score -= 160.0;
            } else if total_pips >= 6 && is_high_diff {
                score -= 90.0;
            } else if is_high_diff && core_nuke_deficit.is_none() && view.round >= 2 {
                score -= 35.0;
            }
        }
        return CandidateEval {
            score,
            penalties: Vec::new(),
            is_lethal: false,
        };
    };

    let Some(&spell_id) = view.observer_hand.get(*hand_index) else {
        return CandidateEval {
            score: -10_000.0,
            penalties: Vec::new(),
            is_lethal: false,
        };
    };
    let Some(spell) = spells.get(spell_id) else {
        return CandidateEval {
            score: -10_000.0,
            penalties: Vec::new(),
            is_lethal: false,
        };
    };

    let source_kind = view
        .observer_hand_source
        .get(*hand_index)
        .copied()
        .unwrap_or(spell.source_kind);
    let pips = PipPool {
        white: me.white_pips,
        power: me.power_pips,
    };
    let pip_spend = match spell.pip_cost {
        PipCost::Fixed(c) => c,
        PipCost::AllPips => effective_pips(pips, spell.school == me.school),
    };

    let mut score = 0.0;
    let mut penalties = Vec::new();
    let mut is_lethal = false;

    // 1. Dispel check on self: bait with 0-pip spell, NEVER throw expensive spell into Dispel!
    let has_matching_dispel = me.charms.iter().any(|c| {
        c.kind == HangingEffectKind::Dispel
            && (c.school == spell.school || c.school == School::Universal)
    });
    if has_matching_dispel {
        if pip_spend == 0 {
            return CandidateEval {
                score: 420.0,
                penalties,
                is_lethal: false,
            };
        }
        return CandidateEval {
            score: -800.0 - f64::from(pip_spend) * 60.0,
            penalties,
            is_lethal: false,
        };
    }

    // 2. Effective accuracy
    let acc_gear = me
        .gear
        .accuracy_bonus
        .get(&spell.school)
        .copied()
        .unwrap_or(0);
    let acc_charms: i16 = me
        .charms
        .iter()
        .filter(|c| {
            c.kind == HangingEffectKind::Accuracy
                && (c.school == spell.school || c.school == School::Universal)
        })
        .map(|c| (c.value_bp / 100) as i16)
        .sum();
    let eff_acc = (i16::from(spell.base_accuracy) + acc_gear + acc_charms).clamp(0, 100);
    let acc_factor = f64::from(eff_acc) / 100.0;
    if eff_acc < 50 {
        penalties.push(StkPenalty::UnsafeFizzleRisk);
    }

    let affected_enemies: Vec<&PublicCombatant> = match target {
        TargetChoice::Seat(seat) => living_enemies
            .iter()
            .copied()
            .filter(|c| c.seat == *seat)
            .collect(),
        TargetChoice::AllEnemies => living_enemies.clone(),
        _ => Vec::new(),
    };
    let affected_allies: Vec<&PublicCombatant> = match target {
        TargetChoice::Seat(seat) => living_allies
            .iter()
            .copied()
            .filter(|c| c.seat == *seat)
            .collect(),
        TargetChoice::AllAllies => living_allies.clone(),
        TargetChoice::SelfSeat => vec![me],
        _ => Vec::new(),
    };

    let has_unaffordable_nuke_in_hand = has_bigger_unaffordable_hit(view, me, spells);
    let hp_pct = u32::from(me.hp) * 100 / u32::from(me.max_hp.max(1));
    let has_self_damage = spell
        .effects
        .iter()
        .any(|e| matches!(e, EffectAtom::SelfDamage { .. }));
    let positive_damage_charm_count = spell
        .effects
        .iter()
        .filter(|e| {
            matches!(
                e,
                EffectAtom::AddCharm {
                    value_bp,
                    kind: CharmKind::DamageMod,
                    ..
                } if *value_bp > 0
            )
        })
        .count();
    let offensive_trap_count = spell
        .effects
        .iter()
        .filter(|e| {
            matches!(
                e,
                EffectAtom::AddWard {
                    kind: WardKind::Trap,
                    target_self: false,
                    ..
                }
            )
        })
        .count();
    let shield_count = spell
        .effects
        .iter()
        .filter(|e| {
            matches!(
                e,
                EffectAtom::AddWard {
                    kind: WardKind::Shield,
                    ..
                }
            )
        })
        .count();
    let mut matched_any_damage_charm = false;
    let mut matched_any_trap = false;
    let mut matched_any_shield = false;

    // 3. Evaluate each effect atom
    for effect in &spell.effects {
        match effect {
            EffectAtom::Damage { .. }
            | EffectAtom::Drain { .. }
            | EffectAtom::Dot { .. }
            | EffectAtom::MultiHit { .. }
            | EffectAtom::RandomSchoolDamage { .. } => {
                let mut total_expected = 0.0;
                let mut kills = 0usize;
                let mut guaranteed_kills = 0usize;
                let mut overkill_total = 0.0;
                let mut total_drain_heal = 0.0;

                for enemy in &affected_enemies {
                    let est = estimate_damage_range(view, me.seat, spell_id, enemy.seat, spells);
                    let avg_dmg = (f64::from(est.min_dmg) + f64::from(est.max_dmg)) * 0.5;
                    let capped_dmg = avg_dmg.min(f64::from(enemy.hp));
                    total_expected += capped_dmg * acc_factor;

                    if est.min_dmg >= enemy.hp {
                        guaranteed_kills += 1;
                        kills += 1;
                        overkill_total += f64::from(est.min_dmg - enemy.hp);
                    } else if avg_dmg >= f64::from(enemy.hp) {
                        kills += 1;
                        overkill_total += avg_dmg - f64::from(enemy.hp);
                    }

                    if let EffectAtom::Drain { drain_pct, .. } = effect {
                        let heal = avg_dmg * f64::from(*drain_pct) / 100.0;
                        let missing = f64::from(me.max_hp.saturating_sub(me.hp));
                        total_drain_heal += heal.min(missing) * acc_factor;
                    }

                    // High-resist check (>35% resist on final school, >=30% for Adept/Grandmaster):
                    // cast matching Prism first if held!
                    let target_resist = enemy
                        .gear
                        .resist_pct
                        .get(&est.final_school)
                        .copied()
                        .unwrap_or(0);
                    let already_has_prism = enemy
                        .wards
                        .iter()
                        .any(|w| w.kind == HangingEffectKind::Prism && w.school == spell.school);
                    let hits_high_resist = if is_high_diff {
                        target_resist >= 30
                    } else {
                        target_resist > 35
                    };
                    if hits_high_resist && !already_has_prism && est.min_dmg < enemy.hp {
                        if target_resist > 35
                            && !penalties.contains(&StkPenalty::IgnoresSchoolResistance)
                        {
                            penalties.push(StkPenalty::IgnoresSchoolResistance);
                        }
                        if holds_affordable_prism_for(view, me, spell.school, spells) {
                            score -= if is_high_diff { 640.0 } else { 520.0 };
                        } else {
                            score -= 90.0;
                        }
                    }

                    // High-multiplier Trap / Feint preservation!
                    let is_weak_multihit_first = matches!(
                        effect,
                        EffectAtom::MultiHit { hits }
                            if hits.first().is_some_and(|(_, _, hi)| *hi <= 100)
                    );
                    if ctx.human_ally.is_some() {
                        // Strict companion Feint / high-multiplier trap protection lock (value_bp >= 4500).
                        let target_has_protected_trap = enemy.wards.iter().any(|w| {
                            w.kind == HangingEffectKind::Trap
                                && w.value_bp >= 4_500
                                && trap_triggered_by_effect(w.school, effect, est.final_school)
                        });
                        if target_has_protected_trap {
                            let can_kill_now = est.min_dmg >= enemy.hp;
                            let allowed_hitter_nuke = config.team_role == TeamRole::Hitter
                                && pip_spend > 0
                                && avg_dmg >= 450.0
                                && !is_weak_multihit_first;
                            if !can_kill_now && !allowed_hitter_nuke {
                                if !penalties.contains(&StkPenalty::BreaksHighMultiplierTrap) {
                                    penalties.push(StkPenalty::BreaksHighMultiplierTrap);
                                }
                                score -= 2_500.0;
                            }
                        }
                    } else {
                        let target_has_big_trap = enemy.wards.iter().any(|w| {
                            w.kind == HangingEffectKind::Trap
                                && w.value_bp >= 5_000
                                && trap_triggered_by_effect(w.school, effect, est.final_school)
                        });
                        if target_has_big_trap && est.max_dmg < enemy.hp {
                            let reserved_for_other = ctx
                                .reserved_targets
                                .iter()
                                .any(|(t, h)| *t == enemy.seat && *h != me.seat);
                            if reserved_for_other {
                                if !penalties.contains(&StkPenalty::BreaksHighMultiplierTrap) {
                                    penalties.push(StkPenalty::BreaksHighMultiplierTrap);
                                }
                                score -= 1_400.0;
                            } else {
                                let is_weak_wand_or_chip = pip_spend == 0
                                    || (base_max_damage(effect) <= 130 && enemy.hp > est.max_dmg);
                                if is_weak_multihit_first {
                                    if !penalties.contains(&StkPenalty::BreaksHighMultiplierTrap) {
                                        penalties.push(StkPenalty::BreaksHighMultiplierTrap);
                                    }
                                    score -= 750.0;
                                } else if is_weak_wand_or_chip {
                                    if !penalties.contains(&StkPenalty::BreaksHighMultiplierTrap) {
                                        penalties.push(StkPenalty::BreaksHighMultiplierTrap);
                                    }
                                    score -= 950.0;
                                }
                            }
                        }
                    }
                }

                if kills > 0 {
                    score += guaranteed_kills as f64 * 1_600.0
                        + (kills - guaranteed_kills) as f64 * 1_100.0;
                    if kills >= living_enemies.len() {
                        is_lethal = true;
                        score += 2_400.0;
                    }
                    // Prefer efficient lethal over wasteful overkill
                    score -= overkill_total * 0.08 + f64::from(pip_spend) * 14.0;
                }

                score += total_expected * 1.15;

                // Reward multi-target AOE casts when hitting multiple living enemies safely.
                if affected_enemies.len() >= 2
                    && total_expected > 0.0
                    && !penalties.contains(&StkPenalty::BreaksHighMultiplierTrap)
                {
                    score += 85.0 * (affected_enemies.len() - 1) as f64;
                }

                // Drain healing bonus when injured
                if total_drain_heal > 0.0 {
                    let heal_weight = if hp_pct < 45 {
                        1.8
                    } else if hp_pct < 70 {
                        0.9
                    } else {
                        0.3
                    };
                    score += total_drain_heal * heal_weight;
                }

                // Pip preservation bias when saving for a core AOE / high-damage finisher.
                if kills == 0 && has_unaffordable_nuke_in_hand && pip_spend > 0 && pip_spend <= 2 {
                    score -= 35.0;
                }
                if is_high_diff
                    && kills == 0
                    && let Some(deficit) = core_nuke_deficit
                    && pip_spend > 0
                    && spell.target_kind != TargetKind::AllEnemies
                    && total_expected < 280.0
                {
                    score -= 160.0 + f64::from(pip_spend) * 45.0;
                    if deficit <= 2 {
                        score -= 70.0;
                    }
                    let wastes_power_pip = me.power_pips > 0
                        && (spell.school != me.school
                            || (pip_spend % 2 == 1 && me.white_pips == 0));
                    if wastes_power_pip {
                        if !penalties.contains(&StkPenalty::BreaksPowerPipTempo) {
                            penalties.push(StkPenalty::BreaksPowerPipTempo);
                        }
                        score -= 90.0;
                    }
                }
                // Slight bonus so any positive damage cast beats bare Pass when safe
                if total_expected > 0.0
                    && !penalties.contains(&StkPenalty::BreaksHighMultiplierTrap)
                {
                    score += 40.0;
                }
            }

            EffectAtom::AddPrism { from, to } => {
                for enemy in &affected_enemies {
                    let already_prismed = enemy
                        .wards
                        .iter()
                        .any(|w| w.kind == HangingEffectKind::Prism && w.school == *from);
                    if already_prismed {
                        score -= 220.0;
                        continue;
                    }
                    let res_from = enemy.gear.resist_pct.get(from).copied().unwrap_or(0);
                    let res_to = enemy.gear.resist_pct.get(to).copied().unwrap_or(0);
                    let has_from_shield = enemy.wards.iter().any(|w| {
                        w.kind == HangingEffectKind::Shield
                            && w.school == *from
                            && w.value_bp <= -5_000
                    });
                    let team_uses_from = living_allies.iter().any(|a| a.school == *from)
                        || view.observer_hand.iter().any(|&id| {
                            spells
                                .get(id)
                                .is_some_and(|s| is_damage_spell(s) && s.school == *from)
                        });
                    let res_threshold = if is_high_diff { 30 } else { 35 };
                    let helps_human = human_view.is_some_and(|h| h.school == *from);
                    if team_uses_from
                        && (res_from >= res_threshold
                            || res_from - res_to >= res_threshold
                            || has_from_shield)
                    {
                        score += 680.0 + f64::from((res_from - res_to).max(0)) * 6.0;
                        if is_high_diff {
                            score += 180.0;
                        }
                        if helps_human {
                            score += 220.0;
                        }
                        if has_from_shield {
                            score += 180.0;
                        }
                    } else {
                        score -= 120.0;
                    }
                }
            }

            EffectAtom::AddCharm {
                school,
                value_bp,
                kind,
                target_self,
            } => {
                if *value_bp > 0 {
                    let charm_targets: Vec<&PublicCombatant> = if *target_self {
                        vec![me]
                    } else {
                        affected_allies.clone()
                    };
                    for ally in charm_targets {
                        let key = DedupKey {
                            spell_id,
                            source_kind,
                            value_bp: *value_bp,
                        };
                        let duplicate = ally.charms.iter().any(|c| {
                            c.school == *school
                                && DedupKey {
                                    spell_id: c.spell_id,
                                    source_kind: c.source_kind,
                                    value_bp: c.value_bp,
                                } == key
                        });
                        if duplicate {
                            if positive_damage_charm_count <= 1 {
                                score -= 180.0;
                            }
                            continue;
                        }
                        match kind {
                            CharmKind::DamageMod => {
                                let matches_ally = *school == School::Universal
                                    || *school == ally.school
                                    || (ally.seat == me.seat
                                        && view.observer_hand.iter().any(|&id| {
                                            spells.get(id).is_some_and(|s| {
                                                is_damage_spell(s) && s.school == *school
                                            })
                                        }));
                                if !matches_ally {
                                    if positive_damage_charm_count <= 1 {
                                        score -= 60.0;
                                    }
                                    continue;
                                }
                                matched_any_damage_charm = true;
                                let existing_blades = ally
                                    .charms
                                    .iter()
                                    .filter(|c| {
                                        c.kind == HangingEffectKind::Charm
                                            && c.value_bp > 0
                                            && (c.school == ally.school
                                                || c.school == School::Universal)
                                    })
                                    .count();
                                if existing_blades >= 3 {
                                    score -= 220.0;
                                    continue;
                                }
                                let is_hitter = Some(ally.seat) == hitter_seat;
                                let is_human = Some(ally.seat) == ctx.human_ally;
                                let mut blade_val = f64::from(*value_bp) / 100.0 * 5.2;
                                // Companion buffing human carry gets top support priority!
                                if is_human {
                                    blade_val += 420.0;
                                    if spell.target_kind == TargetKind::SingleAlly {
                                        blade_val += 50.0;
                                    }
                                } else if ally.seat != me.seat && is_hitter {
                                    // Support buffing Hitter in team battle gets huge coordination bonus!
                                    blade_val += 300.0;
                                }
                                // 0-pip blade while saving pips for a bigger hit is classic Wizard101 tempo!
                                if pip_spend == 0 && has_unaffordable_nuke_in_hand {
                                    blade_val += 170.0;
                                }
                                if is_high_diff && pip_spend == 0 && core_nuke_deficit.is_some() {
                                    blade_val += 110.0;
                                }
                                // If an enemy has a high-value Feint and we're building lethal, buffing is great!
                                if living_enemies.iter().any(|e| {
                                    e.wards.iter().any(|w| {
                                        w.kind == HangingEffectKind::Trap && w.value_bp >= 4_500
                                    })
                                }) && (ally.seat == me.seat || is_human)
                                {
                                    blade_val += 120.0;
                                }
                                if matches!(config.team_role, TeamRole::Buffer)
                                    && (is_hitter || is_human)
                                {
                                    blade_val += 150.0;
                                }
                                score += blade_val;
                            }
                            CharmKind::AccuracyMod => {
                                score += if pip_spend == 0 { 95.0 } else { 40.0 };
                            }
                            CharmKind::OutgoingHealMod => {
                                let injured = living_allies.iter().any(|a| {
                                    u32::from(a.hp) * 100 / u32::from(a.max_hp.max(1)) < 65
                                });
                                score += if injured { 140.0 } else { -60.0 };
                            }
                        }
                    }
                } else {
                    // Negative charm on enemy (Weakness, Plague, Smoke Screen, Black Mantle)
                    for enemy in &affected_enemies {
                        let pressure = enemy_burst_pressure(enemy);
                        let mut debuff_val = 75.0 + pressure * 18.0;
                        if matches!(config.team_role, TeamRole::Disruptor) {
                            debuff_val += 120.0;
                        }
                        if hp_pct < 55 {
                            debuff_val += 90.0;
                        }
                        score += debuff_val;
                    }
                }
            }

            EffectAtom::AddWard {
                school,
                value_bp,
                kind,
                target_self,
            } => match kind {
                WardKind::Trap => {
                    if *target_self {
                        // Self-trap backlash from Feint: minor caution when low HP
                        if hp_pct < 30 {
                            score -= 140.0;
                        }
                        continue;
                    }
                    for enemy in &affected_enemies {
                        let key = DedupKey {
                            spell_id,
                            source_kind,
                            value_bp: *value_bp,
                        };
                        let duplicate = enemy.wards.iter().any(|w| {
                            w.kind == HangingEffectKind::Trap
                                && w.school == *school
                                && DedupKey {
                                    spell_id: w.spell_id,
                                    source_kind: w.source_kind,
                                    value_bp: w.value_bp,
                                } == key
                        });
                        if duplicate {
                            if offensive_trap_count <= 1 {
                                score -= 180.0;
                            }
                            continue;
                        }
                        let matches_team = *school == School::Universal
                            || living_allies.iter().any(|a| a.school == *school);
                        if !matches_team {
                            if offensive_trap_count <= 1 {
                                score -= 80.0;
                            }
                            continue;
                        }
                        matched_any_trap = true;
                        let mut trap_val = f64::from(*value_bp) / 100.0 * 4.8;
                        let is_boss = Some(enemy.seat) == primary_boss;
                        if *value_bp >= 7_000 {
                            // Feint is premier setup on high-HP / boss targets!
                            if enemy.hp >= 250 {
                                trap_val += 120.0;
                            }
                            if matches!(config.team_role, TeamRole::Buffer | TeamRole::Disruptor) {
                                trap_val += 160.0;
                            }
                            if ctx.human_ally.is_some() && enemy.hp >= 200 {
                                trap_val += if is_boss { 460.0 } else { 220.0 };
                            }
                        } else if let Some(human) = human_view
                            && (*school == human.school || *school == School::Universal)
                        {
                            trap_val += if is_boss { 260.0 } else { 140.0 };
                        }
                        if has_unaffordable_nuke_in_hand {
                            trap_val += 90.0;
                        }
                        score += trap_val;
                    }
                }
                WardKind::Shield => {
                    let shield_targets: Vec<&PublicCombatant> = if *target_self {
                        vec![me]
                    } else {
                        affected_allies.clone()
                    };
                    for ally in shield_targets {
                        let key = DedupKey {
                            spell_id,
                            source_kind,
                            value_bp: *value_bp,
                        };
                        let duplicate = ally.wards.iter().any(|w| {
                            w.kind == HangingEffectKind::Shield
                                && w.school == *school
                                && DedupKey {
                                    spell_id: w.spell_id,
                                    source_kind: w.source_kind,
                                    value_bp: w.value_bp,
                                } == key
                        });
                        if duplicate {
                            if shield_count <= 1 {
                                score -= 160.0;
                            }
                            continue;
                        }
                        let matches_enemy = *school == School::Universal
                            || living_enemies.iter().any(|e| e.school == *school);
                        if !matches_enemy {
                            if shield_count <= 1 {
                                score -= 100.0;
                            }
                            continue;
                        }
                        matched_any_shield = true;
                        let ally_hp_pct = u32::from(ally.hp) * 100 / u32::from(ally.max_hp.max(1));
                        let mut shield_val = 55.0 + max_enemy_pressure * 16.0;
                        if ally_hp_pct < 55 {
                            shield_val += 180.0;
                        }
                        if Some(ally.seat) == ctx.human_ally {
                            shield_val += 240.0;
                            if ally_hp_pct < 65 || max_enemy_pressure >= 6.0 {
                                shield_val += 140.0;
                            }
                        }
                        if matches!(config.team_role, TeamRole::Healer | TeamRole::Buffer) {
                            shield_val += 80.0;
                        }
                        score += shield_val;
                    }
                }
                WardKind::IncomingHealMod => {
                    // Infection on enemy Life / healer
                    for enemy in &affected_enemies {
                        let heal_threat = enemy.school == School::Life || enemy.hp < enemy.max_hp;
                        score += if heal_threat { 130.0 } else { 20.0 };
                    }
                }
            },

            EffectAtom::Heal { min, max } => {
                let raw = (f64::from(*min) + f64::from(*max)) * 0.5;
                let base_heal = if spell.pip_cost == PipCost::AllPips {
                    raw * f64::from(pip_spend)
                } else {
                    raw
                };
                let companion_triage = if ctx.human_ally.is_some() && !has_self_damage {
                    lowest_ally.filter(|(_, pct)| *pct < 55)
                } else {
                    None
                };
                let mut total_heal_value = 0.0;
                for ally in &affected_allies {
                    let missing = ally.max_hp.saturating_sub(ally.hp);
                    let ally_hp_pct = u32::from(ally.hp) * 100 / u32::from(ally.max_hp.max(1));
                    if missing == 0 || ally_hp_pct >= 90 {
                        continue;
                    }
                    let effective = base_heal.min(f64::from(missing));
                    if let Some((urgent_seat, urgent_hp_pct)) = companion_triage {
                        if ally.seat == urgent_seat {
                            let urgency = f64::from(55u32.saturating_sub(urgent_hp_pct));
                            let human_bonus = if Some(ally.seat) == ctx.human_ally {
                                180.0
                            } else {
                                0.0
                            };
                            let threat_bonus = (max_enemy_pressure * 12.0).min(160.0);
                            total_heal_value += 1_150.0
                                + urgency * 20.0
                                + human_bonus
                                + threat_bonus
                                + effective * 1.1;
                        } else if spell.target_kind == TargetKind::SingleAlly {
                            total_heal_value += effective * 0.15;
                        } else if ally_hp_pct < 70 {
                            total_heal_value += 110.0 + effective * 0.45;
                        }
                    } else if ally_hp_pct < 45 {
                        let role_bonus = if matches!(config.team_role, TeamRole::Healer) {
                            200.0
                        } else {
                            0.0
                        };
                        total_heal_value += 560.0 + effective * 1.25 + role_bonus;
                    } else if ally_hp_pct < 70 {
                        let role_bonus = if matches!(config.team_role, TeamRole::Healer) {
                            180.0
                        } else {
                            0.0
                        };
                        total_heal_value += 110.0 + effective * 0.45 + role_bonus;
                    } else {
                        total_heal_value += effective * 0.15;
                    }
                }
                if total_heal_value <= 0.0 {
                    score -= 320.0;
                } else {
                    score += total_heal_value * acc_factor;
                }
            }

            EffectAtom::Hot {
                initial,
                tick_total,
                ..
            } => {
                let total_heal = f64::from(*initial) + f64::from(*tick_total);
                let companion_triage = if ctx.human_ally.is_some() && !has_self_damage {
                    lowest_ally.filter(|(_, pct)| *pct < 55)
                } else {
                    None
                };
                let mut val = 0.0;
                for ally in &affected_allies {
                    let ally_hp_pct = u32::from(ally.hp) * 100 / u32::from(ally.max_hp.max(1));
                    let missing = ally.max_hp.saturating_sub(ally.hp);
                    if missing == 0 || ally_hp_pct >= 90 {
                        continue;
                    }
                    let effective = total_heal.min(f64::from(missing));
                    if let Some((urgent_seat, urgent_hp_pct)) = companion_triage {
                        if ally.seat == urgent_seat {
                            let urgency = f64::from(55u32.saturating_sub(urgent_hp_pct));
                            let human_bonus = if Some(ally.seat) == ctx.human_ally {
                                180.0
                            } else {
                                0.0
                            };
                            let threat_bonus = (max_enemy_pressure * 12.0).min(160.0);
                            val +=
                                1_100.0 + urgency * 20.0 + human_bonus + threat_bonus + effective;
                        } else if spell.target_kind == TargetKind::SingleAlly {
                            val += effective * 0.15;
                        } else if ally_hp_pct < 75 {
                            val += 120.0 + effective * 0.4;
                        }
                    } else if ally_hp_pct < 45 {
                        val += 460.0 + effective;
                    } else if ally_hp_pct < 75 {
                        val += 120.0 + effective * 0.4;
                    }
                }
                score += if val > 0.0 { val * acc_factor } else { -260.0 };
            }

            EffectAtom::SelfDamage { amount, .. } => {
                if me.hp <= amount.saturating_add(100) {
                    score -= 1_200.0;
                } else {
                    score -= f64::from(*amount) * 0.5;
                }
            }

            EffectAtom::AddAbsorb { amount } => {
                let abs = if spell.pip_cost == PipCost::AllPips {
                    f64::from(*amount) * f64::from(pip_spend)
                } else {
                    f64::from(*amount)
                };
                for ally in &affected_allies {
                    let ally_hp_pct = u32::from(ally.hp) * 100 / u32::from(ally.max_hp.max(1));
                    let mut absorb_val = if ally_hp_pct < 60 {
                        abs * 0.65 + 120.0 + max_enemy_pressure * 10.0
                    } else {
                        abs * 0.25 + max_enemy_pressure * 6.0
                    };
                    if Some(ally.seat) == ctx.human_ally && ally_hp_pct < 70 {
                        absorb_val += 160.0;
                    }
                    score += absorb_val;
                }
            }

            EffectAtom::AddDispel { school } => {
                for enemy in &affected_enemies {
                    let matches = *school == School::Universal || *school == enemy.school;
                    let pressure = enemy_burst_pressure(enemy);
                    score += if matches && pressure >= 3.0 {
                        150.0 + pressure * 18.0
                    } else {
                        -120.0
                    };
                }
            }

            EffectAtom::ApplyStun { .. } => {
                for enemy in &affected_enemies {
                    let has_block = enemy
                        .wards
                        .iter()
                        .any(|w| w.kind == HangingEffectKind::StunBlock && w.charges > 0);
                    if enemy.stun_rounds == 0 && !has_block {
                        let pressure = enemy_burst_pressure(enemy);
                        score += 75.0 + pressure * 14.0;
                    }
                }
            }

            EffectAtom::AddStunBlock { .. } => {
                for ally in &affected_allies {
                    let already = ally
                        .wards
                        .iter()
                        .any(|w| w.kind == HangingEffectKind::StunBlock && w.charges > 0);
                    let stun_threat = living_enemies.iter().any(|e| {
                        matches!(e.school, School::Ice | School::Storm | School::Myth)
                            && (e.white_pips + e.power_pips) >= 3
                    });
                    score += if !already && stun_threat {
                        130.0
                    } else {
                        -80.0
                    };
                }
            }

            EffectAtom::SetGlobal {
                school,
                kind,
                value_bp,
            } => {
                let already_active = view.globals.last().is_some_and(|g| {
                    g.school == *school && g.kind == *kind && g.value_bp == *value_bp
                });
                if already_active {
                    score -= 240.0;
                } else {
                    match kind {
                        GlobalKind::DamageMod => {
                            let helps_team = *school == School::Universal
                                || living_allies.iter().any(|a| a.school == *school);
                            score += if helps_team { 170.0 } else { -120.0 };
                        }
                        GlobalKind::HealMod => {
                            if *value_bp > 0 {
                                score += if hp_pct < 65 { 170.0 } else { -40.0 };
                            } else {
                                let enemy_healer =
                                    living_enemies.iter().any(|e| e.school == School::Life);
                                score += if enemy_healer { 160.0 } else { -80.0 };
                            }
                        }
                        GlobalKind::PowerPipChanceMod => {
                            score += 90.0;
                        }
                    }
                }
            }

            EffectAtom::CleanseCharms { positive, .. } => {
                if *positive {
                    // Disarm enemy blades
                    for enemy in &affected_enemies {
                        let blades = enemy
                            .charms
                            .iter()
                            .filter(|c| c.kind == HangingEffectKind::Charm && c.value_bp > 0)
                            .count();
                        score += if blades > 0 { 190.0 } else { -180.0 };
                    }
                } else {
                    // Cleanse negative charms on ally
                    for ally in &affected_allies {
                        let debuffs = ally
                            .charms
                            .iter()
                            .filter(|c| c.value_bp < 0 || c.kind == HangingEffectKind::Dispel)
                            .count();
                        score += if debuffs > 0 { 240.0 } else { -180.0 };
                    }
                }
            }

            EffectAtom::RemoveWards { positive, .. } => {
                if *positive {
                    // Pierce / Shatter enemy shields
                    for enemy in &affected_enemies {
                        let shields = enemy
                            .wards
                            .iter()
                            .filter(|w| {
                                matches!(
                                    w.kind,
                                    HangingEffectKind::Shield | HangingEffectKind::Absorb
                                )
                            })
                            .count();
                        score += if shields > 0 { 230.0 } else { -180.0 };
                    }
                } else {
                    // Cleanse traps on ally
                    for ally in &affected_allies {
                        let traps = ally
                            .wards
                            .iter()
                            .filter(|w| {
                                matches!(w.kind, HangingEffectKind::Trap | HangingEffectKind::Prism)
                                    || (w.kind == HangingEffectKind::HealModifier && w.value_bp < 0)
                            })
                            .count();
                        score += if traps > 0 { 210.0 } else { -180.0 };
                    }
                }
            }

            EffectAtom::SummonMinion { .. } => {
                score += if living_allies.len() < 4 {
                    160.0
                } else {
                    -300.0
                };
            }
            EffectAtom::DismissOwnMinion => {
                score -= 200.0;
            }
            EffectAtom::Reshuffle => {
                if view.observer_draw_counts.is_empty() && view.observer_hand.len() <= 2 {
                    score += 380.0;
                } else {
                    penalties.push(StkPenalty::DiscardsReshuffleTooEarly);
                    score -= 300.0;
                }
            }
            EffectAtom::TransferPips { white_pips } => {
                if *white_pips == 0 {
                    score -= 200.0;
                } else {
                    for ally in &affected_allies {
                        if ally.seat != me.seat && ally.white_pips + ally.power_pips <= 5 {
                            score += 210.0;
                        } else {
                            score -= 120.0;
                        }
                    }
                }
            }
            EffectAtom::GainPipsSelf { white_pips } => {
                if *white_pips == 0 {
                    score -= 220.0;
                } else if me.white_pips + me.power_pips <= 4 {
                    score += 240.0;
                } else {
                    score -= 140.0;
                }
            }
        }
    }

    if positive_damage_charm_count > 1 && !matched_any_damage_charm {
        score -= 80.0;
    }
    if offensive_trap_count > 1 && !matched_any_trap {
        score -= 80.0;
    }
    if shield_count > 1 && !matched_any_shield {
        score -= 100.0;
    }

    CandidateEval {
        score,
        penalties,
        is_lethal,
    }
}

fn evaluate_world_rollout(
    view: &BotView,
    spells: &SpellCatalog,
    world: &HiddenWorld,
    candidate: &ScoredCandidate,
    config: SearchConfig,
) -> f64 {
    let plan = &candidate.plan;
    let tactical_score = candidate.score;
    if candidate.is_lethal {
        return 0.98;
    }
    if candidate
        .penalties
        .contains(&StkPenalty::BreaksHighMultiplierTrap)
    {
        return 0.05;
    }
    let ally_hp: f64 = view
        .combatants
        .iter()
        .filter(|c| c.seat.team == view.observer.team && c.hp > 0)
        .map(|c| f64::from(c.hp))
        .sum();
    let enemy_hp: f64 = world
        .opponents
        .iter()
        .filter(|c| c.hp > 0)
        .map(|c| f64::from(c.hp))
        .sum();
    let hp_ratio = ally_hp / (ally_hp + enemy_hp).max(1.0);

    // Estimate worst-case incoming lethal pressure from sampled opponent hands and pip pools.
    let mut incoming_threat = 0.0;
    if matches!(
        config.difficulty,
        AiDifficulty::Adept | AiDifficulty::Grandmaster
    ) {
        for opp in &world.opponents {
            if opp.hp == 0 || opp.is_low_threat_empty_hand() {
                continue;
            }
            let opp_pool = PipPool {
                white: opp.white_pips,
                power: opp.power_pips,
            };
            let max_hit = opp
                .hidden_hand
                .iter()
                .filter_map(|&id| spells.get(id))
                .filter(|s| match s.pip_cost {
                    PipCost::Fixed(0) => true,
                    PipCost::Fixed(c) => effective_pips(opp_pool, s.school == opp.school) >= c,
                    PipCost::AllPips => effective_pips(opp_pool, true) > 0,
                })
                .map(|s| estimate_damage_range(view, opp.seat, s.id, view.observer, spells).max_dmg)
                .max()
                .unwrap_or(0);
            let opp_eff_pips = opp.power_pips * 2 + opp.white_pips;
            let hand_pressure = match opp.hidden_hand.len() {
                0 => 0.0,
                1..=2 => 0.75,
                3..=4 => 0.95,
                _ if opp_eff_pips >= 4 => 1.15,
                _ => 1.0,
            };
            incoming_threat += f64::from(max_hit) * hand_pressure;
        }
    }

    let action_bonus = (tactical_score / 1_200.0).clamp(-0.35, 0.42);
    let survival_adjust = if let Some(me) = view.combatants.iter().find(|c| c.seat == view.observer)
        && incoming_threat >= f64::from(me.hp)
    {
        if matches!(plan.action, CastOrPass::Pass) {
            -0.25
        } else if is_defensive_or_heal_plan(view, plan, spells) {
            0.12
        } else {
            0.0
        }
    } else {
        0.0
    };

    (hp_ratio * 0.55 + 0.20 + action_bonus + survival_adjust).clamp(0.05, 0.96)
}

fn enemy_burst_pressure(enemy: &PublicCombatant) -> f64 {
    let eff_pips = f64::from(enemy.power_pips * 2 + enemy.white_pips);
    let hand = enemy.hand_count.min(MAX_HAND_SIZE);
    if hand == 0 {
        return 0.5;
    }
    let hand_f = hand as f64;
    if hand >= 5 && eff_pips >= 4.0 {
        eff_pips * 1.25 + hand_f * 0.6
    } else {
        eff_pips * (0.55 + 0.10 * hand_f)
    }
}

fn near_core_nuke_deficit(
    view: &BotView,
    me: &PublicCombatant,
    spells: &SpellCatalog,
    enemy_count: usize,
) -> Option<u8> {
    let pips = PipPool {
        white: me.white_pips,
        power: me.power_pips,
    };
    view.observer_hand
        .iter()
        .filter_map(|&id| spells.get(id))
        .filter_map(|s| {
            if !is_damage_spell(s) {
                return None;
            }
            let PipCost::Fixed(cost) = s.pip_cost else {
                return None;
            };
            let eff = effective_pips(pips, s.school == me.school);
            if eff >= cost {
                return None;
            }
            let deficit = cost - eff;
            if deficit > 3 {
                return None;
            }
            let max_dmg: u16 = s.effects.iter().map(base_max_damage).sum();
            let is_core_aoe = s.target_kind == TargetKind::AllEnemies
                && ((enemy_count >= 2 && max_dmg >= 220) || max_dmg >= 400);
            let is_heavy_nuke = cost >= 4 && max_dmg >= 380;
            (is_core_aoe || is_heavy_nuke).then_some(deficit)
        })
        .min()
}

fn trap_triggered_by_effect(
    trap_school: School,
    effect: &EffectAtom,
    final_school: School,
) -> bool {
    if trap_school == School::Universal || trap_school == final_school {
        return true;
    }
    match effect {
        EffectAtom::Damage { school, .. }
        | EffectAtom::Drain { school, .. }
        | EffectAtom::Dot { school, .. } => *school == trap_school,
        EffectAtom::MultiHit { hits } => hits.iter().any(|(s, _, _)| *s == trap_school),
        EffectAtom::RandomSchoolDamage { schools, .. } => schools.contains(&trap_school),
        _ => false,
    }
}

fn is_defensive_or_heal_plan(view: &BotView, plan: &RoundPlan, spells: &SpellCatalog) -> bool {
    let CastOrPass::Cast { hand_index, .. } = plan.action else {
        return false;
    };
    let Some(&spell_id) = view.observer_hand.get(hand_index) else {
        return false;
    };
    let Some(spell) = spells.get(spell_id) else {
        return false;
    };
    spell.effects.iter().any(|effect| {
        matches!(
            effect,
            EffectAtom::Heal { .. }
                | EffectAtom::Hot { .. }
                | EffectAtom::AddAbsorb { .. }
                | EffectAtom::ApplyStun { .. }
                | EffectAtom::AddDispel { .. }
                | EffectAtom::AddWard {
                    kind: WardKind::Shield,
                    ..
                }
        ) || matches!(effect, EffectAtom::AddCharm { value_bp, .. } if *value_bp < 0)
    })
}

fn holds_affordable_prism_for(
    view: &BotView,
    me: &PublicCombatant,
    attack_school: School,
    spells: &SpellCatalog,
) -> bool {
    let pips = PipPool {
        white: me.white_pips,
        power: me.power_pips,
    };
    view.observer_hand.iter().any(|&id| {
        spells.get(id).is_some_and(|s| {
            let affordable = match s.pip_cost {
                PipCost::Fixed(0) => true,
                PipCost::Fixed(c) => effective_pips(pips, s.school == me.school) >= c,
                PipCost::AllPips => can_cast_x(pips),
            };
            affordable
                && s.effects.iter().any(
                    |e| matches!(e, EffectAtom::AddPrism { from, .. } if *from == attack_school),
                )
        })
    })
}

fn has_bigger_unaffordable_hit(
    view: &BotView,
    me: &PublicCombatant,
    spells: &SpellCatalog,
) -> bool {
    let pips = PipPool {
        white: me.white_pips,
        power: me.power_pips,
    };
    view.observer_hand.iter().any(|&id| {
        spells.get(id).is_some_and(|s| {
            is_damage_spell(s)
                && match s.pip_cost {
                    PipCost::Fixed(cost) => {
                        cost >= 3 && effective_pips(pips, s.school == me.school) < cost
                    }
                    PipCost::AllPips => false,
                }
        })
    })
}

fn is_damage_spell(spell: &SpellDef) -> bool {
    spell.effects.iter().any(|e| {
        matches!(
            e,
            EffectAtom::Damage { .. }
                | EffectAtom::Drain { .. }
                | EffectAtom::Dot { .. }
                | EffectAtom::MultiHit { .. }
                | EffectAtom::RandomSchoolDamage { .. }
        )
    })
}

fn base_max_damage(effect: &EffectAtom) -> u16 {
    match effect {
        EffectAtom::Damage { max, .. }
        | EffectAtom::Drain { max, .. }
        | EffectAtom::RandomSchoolDamage { max, .. } => *max,
        EffectAtom::Dot {
            initial_max,
            tick_total,
            ..
        } => initial_max.saturating_add(*tick_total),
        EffectAtom::MultiHit { hits } => hits.iter().map(|(_, _, hi)| *hi).sum(),
        _ => 0,
    }
}

fn score_to_wp_bp(view: &BotView, score: f64, is_lethal: bool) -> u16 {
    if is_lethal {
        return 9_800;
    }
    let ally_hp: u32 = view
        .combatants
        .iter()
        .filter(|c| c.seat.team == view.observer.team)
        .map(|c| u32::from(c.hp))
        .sum();
    let enemy_hp: u32 = view
        .combatants
        .iter()
        .filter(|c| c.seat.team != view.observer.team)
        .map(|c| u32::from(c.hp))
        .sum();
    let base = if ally_hp + enemy_hp == 0 {
        5_000.0
    } else {
        (f64::from(ally_hp) / f64::from(ally_hp + enemy_hp)) * 10_000.0
    };
    (base + score.clamp(-1_500.0, 2_500.0)).clamp(500.0, 9_500.0) as u16
}

fn format_action_token(action: &CastOrPass) -> String {
    match action {
        CastOrPass::Pass => "pass".into(),
        CastOrPass::Cast { hand_index, target } => {
            let tgt = match target {
                TargetChoice::AllEnemies => "all_enemies".into(),
                TargetChoice::AllAllies => "all_allies".into(),
                TargetChoice::SelfSeat => "self".into(),
                TargetChoice::Global => "global".into(),
                TargetChoice::OwnMinion => "own_minion".into(),
                TargetChoice::Seat(seat) => format!(
                    "{}{}",
                    if seat.team == TeamSide::Player {
                        'A'
                    } else {
                        'B'
                    },
                    seat.slot
                ),
            };
            format!("cast:{hand_index}:{tgt}")
        }
    }
}

fn mix_u64(mut x: u64) -> u64 {
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51afd7ed558ccd);
    x ^= x >> 33;
    x = x.wrapping_mul(0xc4ceb9fe1a85ec53);
    x ^ (x >> 33)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use wdt_model::SpellSourceKind;

    #[test]
    fn high_resist_target_is_flagged_for_prism_setup() {
        let mut view = test_view();
        view.combatants[1].gear.resist_pct.insert(School::Fire, 45);
        let result = evaluate_stk(
            &view,
            &SpellCatalog::embedded(),
            view.observer,
            view.combatants[1].seat,
        );
        assert!(
            result
                .penalties
                .contains(&StkPenalty::IgnoresSchoolResistance)
        );
    }

    #[test]
    fn low_damage_first_hit_preserves_feint() {
        let mut view = test_view();
        view.combatants[1].wards.push(wdt_core::HangingEffect {
            spell_id: SpellId(99),
            source_kind: SpellSourceKind::TreasureCard,
            school: School::Universal,
            value_bp: 7_500,
            kind: HangingEffectKind::Trap,
            remaining: None,
            prism_to: None,
            charges: 0,
        });
        assert!(should_preserve_high_multiplier_trap(
            &view,
            view.combatants[1].seat,
            20
        ));
        assert!(!should_preserve_high_multiplier_trap(
            &view,
            view.combatants[1].seat,
            100
        ));
    }

    #[test]
    fn ai_casts_affordable_damage_spell_instead_of_passing() {
        let spells = SpellCatalog::embedded();
        let mut view = test_view();
        // Spell 34 = Fire Cat (1 pip, Fire, 80-120 dmg)
        view.observer_hand = vec![SpellId(34)];
        view.observer_hand_source = vec![SpellSourceKind::Trained];
        let result = choose_plan(&view, &spells, SearchConfig::default()).unwrap();
        assert_eq!(
            result.plan.action,
            CastOrPass::Cast {
                hand_index: 0,
                target: TargetChoice::Seat(view.combatants[1].seat),
            }
        );
    }

    #[test]
    fn ai_casts_prism_before_hitting_high_resist_enemy() {
        let spells = SpellCatalog::embedded();
        let mut view = test_view();
        view.combatants[1].hp = 400;
        view.combatants[1].max_hp = 400;
        view.combatants[1].gear.resist_pct.insert(School::Fire, 80);
        // Hand: [Fire Cat (34), Fire Prism (152)]
        view.observer_hand = vec![SpellId(34), SpellId(152)];
        view.observer_hand_source = vec![SpellSourceKind::Trained, SpellSourceKind::Trained];
        let config = SearchConfig {
            difficulty: AiDifficulty::Grandmaster,
            ..SearchConfig::default()
        };
        let result = choose_plan(&view, &spells, config).unwrap();
        assert_eq!(
            result.plan.action,
            CastOrPass::Cast {
                hand_index: 1,
                target: TargetChoice::Seat(view.combatants[1].seat),
            }
        );
    }

    #[test]
    fn ai_preserves_enemy_feint_instead_of_wasting_wand_hit() {
        let spells = SpellCatalog::embedded();
        let mut view = test_view();
        view.combatants[0].white_pips = 1;
        view.combatants[0].power_pips = 0;
        view.combatants[1].hp = 500;
        view.combatants[1].max_hp = 500;
        view.combatants[1].wards.push(wdt_core::HangingEffect {
            spell_id: SpellId(118),
            source_kind: SpellSourceKind::Trained,
            school: School::Universal,
            value_bp: 7_000,
            kind: HangingEffectKind::Trap,
            remaining: None,
            prism_to: None,
            charges: 0,
        });
        // Hand: [Wand Hit Fire (260, 0-pip 25 dmg), Fireblade (84, 0-pip +35%), Helephant (22, 6-pip)]
        view.observer_hand = vec![SpellId(260), SpellId(84), SpellId(22)];
        view.observer_hand_source = vec![
            SpellSourceKind::ItemCard,
            SpellSourceKind::Trained,
            SpellSourceKind::Trained,
        ];
        let config = SearchConfig {
            difficulty: AiDifficulty::Grandmaster,
            ..SearchConfig::default()
        };
        let result = choose_plan(&view, &spells, config).unwrap();
        // Must NOT cast wand hit (hand_index 0) and waste Feint; should cast Fireblade (hand_index 1)!
        assert_eq!(
            result.plan.action,
            CastOrPass::Cast {
                hand_index: 1,
                target: TargetChoice::Seat(view.observer),
            }
        );
    }

    #[test]
    fn grandmaster_boss_discards_bricked_uncastable_hand() {
        let spells = SpellCatalog::embedded();
        let boss = SeatId {
            team: TeamSide::Enemy,
            slot: 0,
        };
        let player = SeatId {
            team: TeamSide::Player,
            slot: 0,
        };
        let view = BotView {
            observer: boss,
            round: 2,
            first_team: TeamSide::Player,
            globals: Vec::new(),
            combatants: vec![
                PublicCombatant {
                    seat: player,
                    school: School::Ice,
                    gear: Default::default(),
                    hp: 800,
                    max_hp: 800,
                    white_pips: 1,
                    power_pips: 1,
                    hand_count: 5,
                    stun_rounds: 0,
                    charms: Vec::new(),
                    wards: Vec::new(),
                },
                PublicCombatant {
                    seat: boss,
                    school: School::Fire,
                    gear: Default::default(),
                    hp: 1500,
                    max_hp: 1500,
                    white_pips: 1,
                    power_pips: 0,
                    hand_count: 5,
                    stun_rounds: 0,
                    charms: Vec::new(),
                    wards: Vec::new(),
                },
            ],
            // All unaffordable with 1 pip: duplicate 6-pip nukes + 4-pip Meteor Strike (index 4).
            observer_hand: vec![SpellId(22), SpellId(22), SpellId(4), SpellId(4), SpellId(2)],
            observer_hand_source: vec![SpellSourceKind::Trained; 5],
            observer_sideboard: Vec::new(),
            observer_draw_counts: BTreeMap::new(),
        };
        let config = SearchConfig {
            difficulty: AiDifficulty::Grandmaster,
            ..SearchConfig::default()
        };
        let result = choose_plan(&view, &spells, config).unwrap();
        assert_eq!(result.plan.action, CastOrPass::Pass);
        assert!(!result.plan.discards.is_empty());
        assert!(!result.plan.discards.contains(&4));
    }

    #[test]
    fn grandmaster_boss_saves_pips_for_core_aoe_with_zero_pip_setup() {
        let spells = SpellCatalog::embedded();
        let boss = SeatId {
            team: TeamSide::Enemy,
            slot: 0,
        };
        let view = BotView {
            observer: boss,
            round: 2,
            first_team: TeamSide::Player,
            globals: Vec::new(),
            combatants: vec![
                PublicCombatant {
                    seat: SeatId {
                        team: TeamSide::Player,
                        slot: 0,
                    },
                    school: School::Fire,
                    gear: Default::default(),
                    hp: 700,
                    max_hp: 700,
                    white_pips: 1,
                    power_pips: 1,
                    hand_count: 5,
                    stun_rounds: 0,
                    charms: Vec::new(),
                    wards: Vec::new(),
                },
                PublicCombatant {
                    seat: SeatId {
                        team: TeamSide::Player,
                        slot: 1,
                    },
                    school: School::Life,
                    gear: Default::default(),
                    hp: 700,
                    max_hp: 700,
                    white_pips: 1,
                    power_pips: 1,
                    hand_count: 5,
                    stun_rounds: 0,
                    charms: Vec::new(),
                    wards: Vec::new(),
                },
                PublicCombatant {
                    seat: boss,
                    school: School::Fire,
                    gear: Default::default(),
                    hp: 1600,
                    max_hp: 1600,
                    white_pips: 1,
                    power_pips: 1,
                    hand_count: 3,
                    stun_rounds: 0,
                    charms: Vec::new(),
                    wards: Vec::new(),
                },
            ],
            // 3 Fire pips: Fire Cat (1-pip), Meteor Strike (4-pip AOE, 1 pip away), Fireblade (0-pip).
            observer_hand: vec![SpellId(34), SpellId(2), SpellId(84)],
            observer_hand_source: vec![SpellSourceKind::Trained; 3],
            observer_sideboard: Vec::new(),
            observer_draw_counts: BTreeMap::new(),
        };
        let config = SearchConfig {
            difficulty: AiDifficulty::Grandmaster,
            ..SearchConfig::default()
        };
        let result = choose_plan(&view, &spells, config).unwrap();
        assert_eq!(
            result.plan.action,
            CastOrPass::Cast {
                hand_index: 2,
                target: TargetChoice::Seat(boss),
            }
        );
    }

    #[test]
    fn hand_count_adjusts_enemy_burst_pressure() {
        let empty_hand = PublicCombatant {
            seat: SeatId {
                team: TeamSide::Enemy,
                slot: 0,
            },
            school: School::Storm,
            gear: Default::default(),
            hp: 600,
            max_hp: 600,
            white_pips: 2,
            power_pips: 2,
            hand_count: 0,
            stun_rounds: 0,
            charms: Vec::new(),
            wards: Vec::new(),
        };
        let full_hand = PublicCombatant {
            hand_count: 6,
            ..empty_hand.clone()
        };
        assert!(enemy_burst_pressure(&full_hand) > enemy_burst_pressure(&empty_hand) * 5.0);
    }

    fn test_view() -> BotView {
        BotView {
            observer: SeatId {
                team: TeamSide::Player,
                slot: 0,
            },
            round: 1,
            first_team: TeamSide::Player,
            globals: Vec::new(),
            combatants: vec![
                PublicCombatant {
                    seat: SeatId {
                        team: TeamSide::Player,
                        slot: 0,
                    },
                    school: School::Fire,
                    gear: Default::default(),
                    hp: 100,
                    max_hp: 100,
                    white_pips: 2,
                    power_pips: 1,
                    hand_count: 4,
                    stun_rounds: 0,
                    charms: Vec::new(),
                    wards: Vec::new(),
                },
                PublicCombatant {
                    seat: SeatId {
                        team: TeamSide::Enemy,
                        slot: 0,
                    },
                    school: School::Ice,
                    gear: Default::default(),
                    hp: 100,
                    max_hp: 100,
                    white_pips: 1,
                    power_pips: 0,
                    hand_count: 2,
                    stun_rounds: 0,
                    charms: Vec::new(),
                    wards: Vec::new(),
                },
            ],
            observer_hand: Vec::new(),
            observer_hand_source: Vec::new(),
            observer_sideboard: Vec::new(),
            observer_draw_counts: BTreeMap::new(),
        }
    }
}
