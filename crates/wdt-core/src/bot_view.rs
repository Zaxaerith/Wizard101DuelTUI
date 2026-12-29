// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;

use crate::lifo::{compute_caster_damage, resolve_dot_tick, resolve_hit, resolve_target_hit};
use crate::pips::{PipPool, effective_pips};
use crate::types::{DamageEstimate, GlobalEffect, HangingEffect, SeatId, TeamSide};
use serde::{Deserialize, Serialize};
use wdt_model::{
    EffectAtom, GearCatalog, GlobalKind, School, SpellCatalog, SpellId, SpellSourceKind,
};

fn default_first_team() -> TeamSide {
    TeamSide::Player
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BotView {
    pub observer: SeatId,
    pub round: u32,
    #[serde(default = "default_first_team")]
    pub first_team: TeamSide,
    #[serde(default)]
    pub globals: Vec<GlobalEffect>,
    pub combatants: Vec<PublicCombatant>,
    /// Observer's own current hand (legal private view of self, never opponent's hand).
    #[serde(default)]
    pub observer_hand: Vec<SpellId>,
    #[serde(default)]
    pub observer_hand_source: Vec<SpellSourceKind>,
    /// Observer's own TC sideboard (sorted composition).
    #[serde(default)]
    pub observer_sideboard: Vec<SpellId>,
    /// Observer's own remaining draw pile composition (sorted counts, never shuffle order).
    #[serde(default)]
    pub observer_draw_counts: BTreeMap<SpellId, u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicCombatant {
    pub seat: SeatId,
    pub school: School,
    pub gear: wdt_model::GearStats,
    pub hp: u16,
    pub max_hp: u16,
    pub white_pips: u8,
    pub power_pips: u8,
    pub hand_count: usize,
    pub stun_rounds: u8,
    pub charms: Vec<HangingEffect>,
    pub wards: Vec<HangingEffect>,
}

pub fn estimate_damage_range(
    view: &BotView,
    caster: SeatId,
    spell_id: SpellId,
    target: SeatId,
    spells: &SpellCatalog,
) -> DamageEstimate {
    let Some(spell) = spells.get(spell_id) else {
        return DamageEstimate {
            min_dmg: 0,
            max_dmg: 0,
            triggered_steps: vec!["unknown_spell".into()],
            final_school: School::Universal,
        };
    };
    let Some(caster_view) = view.combatants.iter().find(|c| c.seat == caster) else {
        return DamageEstimate {
            min_dmg: 0,
            max_dmg: 0,
            triggered_steps: vec!["unknown_caster".into()],
            final_school: spell.school,
        };
    };
    let Some(target_view) = view.combatants.iter().find(|c| c.seat == target) else {
        return DamageEstimate {
            min_dmg: 0,
            max_dmg: 0,
            triggered_steps: vec!["unknown_target".into()],
            final_school: spell.school,
        };
    };

    let active_global = view
        .globals
        .last()
        .and_then(|g| (g.kind == GlobalKind::DamageMod).then_some((g.school, g.kind, g.value_bp)));
    let eff_x = effective_pips(
        PipPool {
            white: caster_view.white_pips,
            power: caster_view.power_pips,
        },
        spell.school == caster_view.school,
    );

    let mut minimum = 0u16;
    let mut maximum = 0u16;
    let mut triggered_steps = vec!["base_rng".into()];
    let mut final_school = spell.school;

    for effect in &spell.effects {
        match effect {
            EffectAtom::Damage {
                school,
                min,
                max,
                per_pip,
            } => {
                let lo_base = per_pip.map_or(*min, |per| per.saturating_mul(u16::from(eff_x)));
                let hi_base = per_pip.map_or(*max, |per| per.saturating_mul(u16::from(eff_x)));
                let low = resolve_hit(
                    crate::lifo::HitInput {
                        base: lo_base,
                        initial_school: *school,
                        caster_gear: &caster_view.gear,
                        target_gear: &target_view.gear,
                        global: active_global,
                        is_drain: false,
                    },
                    &mut caster_view.charms.clone(),
                    &mut target_view.wards.clone(),
                );
                let high = resolve_hit(
                    crate::lifo::HitInput {
                        base: hi_base,
                        initial_school: *school,
                        caster_gear: &caster_view.gear,
                        target_gear: &target_view.gear,
                        global: active_global,
                        is_drain: false,
                    },
                    &mut caster_view.charms.clone(),
                    &mut target_view.wards.clone(),
                );
                minimum = minimum.saturating_add(low.damage);
                maximum = maximum.saturating_add(high.damage);
                final_school = high.final_school;
                push_standard_steps(&mut triggered_steps, active_global.is_some());
            }
            EffectAtom::Drain {
                school, min, max, ..
            } => {
                let low = resolve_hit(
                    crate::lifo::HitInput {
                        base: *min,
                        initial_school: *school,
                        caster_gear: &caster_view.gear,
                        target_gear: &target_view.gear,
                        global: active_global,
                        is_drain: true,
                    },
                    &mut caster_view.charms.clone(),
                    &mut target_view.wards.clone(),
                );
                let high = resolve_hit(
                    crate::lifo::HitInput {
                        base: *max,
                        initial_school: *school,
                        caster_gear: &caster_view.gear,
                        target_gear: &target_view.gear,
                        global: active_global,
                        is_drain: true,
                    },
                    &mut caster_view.charms.clone(),
                    &mut target_view.wards.clone(),
                );
                minimum = minimum.saturating_add(low.damage);
                maximum = maximum.saturating_add(high.damage);
                final_school = high.final_school;
                push_standard_steps(&mut triggered_steps, active_global.is_some());
                triggered_steps.push("drain_bypasses_absorb".into());
            }
            EffectAtom::Dot {
                school,
                initial_min,
                initial_max,
                tick_total,
                rounds,
                per_pip_tick_total,
            } => {
                let tick_base = per_pip_tick_total
                    .map_or(*tick_total, |per| per.saturating_mul(u16::from(eff_x)));
                let rounds_u16 = u16::from((*rounds).max(1));
                let (buffed_ticks, _) = compute_caster_damage(
                    tick_base,
                    *school,
                    &caster_view.gear,
                    &caster_view.charms,
                    active_global,
                );
                let raw_tick = buffed_ticks / rounds_u16;
                if *initial_min > 0 || *initial_max > 0 {
                    let low_init = resolve_hit(
                        crate::lifo::HitInput {
                            base: *initial_min,
                            initial_school: *school,
                            caster_gear: &caster_view.gear,
                            target_gear: &target_view.gear,
                            global: active_global,
                            is_drain: false,
                        },
                        &mut caster_view.charms.clone(),
                        &mut target_view.wards.clone(),
                    );
                    let high_init = resolve_hit(
                        crate::lifo::HitInput {
                            base: *initial_max,
                            initial_school: *school,
                            caster_gear: &caster_view.gear,
                            target_gear: &target_view.gear,
                            global: active_global,
                            is_drain: false,
                        },
                        &mut caster_view.charms.clone(),
                        &mut target_view.wards.clone(),
                    );
                    let tick_after_res = resolve_dot_tick(raw_tick, *school, &target_view.gear);
                    let tick_sum = tick_after_res.saturating_mul(rounds_u16);
                    minimum = minimum
                        .saturating_add(low_init.damage)
                        .saturating_add(tick_sum);
                    maximum = maximum
                        .saturating_add(high_init.damage)
                        .saturating_add(tick_sum);
                    final_school = high_init.final_school;
                } else {
                    let mut wards_copy = target_view.wards.clone();
                    let tick1 = resolve_target_hit(
                        raw_tick,
                        *school,
                        &target_view.gear,
                        &mut wards_copy,
                        false,
                    );
                    let later_tick = resolve_dot_tick(raw_tick, *school, &target_view.gear);
                    let total_dot = tick1
                        .damage
                        .saturating_add(later_tick.saturating_mul(rounds_u16.saturating_sub(1)));
                    minimum = minimum.saturating_add(total_dot);
                    maximum = maximum.saturating_add(total_dot);
                    final_school = tick1.final_school;
                }
                push_standard_steps(&mut triggered_steps, active_global.is_some());
                triggered_steps.push("dot_ticks".into());
            }
            EffectAtom::MultiHit { hits } => {
                // Clone wards ONCE outside the loop so sequential hits consume wards in order.
                // Caster charms apply to all matching hits (SPEC_CORE §4.4 #4).
                let mut low_wards = target_view.wards.clone();
                let mut high_wards = target_view.wards.clone();
                for (school, lo, hi) in hits {
                    let (low_pre, _) = compute_caster_damage(
                        *lo,
                        *school,
                        &caster_view.gear,
                        &caster_view.charms,
                        active_global,
                    );
                    let low = resolve_target_hit(
                        low_pre,
                        *school,
                        &target_view.gear,
                        &mut low_wards,
                        false,
                    );
                    let (high_pre, _) = compute_caster_damage(
                        *hi,
                        *school,
                        &caster_view.gear,
                        &caster_view.charms,
                        active_global,
                    );
                    let high = resolve_target_hit(
                        high_pre,
                        *school,
                        &target_view.gear,
                        &mut high_wards,
                        false,
                    );
                    minimum = minimum.saturating_add(low.damage);
                    maximum = maximum.saturating_add(high.damage);
                    final_school = high.final_school;
                }
                push_standard_steps(&mut triggered_steps, active_global.is_some());
                triggered_steps.push("multi_hit_sequential_wards".into());
            }
            EffectAtom::RandomSchoolDamage { schools, min, max } => {
                if !schools.is_empty() {
                    let mut best_min = u16::MAX;
                    let mut best_max = 0u16;
                    for school in schools {
                        let low = resolve_hit(
                            crate::lifo::HitInput {
                                base: *min,
                                initial_school: *school,
                                caster_gear: &caster_view.gear,
                                target_gear: &target_view.gear,
                                global: active_global,
                                is_drain: false,
                            },
                            &mut caster_view.charms.clone(),
                            &mut target_view.wards.clone(),
                        );
                        let high = resolve_hit(
                            crate::lifo::HitInput {
                                base: *max,
                                initial_school: *school,
                                caster_gear: &caster_view.gear,
                                target_gear: &target_view.gear,
                                global: active_global,
                                is_drain: false,
                            },
                            &mut caster_view.charms.clone(),
                            &mut target_view.wards.clone(),
                        );
                        best_min = best_min.min(low.damage);
                        if high.damage >= best_max {
                            best_max = high.damage;
                            final_school = high.final_school;
                        }
                    }
                    minimum = minimum.saturating_add(best_min);
                    maximum = maximum.saturating_add(best_max);
                    push_standard_steps(&mut triggered_steps, active_global.is_some());
                }
            }
            _ => continue,
        }
    }
    DamageEstimate {
        min_dmg: minimum,
        max_dmg: maximum,
        triggered_steps,
        final_school,
    }
}

fn push_standard_steps(steps: &mut Vec<String>, has_global: bool) {
    steps.extend([
        "gear_percent".into(),
        "gear_flat".into(),
        "charms_lifo".into(),
    ]);
    if has_global {
        steps.push("global_field".into());
    }
    steps.extend(["wards_lifo".into(), "resistance".into()]);
}

pub fn validate_view_against_catalog(_view: &BotView, _gear: &GearCatalog) -> bool {
    true
}
