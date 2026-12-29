// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::bot_view::BotView;
use crate::lifo::{
    DedupKey, add_hanging_effect, compute_caster_damage, resolve_dot_tick, resolve_target_hit,
};
use crate::pips::{PipPool, can_cast_x, effective_pips, spend_all_pips, spend_pips};
use crate::rng::Mulberry32;
use crate::types::{
    ActiveOverTime, CastOrPass, CombatantState, CoreError, DuelPhase, DuelSetup, GlobalEffect,
    HangingEffect, HangingEffectKind, ResolutionEvent, ResolutionStep, ResolutionStepKind,
    RoundTrace, SeatId, TargetChoice, TeamSide,
};
use serde::{Deserialize, Serialize};
use wdt_model::{
    CharmKind, EffectAtom, GearCatalog, GlobalKind, PipCost, School, SpellCatalog, SpellId,
    SpellSourceKind, TargetKind, WardKind,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DuelState {
    pub phase: DuelPhase,
    pub combatants: Vec<CombatantState>,
    pub round: u32,
    pub seed: u32,
    pub first_team: TeamSide,
    pub globals: Vec<GlobalEffect>,
}

struct EffectContext<'a> {
    caster_index: usize,
    target_choice: TargetChoice,
    spell_id: SpellId,
    source_kind: SpellSourceKind,
    effect: EffectAtom,
    effective_x: u8,
    gear: &'a GearCatalog,
    events: &'a mut Vec<ResolutionEvent>,
}

struct CastOutcome {
    spell_id: SpellId,
    resolved_targets: Vec<SeatId>,
    fizzled: bool,
    dispelled: bool,
}

impl DuelState {
    pub fn new(
        setup: DuelSetup,
        spells: &SpellCatalog,
        _gear: &GearCatalog,
    ) -> Result<Self, CoreError> {
        if setup.combatants.is_empty()
            || setup
                .combatants
                .iter()
                .any(|c| c.seat.slot >= 4 || c.white_pips + c.power_pips > 7)
        {
            return Err(CoreError::InvalidSetup);
        }
        let mut seats = setup.combatants.iter().map(|c| c.seat).collect::<Vec<_>>();
        seats.sort_unstable();
        seats.dedup();
        if seats.len() != setup.combatants.len() {
            return Err(CoreError::InvalidSetup);
        }
        let mut combatants = setup.combatants;
        for combatant in &mut combatants {
            if combatant.hand_source.len() != combatant.hand.len() {
                combatant.hand_source = combatant
                    .hand
                    .iter()
                    .map(|id| {
                        spells
                            .get(*id)
                            .map_or(SpellSourceKind::Trained, |spell| spell.source_kind)
                    })
                    .collect();
            }
        }
        Ok(Self {
            phase: DuelPhase::Planning,
            combatants,
            round: 1,
            seed: setup.seed,
            first_team: setup.first_team,
            globals: Vec::new(),
        })
    }

    pub fn discard_hand_card(
        &mut self,
        seat: SeatId,
        hand_idx: usize,
    ) -> Result<ResolutionEvent, CoreError> {
        let combatant = self
            .combatants
            .iter_mut()
            .find(|c| c.seat == seat)
            .ok_or(CoreError::UnknownSeat)?;
        let spell_id = combatant
            .hand
            .get(hand_idx)
            .copied()
            .ok_or(CoreError::InvalidHandIndex)?;
        let source = combatant
            .hand_source
            .get(hand_idx)
            .copied()
            .unwrap_or(SpellSourceKind::Trained);
        combatant.hand.remove(hand_idx);
        if hand_idx < combatant.hand_source.len() {
            combatant.hand_source.remove(hand_idx);
        }
        if source == SpellSourceKind::TreasureCard {
            combatant.spent_tc_pile.push(spell_id);
        } else {
            combatant.discard_pile.push(spell_id);
        }
        Ok(ResolutionEvent::CardDiscarded { seat, spell_id })
    }

    pub fn draw_treasure_card(&mut self, seat: SeatId) -> Result<ResolutionEvent, CoreError> {
        let index = self
            .combatants
            .iter()
            .position(|c| c.seat == seat)
            .ok_or(CoreError::UnknownSeat)?;
        if self.combatants[index].hand.len() >= 7 || self.combatants[index].sideboard.is_empty() {
            return Err(CoreError::InvalidSetup);
        }
        let card_index = self.next_random() as usize % self.combatants[index].sideboard.len();
        let spell_id = self.combatants[index].sideboard.remove(card_index);
        self.combatants[index].hand.push(spell_id);
        self.combatants[index]
            .hand_source
            .push(SpellSourceKind::TreasureCard);
        Ok(ResolutionEvent::TreasureCardDrawn { seat, spell_id })
    }

    pub fn legal_cast_actions(&self, seat: SeatId, spells: &SpellCatalog) -> Vec<CastOrPass> {
        let Some(caster) = self
            .combatants
            .iter()
            .find(|c| c.seat == seat && c.is_alive())
        else {
            return Vec::new();
        };
        if caster.stun_rounds > 0 {
            return vec![CastOrPass::Pass];
        }
        let pips = PipPool {
            white: caster.white_pips,
            power: caster.power_pips,
        };
        let mut actions = vec![CastOrPass::Pass];
        for (hand_index, spell_id) in caster.hand.iter().enumerate() {
            let Some(spell) = spells.get(*spell_id) else {
                continue;
            };
            let enough = match spell.pip_cost {
                PipCost::Fixed(0) => true,
                PipCost::Fixed(cost) => spendable(pips, cost, spell.school == caster.school),
                PipCost::AllPips => can_cast_x(pips),
            };
            if !enough {
                continue;
            }
            if spell
                .effects
                .iter()
                .any(|e| matches!(e, EffectAtom::SummonMinion { .. }))
            {
                let has_own_minion = self.combatants.iter().any(|c| c.minion_owner == Some(seat));
                let team_count = self
                    .combatants
                    .iter()
                    .filter(|c| c.seat.team == seat.team)
                    .count();
                if !has_own_minion && team_count >= 4 {
                    continue;
                }
            }
            for target in legal_targets(self, seat, spell.target_kind) {
                actions.push(CastOrPass::Cast { hand_index, target });
            }
        }
        actions
    }

    pub fn submit_round_plans(
        &mut self,
        plans: Vec<(SeatId, CastOrPass)>,
        spells: &SpellCatalog,
        gear: &GearCatalog,
    ) -> Result<Vec<ResolutionEvent>, CoreError> {
        let trace = self.submit_round_plans_traced(plans, spells, gear)?;
        Ok(trace.events)
    }

    pub fn submit_round_plans_traced(
        &mut self,
        plans: Vec<(SeatId, CastOrPass)>,
        spells: &SpellCatalog,
        gear: &GearCatalog,
    ) -> Result<RoundTrace, CoreError> {
        if self.phase != DuelPhase::Planning {
            return Err(CoreError::InvalidPhase);
        }
        let mut action_by_seat = BTreeMap::new();
        for (seat, action) in plans {
            if action_by_seat.insert(seat, action).is_some() {
                return Err(CoreError::InvalidSetup);
            }
        }
        self.phase = DuelPhase::Resolving;
        // Snapshot seats present at start of round so newly summoned minions act next round.
        let active_seats_at_start: BTreeSet<SeatId> =
            self.combatants.iter().map(|c| c.seat).collect();

        let order = resolution_order(self.first_team);
        let mut steps = Vec::new();
        let mut events = Vec::new();

        // Step 0: RoundStart + start-of-round DoT/HoT ticks in canonical seat order.
        let mut round_start_events = vec![ResolutionEvent::RoundStarted];
        for &seat in &order {
            if !active_seats_at_start.contains(&seat) {
                continue;
            }
            let Some(index) = self.combatants.iter().position(|c| c.seat == seat) else {
                continue;
            };
            if !self.combatants[index].is_alive() {
                continue;
            }
            self.tick_over_time(index, &mut round_start_events);
            if self.outcome().is_some() {
                break;
            }
        }
        events.extend(round_start_events.iter().cloned());
        steps.push(ResolutionStep {
            actor: None,
            kind: ResolutionStepKind::RoundStart,
            events: round_start_events,
            post_step_state: self.clone(),
        });

        // Per-seat sequential resolution steps (first_team 0..3 -> second_team 0..3).
        if self.outcome().is_none() {
            for &seat in &order {
                if !active_seats_at_start.contains(&seat) {
                    continue;
                }
                let Some(index) = self.combatants.iter().position(|c| c.seat == seat) else {
                    continue;
                };
                if !self.combatants[index].is_alive() {
                    continue;
                }
                let mut step_events = Vec::new();
                let kind = if self.combatants[index].stun_rounds > 0 {
                    self.combatants[index].stun_rounds -= 1;
                    step_events.push(ResolutionEvent::StunSkipped { seat });
                    ResolutionStepKind::SeatStunned
                } else {
                    match action_by_seat.remove(&seat).unwrap_or(CastOrPass::Pass) {
                        CastOrPass::Pass => {
                            step_events.push(ResolutionEvent::Passed { seat });
                            ResolutionStepKind::SeatPass
                        }
                        CastOrPass::Cast { hand_index, target } => {
                            let outcome = self.resolve_cast(
                                index,
                                hand_index,
                                target.clone(),
                                spells,
                                gear,
                                &mut step_events,
                            )?;
                            ResolutionStepKind::SeatCast {
                                spell_id: outcome.spell_id,
                                target,
                                resolved_targets: outcome.resolved_targets,
                                fizzled: outcome.fizzled,
                                dispelled: outcome.dispelled,
                            }
                        }
                    }
                };
                events.extend(step_events.iter().cloned());
                steps.push(ResolutionStep {
                    actor: Some(seat),
                    kind,
                    events: step_events,
                    post_step_state: self.clone(),
                });
                if self.outcome().is_some() {
                    break;
                }
            }
        }

        // Final step: RoundEnd (advance round counter, outcome or pip grant + hand refill).
        let mut round_end_events = Vec::new();
        self.round += 1;
        if let Some(outcome) = self.outcome() {
            self.phase = DuelPhase::Finished;
            round_end_events.push(ResolutionEvent::Finished(outcome));
        } else {
            self.begin_round(spells);
            self.phase = DuelPhase::Planning;
        }
        events.extend(round_end_events.iter().cloned());
        steps.push(ResolutionStep {
            actor: None,
            kind: ResolutionStepKind::RoundEnd,
            events: round_end_events,
            post_step_state: self.clone(),
        });

        Ok(RoundTrace { steps, events })
    }

    pub fn bot_view(&self, observer: SeatId) -> BotView {
        let observer_state = self.combatants.iter().find(|c| c.seat == observer);
        let observer_hand = observer_state.map(|c| c.hand.clone()).unwrap_or_default();
        let observer_hand_source = observer_state
            .map(|c| c.hand_source.clone())
            .unwrap_or_default();
        let mut observer_sideboard = observer_state
            .map(|c| c.sideboard.clone())
            .unwrap_or_default();
        observer_sideboard.sort_unstable();
        let mut observer_draw_counts = BTreeMap::new();
        if let Some(c) = observer_state {
            for &spell_id in &c.draw_pile {
                let entry = observer_draw_counts.entry(spell_id).or_insert(0u8);
                *entry = entry.saturating_add(1);
            }
        }
        BotView {
            observer,
            round: self.round,
            first_team: self.first_team,
            globals: self.globals.clone(),
            combatants: self
                .combatants
                .iter()
                .map(|c| crate::bot_view::PublicCombatant {
                    seat: c.seat,
                    school: c.school,
                    gear: c.gear.clone(),
                    hp: c.hp,
                    max_hp: c.max_hp,
                    white_pips: c.white_pips,
                    power_pips: c.power_pips,
                    hand_count: c.hand.len(),
                    stun_rounds: c.stun_rounds,
                    charms: c.charms.clone(),
                    wards: c.wards.clone(),
                })
                .collect(),
            observer_hand,
            observer_hand_source,
            observer_sideboard,
            observer_draw_counts,
        }
    }

    pub fn hand(&self, seat: SeatId) -> Option<&[SpellId]> {
        self.combatants
            .iter()
            .find(|c| c.seat == seat)
            .map(|c| c.hand.as_slice())
    }

    fn active_damage_global(&self) -> Option<(School, GlobalKind, i32)> {
        self.globals.last().and_then(|g| {
            (g.kind == GlobalKind::DamageMod).then_some((g.school, g.kind, g.value_bp))
        })
    }

    fn resolve_cast(
        &mut self,
        caster_index: usize,
        hand_index: usize,
        target_choice: TargetChoice,
        spells: &SpellCatalog,
        gear: &GearCatalog,
        events: &mut Vec<ResolutionEvent>,
    ) -> Result<CastOutcome, CoreError> {
        let caster_seat = self.combatants[caster_index].seat;
        let spell_id = *self.combatants[caster_index]
            .hand
            .get(hand_index)
            .ok_or(CoreError::InvalidHandIndex)?;
        let card_source = self.combatants[caster_index]
            .hand_source
            .get(hand_index)
            .copied();
        let spell = spells
            .get(spell_id)
            .cloned()
            .ok_or(CoreError::InvalidSetup)?;
        let effective_source = card_source.unwrap_or(spell.source_kind);
        let pool = self.pip_pool(caster_index);
        let can_pay = match spell.pip_cost {
            PipCost::Fixed(cost) => {
                effective_pips(pool, spell.school == self.combatants[caster_index].school) >= cost
            }
            PipCost::AllPips => can_cast_x(pool),
        };
        if !can_pay {
            return Err(CoreError::InvalidSetup);
        }

        // Step 6: Dispel check (LIFO)
        if let Some(dispel_index) =
            self.combatants[caster_index]
                .charms
                .iter()
                .rposition(|effect| {
                    effect.kind == HangingEffectKind::Dispel
                        && (effect.school == spell.school || effect.school == School::Universal)
                })
        {
            self.combatants[caster_index].charms.remove(dispel_index);
            self.spend_spell_cost(caster_index, spell.pip_cost, spell.school);
            self.combatants[caster_index].charms.retain(|effect| {
                !(effect.kind == HangingEffectKind::Charm
                    && (effect.school == spell.school || effect.school == School::Universal))
            });
            self.consume_card(caster_index, hand_index, spell_id, effective_source, false);
            events.push(ResolutionEvent::SpellDispelled { seat: caster_seat });
            return Ok(CastOutcome {
                spell_id,
                resolved_targets: Vec::new(),
                fizzled: false,
                dispelled: true,
            });
        }

        // Step 7: Accuracy roll & fizzle check
        let accuracy_bonus = *self.combatants[caster_index]
            .gear
            .accuracy_bonus
            .get(&spell.school)
            .unwrap_or(&0);
        let mut accuracy = i16::from(spell.base_accuracy) + accuracy_bonus;
        let mut used_acc_keys = HashSet::new();
        let mut consumed_accuracy = Vec::new();
        for (index, effect) in self.combatants[caster_index]
            .charms
            .iter()
            .enumerate()
            .rev()
        {
            if effect.kind == HangingEffectKind::Accuracy
                && (effect.school == spell.school || effect.school == School::Universal)
            {
                let key = DedupKey {
                    spell_id: effect.spell_id,
                    source_kind: effect.source_kind,
                    value_bp: effect.value_bp,
                };
                if used_acc_keys.insert(key) {
                    accuracy += (effect.value_bp / 100) as i16;
                    consumed_accuracy.push(index);
                }
            }
        }
        for index in consumed_accuracy {
            self.combatants[caster_index].charms.remove(index);
        }
        let roll = (self.next_random() % 100 + 1) as i16;
        if roll > accuracy.clamp(0, 100) {
            self.return_fizzled_card(caster_index, hand_index, spell_id, effective_source);
            events.push(ResolutionEvent::SpellFizzled { seat: caster_seat });
            return Ok(CastOutcome {
                spell_id,
                resolved_targets: Vec::new(),
                fizzled: true,
                dispelled: false,
            });
        }

        // Step 8: Pay pips & resolve effects
        let mut resolved_targets = Vec::new();
        for idx in self.targets(caster_index, &target_choice) {
            let seat = self.combatants[idx].seat;
            if !resolved_targets.contains(&seat) {
                resolved_targets.push(seat);
            }
        }
        let effective_x = if spell.pip_cost == PipCost::AllPips {
            let pool = self.pip_pool(caster_index);
            let effective =
                effective_pips(pool, spell.school == self.combatants[caster_index].school);
            self.spend_spell_cost(caster_index, spell.pip_cost, spell.school);
            effective
        } else {
            self.spend_spell_cost(caster_index, spell.pip_cost, spell.school);
            0
        };
        let reshuffle = spell
            .effects
            .iter()
            .any(|effect| matches!(effect, EffectAtom::Reshuffle));
        self.consume_card(
            caster_index,
            hand_index,
            spell_id,
            effective_source,
            reshuffle,
        );
        events.push(ResolutionEvent::SpellCast {
            seat: caster_seat,
            spell_id,
        });
        for effect in spell.effects {
            self.resolve_effect(EffectContext {
                caster_index,
                target_choice: target_choice.clone(),
                spell_id,
                source_kind: effective_source,
                effect,
                effective_x,
                gear,
                events,
            });
        }
        if reshuffle && effective_source != SpellSourceKind::TreasureCard {
            self.combatants[caster_index].discard_pile.push(spell_id);
        }
        if resolved_targets.is_empty() {
            for target in events.iter().filter_map(|event| match event {
                ResolutionEvent::Damage { target, .. }
                | ResolutionEvent::Healed { target, .. }
                | ResolutionEvent::EffectAdded { target, .. }
                | ResolutionEvent::EffectRemoved { target, .. } => Some(*target),
                _ => None,
            }) {
                if !resolved_targets.contains(&target) {
                    resolved_targets.push(target);
                }
            }
        }
        Ok(CastOutcome {
            spell_id,
            resolved_targets,
            fizzled: false,
            dispelled: false,
        })
    }

    fn resolve_effect(&mut self, context: EffectContext<'_>) {
        let EffectContext {
            caster_index,
            target_choice,
            spell_id,
            source_kind,
            effect,
            effective_x,
            gear,
            events,
        } = context;
        let caster = self.combatants[caster_index].seat;
        match effect {
            EffectAtom::Damage {
                school,
                min,
                max,
                per_pip,
            } => {
                let amount = if effective_x > 0 {
                    u16::from(effective_x).saturating_mul(per_pip.unwrap_or(max))
                } else {
                    self.roll_u16(min, max)
                };
                let targets = self.targets(caster_index, &target_choice);
                if targets.is_empty() {
                    return;
                }
                self.resolve_shared_charm_hits(
                    caster_index,
                    &targets,
                    school,
                    amount,
                    false,
                    events,
                );
            }
            EffectAtom::Drain {
                school,
                min,
                max,
                drain_pct,
            } => {
                let amount = self.roll_u16(min, max);
                let targets = self.targets(caster_index, &target_choice);
                if targets.is_empty() {
                    return;
                }
                let total = self.resolve_shared_charm_hits(
                    caster_index,
                    &targets,
                    school,
                    amount,
                    true,
                    events,
                );
                self.heal_drain(caster_index, total, drain_pct, events);
            }
            EffectAtom::MultiHit { hits } => {
                let targets = self.targets(caster_index, &target_choice);
                if targets.is_empty() {
                    return;
                }
                let caster_gear = self.combatants[caster_index].gear.clone();
                let charms_snapshot = self.combatants[caster_index].charms.clone();
                let active_global = self.active_damage_global();
                let mut consumed_charms: BTreeSet<usize> = BTreeSet::new();

                for (school, min, max) in hits {
                    let base = self.roll_u16(min, max);
                    let (pre_buffed, matched) = compute_caster_damage(
                        base,
                        school,
                        &caster_gear,
                        &charms_snapshot,
                        active_global,
                    );
                    consumed_charms.extend(matched);
                    for &target_index in &targets {
                        if !self.combatants[target_index].is_alive() {
                            continue;
                        }
                        self.apply_target_stage(
                            caster_index,
                            target_index,
                            school,
                            pre_buffed,
                            false,
                            events,
                        );
                    }
                }
                remove_indices_desc(&mut self.combatants[caster_index].charms, &consumed_charms);
            }
            EffectAtom::RandomSchoolDamage { schools, min, max } => {
                if !schools.is_empty() {
                    let school = schools[self.next_random() as usize % schools.len()];
                    let amount = self.roll_u16(min, max);
                    let targets = self.targets(caster_index, &target_choice);
                    if !targets.is_empty() {
                        self.resolve_shared_charm_hits(
                            caster_index,
                            &targets,
                            school,
                            amount,
                            false,
                            events,
                        );
                    }
                }
            }
            EffectAtom::Heal { min, max } => {
                let amount = if effective_x > 0 {
                    u16::from(effective_x).saturating_mul(max)
                } else {
                    self.roll_u16(min, max)
                };
                for target in self.targets(caster_index, &target_choice) {
                    self.heal(caster_index, target, amount, events);
                }
            }
            EffectAtom::Hot {
                initial,
                tick_total,
                rounds,
            } => {
                for target in self.targets(caster_index, &target_choice) {
                    if initial > 0 {
                        self.heal(caster_index, target, initial, events);
                    }
                    let school = self.combatants[caster_index].school;
                    self.combatants[target].over_time.push(ActiveOverTime {
                        source: caster,
                        applied_round: self.round,
                        school,
                        remaining_rounds: rounds,
                        amount_per_tick: tick_total / u16::from(rounds.max(1)),
                        is_heal: true,
                        initial_pending: false,
                        drain_pct: 0,
                    });
                }
            }
            EffectAtom::Dot {
                school,
                initial_min,
                initial_max,
                tick_total,
                rounds,
                per_pip_tick_total,
            } => {
                let targets = self.targets(caster_index, &target_choice);
                if targets.is_empty() {
                    return;
                }
                let caster_gear = self.combatants[caster_index].gear.clone();
                let charms_snapshot = self.combatants[caster_index].charms.clone();
                let active_global = self.active_damage_global();
                let mut consumed_charms: BTreeSet<usize> = BTreeSet::new();

                let raw_tick_total = per_pip_tick_total.map_or(tick_total, |per_pip| {
                    per_pip.saturating_mul(u16::from(effective_x))
                });
                let (buffed_tick_total, matched_tick) = compute_caster_damage(
                    raw_tick_total,
                    school,
                    &caster_gear,
                    &charms_snapshot,
                    active_global,
                );
                consumed_charms.extend(matched_tick);
                let per_tick = buffed_tick_total / u16::from(rounds.max(1));

                let is_pure_dot = initial_min == 0 && initial_max == 0;
                if !is_pure_dot {
                    let initial_base = self.roll_u16(initial_min, initial_max);
                    let (pre_init, matched_init) = compute_caster_damage(
                        initial_base,
                        school,
                        &caster_gear,
                        &charms_snapshot,
                        active_global,
                    );
                    consumed_charms.extend(matched_init);
                    for &target in &targets {
                        if !self.combatants[target].is_alive() {
                            continue;
                        }
                        self.apply_target_stage(
                            caster_index,
                            target,
                            school,
                            pre_init,
                            false,
                            events,
                        );
                        if self.combatants[target].is_alive() && rounds > 0 {
                            self.combatants[target].over_time.push(ActiveOverTime {
                                source: caster,
                                applied_round: self.round,
                                school,
                                remaining_rounds: rounds,
                                amount_per_tick: per_tick,
                                is_heal: false,
                                initial_pending: false,
                                drain_pct: 0,
                            });
                        }
                    }
                } else {
                    for &target in &targets {
                        if self.combatants[target].is_alive() && rounds > 0 {
                            self.combatants[target].over_time.push(ActiveOverTime {
                                source: caster,
                                applied_round: self.round,
                                school,
                                remaining_rounds: rounds,
                                amount_per_tick: per_tick,
                                is_heal: false,
                                initial_pending: true,
                                drain_pct: 0,
                            });
                        }
                    }
                }
                remove_indices_desc(&mut self.combatants[caster_index].charms, &consumed_charms);
            }
            EffectAtom::SelfDamage { school, amount } => {
                self.resolve_shared_charm_hits(
                    caster_index,
                    &[caster_index],
                    school,
                    amount,
                    false,
                    events,
                );
            }
            EffectAtom::AddCharm {
                school,
                value_bp,
                kind,
                target_self,
            } => {
                let indices = if target_self {
                    vec![caster_index]
                } else {
                    self.targets(caster_index, &target_choice)
                };
                let hanging_kind = match kind {
                    CharmKind::DamageMod => HangingEffectKind::Charm,
                    CharmKind::AccuracyMod => HangingEffectKind::Accuracy,
                    CharmKind::OutgoingHealMod => HangingEffectKind::HealModifier,
                };
                for target in indices {
                    add_hanging_effect(
                        &mut self.combatants[target].charms,
                        spell_id,
                        source_kind,
                        school,
                        value_bp,
                        hanging_kind,
                    );
                    events.push(ResolutionEvent::EffectAdded {
                        target: self.combatants[target].seat,
                        kind: hanging_kind,
                    });
                }
            }
            EffectAtom::AddWard {
                school,
                value_bp,
                kind,
                target_self,
            } => {
                let indices = if target_self {
                    vec![caster_index]
                } else {
                    self.targets(caster_index, &target_choice)
                };
                let hanging_kind = match kind {
                    WardKind::Trap => HangingEffectKind::Trap,
                    WardKind::Shield => HangingEffectKind::Shield,
                    WardKind::IncomingHealMod => HangingEffectKind::HealModifier,
                };
                for target in indices {
                    add_hanging_effect(
                        &mut self.combatants[target].wards,
                        spell_id,
                        source_kind,
                        school,
                        value_bp,
                        hanging_kind,
                    );
                    events.push(ResolutionEvent::EffectAdded {
                        target: self.combatants[target].seat,
                        kind: hanging_kind,
                    });
                }
            }
            EffectAtom::AddPrism { from, to } => {
                for target in self.targets(caster_index, &target_choice) {
                    let prism = HangingEffect {
                        spell_id,
                        source_kind,
                        school: from,
                        value_bp: 0,
                        kind: HangingEffectKind::Prism,
                        remaining: None,
                        prism_to: Some(to),
                        charges: 1,
                    };
                    self.combatants[target].wards.push(prism);
                    events.push(ResolutionEvent::EffectAdded {
                        target: self.combatants[target].seat,
                        kind: HangingEffectKind::Prism,
                    });
                }
            }
            EffectAtom::AddAbsorb { amount } => {
                let scaled = if effective_x > 0 {
                    u16::from(effective_x).saturating_mul(amount)
                } else {
                    amount
                };
                for target in self.targets(caster_index, &target_choice) {
                    add_hanging_effect(
                        &mut self.combatants[target].wards,
                        spell_id,
                        source_kind,
                        School::Universal,
                        0,
                        HangingEffectKind::Absorb,
                    );
                    if let Some(effect) = self.combatants[target].wards.last_mut() {
                        effect.remaining = Some(scaled);
                    }
                    events.push(ResolutionEvent::EffectAdded {
                        target: self.combatants[target].seat,
                        kind: HangingEffectKind::Absorb,
                    });
                }
            }
            EffectAtom::AddDispel { school } => {
                for target in self.targets(caster_index, &target_choice) {
                    add_hanging_effect(
                        &mut self.combatants[target].charms,
                        spell_id,
                        source_kind,
                        school,
                        0,
                        HangingEffectKind::Dispel,
                    );
                    events.push(ResolutionEvent::EffectAdded {
                        target: self.combatants[target].seat,
                        kind: HangingEffectKind::Dispel,
                    });
                }
            }
            EffectAtom::AddStunBlock { charges } => {
                for target in self.targets(caster_index, &target_choice) {
                    let effect = HangingEffect {
                        spell_id,
                        source_kind,
                        school: School::Universal,
                        value_bp: 0,
                        kind: HangingEffectKind::StunBlock,
                        remaining: None,
                        prism_to: None,
                        charges,
                    };
                    self.combatants[target].wards.push(effect);
                    events.push(ResolutionEvent::EffectAdded {
                        target: self.combatants[target].seat,
                        kind: HangingEffectKind::StunBlock,
                    });
                }
            }
            EffectAtom::ApplyStun { rounds } => {
                for target in self.targets(caster_index, &target_choice) {
                    if self.combatants[target].stun_immune {
                        continue;
                    }
                    if let Some(block_idx) =
                        self.combatants[target].wards.iter().rposition(|effect| {
                            effect.kind == HangingEffectKind::StunBlock && effect.charges > 0
                        })
                    {
                        self.combatants[target].wards[block_idx].charges -= 1;
                        if self.combatants[target].wards[block_idx].charges == 0 {
                            self.combatants[target].wards.remove(block_idx);
                            events.push(ResolutionEvent::EffectRemoved {
                                target: self.combatants[target].seat,
                                kind: HangingEffectKind::StunBlock,
                            });
                        }
                    } else {
                        self.combatants[target].stun_rounds =
                            self.combatants[target].stun_rounds.saturating_add(rounds);
                    }
                }
            }
            EffectAtom::SetGlobal {
                school,
                kind,
                value_bp,
            } => self.globals.push(GlobalEffect {
                school,
                kind,
                value_bp,
                source: caster,
            }),
            EffectAtom::CleanseCharms { positive, count } => {
                for target in self.targets(caster_index, &target_choice) {
                    let removed =
                        cleanse_charms(&mut self.combatants[target].charms, positive, count);
                    for kind in removed {
                        events.push(ResolutionEvent::EffectRemoved {
                            target: self.combatants[target].seat,
                            kind,
                        });
                    }
                }
            }
            EffectAtom::RemoveWards { positive, count } => {
                for target in self.targets(caster_index, &target_choice) {
                    let removed = remove_wards(&mut self.combatants[target].wards, positive, count);
                    for kind in removed {
                        events.push(ResolutionEvent::EffectRemoved {
                            target: self.combatants[target].seat,
                            kind,
                        });
                    }
                }
            }
            EffectAtom::TransferPips { white_pips } => {
                for target in self.targets(caster_index, &target_choice) {
                    let total =
                        self.combatants[target].white_pips + self.combatants[target].power_pips;
                    let gain = white_pips.min(7u8.saturating_sub(total));
                    self.combatants[target].white_pips += gain;
                }
            }
            EffectAtom::GainPipsSelf { white_pips } => {
                let total = self.combatants[caster_index].white_pips
                    + self.combatants[caster_index].power_pips;
                let gain = white_pips.min(7u8.saturating_sub(total));
                self.combatants[caster_index].white_pips += gain;
            }
            EffectAtom::SummonMinion { minion_template_id } => {
                self.summon_minion(caster_index, &minion_template_id, gear, events)
            }
            EffectAtom::DismissOwnMinion => self.dismiss_minion(caster_index, events),
            EffectAtom::Reshuffle => {
                let mut pile = std::mem::take(&mut self.combatants[caster_index].discard_pile);
                self.shuffle(&mut pile);
                self.combatants[caster_index].draw_pile.extend(pile);
            }
        }
    }

    fn resolve_shared_charm_hits(
        &mut self,
        caster_index: usize,
        targets: &[usize],
        school: School,
        base: u16,
        is_drain: bool,
        events: &mut Vec<ResolutionEvent>,
    ) -> u16 {
        let caster_gear = self.combatants[caster_index].gear.clone();
        let charms_snapshot = self.combatants[caster_index].charms.clone();
        let active_global = self.active_damage_global();
        let (pre_buffed, consumed_charms) =
            compute_caster_damage(base, school, &caster_gear, &charms_snapshot, active_global);
        for index in consumed_charms {
            self.combatants[caster_index].charms.remove(index);
        }
        let mut total_damage = 0u16;
        for &target_index in targets {
            if !self.combatants[target_index].is_alive() {
                continue;
            }
            total_damage = total_damage.saturating_add(self.apply_target_stage(
                caster_index,
                target_index,
                school,
                pre_buffed,
                is_drain,
                events,
            ));
        }
        total_damage
    }

    fn apply_target_stage(
        &mut self,
        caster_index: usize,
        target_index: usize,
        school: School,
        pre_buffed_damage: u16,
        is_drain: bool,
        events: &mut Vec<ResolutionEvent>,
    ) -> u16 {
        if !self.combatants[target_index].is_alive() {
            return 0;
        }
        let target_gear = self.combatants[target_index].gear.clone();
        let mut wards = std::mem::take(&mut self.combatants[target_index].wards);
        let result = resolve_target_hit(
            pre_buffed_damage,
            school,
            &target_gear,
            &mut wards,
            is_drain,
        );
        self.combatants[target_index].wards = wards;
        let caster_seat = self.combatants[caster_index].seat;
        let target_seat = self.combatants[target_index].seat;
        self.combatants[target_index].hp = self.combatants[target_index]
            .hp
            .saturating_sub(result.damage);
        events.push(ResolutionEvent::Damage {
            source: caster_seat,
            target: target_seat,
            amount: result.damage,
        });
        result.damage
    }

    fn pip_pool(&self, index: usize) -> PipPool {
        PipPool {
            white: self.combatants[index].white_pips,
            power: self.combatants[index].power_pips,
        }
    }

    fn spend_spell_cost(&mut self, index: usize, cost: PipCost, school: School) {
        let same_school = school == self.combatants[index].school;
        let mut pool = self.pip_pool(index);
        match cost {
            PipCost::Fixed(amount) => {
                let _ = spend_pips(&mut pool, amount, same_school);
            }
            PipCost::AllPips => {
                let _ = spend_all_pips(&mut pool);
            }
        }
        self.combatants[index].white_pips = pool.white;
        self.combatants[index].power_pips = pool.power;
    }

    fn begin_round(&mut self, spells: &SpellCatalog) {
        let global_pp_bonus: i32 = self
            .globals
            .last()
            .filter(|g| g.kind == GlobalKind::PowerPipChanceMod)
            .map_or(0, |g| g.value_bp / 100);
        for index in 0..self.combatants.len() {
            if !self.combatants[index].is_alive() {
                continue;
            }
            let chance = (i32::from(self.combatants[index].gear.power_pip_chance) + global_pp_bonus)
                .clamp(0, 100) as u32;
            let roll = self.next_random() % 100 + 1;
            let mut pool = self.pip_pool(index);
            if roll <= chance {
                pool.grant_power_pip();
            } else if pool.total() < 7 {
                pool.white += 1;
            }
            self.combatants[index].white_pips = pool.white;
            self.combatants[index].power_pips = pool.power;
            while self.combatants[index].hand.len() < 7
                && !self.combatants[index].draw_pile.is_empty()
            {
                let spell_id = self.combatants[index].draw_pile.remove(0);
                let source = spells
                    .get(spell_id)
                    .map_or(SpellSourceKind::Trained, |s| s.source_kind);
                self.combatants[index].hand.push(spell_id);
                self.combatants[index].hand_source.push(source);
            }
        }
    }

    fn consume_card(
        &mut self,
        index: usize,
        hand_index: usize,
        spell_id: SpellId,
        source: SpellSourceKind,
        excluded_from_reshuffle: bool,
    ) {
        self.combatants[index].hand.remove(hand_index);
        if hand_index < self.combatants[index].hand_source.len() {
            self.combatants[index].hand_source.remove(hand_index);
        }
        if source == SpellSourceKind::TreasureCard {
            self.combatants[index].spent_tc_pile.push(spell_id);
        } else if !excluded_from_reshuffle {
            self.combatants[index].discard_pile.push(spell_id);
        }
    }

    fn return_fizzled_card(
        &mut self,
        index: usize,
        hand_index: usize,
        spell_id: SpellId,
        source: SpellSourceKind,
    ) {
        self.combatants[index].hand.remove(hand_index);
        if hand_index < self.combatants[index].hand_source.len() {
            self.combatants[index].hand_source.remove(hand_index);
        }
        if source == SpellSourceKind::TreasureCard {
            self.combatants[index].sideboard.push(spell_id);
        } else {
            let mut pile = std::mem::take(&mut self.combatants[index].draw_pile);
            pile.push(spell_id);
            self.shuffle(&mut pile);
            self.combatants[index].draw_pile = pile;
        }
    }

    fn targets(&self, caster_index: usize, choice: &TargetChoice) -> Vec<usize> {
        let caster = self.combatants[caster_index].seat;
        let mut targets = match choice {
            TargetChoice::Seat(seat) => self
                .combatants
                .iter()
                .position(|c| c.seat == *seat)
                .map(|index| vec![index])
                .unwrap_or_default(),
            TargetChoice::AllEnemies => self
                .combatants
                .iter()
                .enumerate()
                .filter_map(|(i, c)| (c.seat.team != caster.team && c.is_alive()).then_some(i))
                .collect(),
            TargetChoice::AllAllies => self
                .combatants
                .iter()
                .enumerate()
                .filter_map(|(i, c)| (c.seat.team == caster.team && c.is_alive()).then_some(i))
                .collect(),
            TargetChoice::SelfSeat => vec![caster_index],
            TargetChoice::OwnMinion => self
                .combatants
                .iter()
                .position(|c| c.minion_owner == Some(caster))
                .into_iter()
                .collect(),
            TargetChoice::Global => Vec::new(),
        };
        targets.sort_by_key(|index| self.combatants[*index].seat.slot);
        if targets.len() == 1 && !self.combatants[targets[0]].is_alive() {
            let dead_team = self.combatants[targets[0]].seat.team;
            if let Some(next) = self
                .combatants
                .iter()
                .enumerate()
                .filter(|(_, c)| c.seat.team == dead_team && c.is_alive())
                .min_by_key(|(_, c)| c.seat.slot)
                .map(|(i, _)| i)
            {
                targets[0] = next;
            } else {
                targets.clear();
            }
        }
        targets.retain(|index| self.combatants[*index].is_alive());
        targets
    }

    fn heal_drain(
        &mut self,
        caster_index: usize,
        damage: u16,
        drain_pct: u8,
        events: &mut Vec<ResolutionEvent>,
    ) {
        // SPEC_CORE D-02: Drain healing is strictly immune to Sanctuary, Infection,
        // Doom and Gloom, and all outgoing/incoming healing gear modifiers.
        let heal = (u32::from(damage) * u32::from(drain_pct) / 100).min(u32::from(u16::MAX)) as u16;
        let seat = self.combatants[caster_index].seat;
        let actual =
            heal.min(self.combatants[caster_index].max_hp - self.combatants[caster_index].hp);
        self.combatants[caster_index].hp += actual;
        events.push(ResolutionEvent::Healed {
            source: seat,
            target: seat,
            amount: actual,
        });
    }

    fn summon_minion(
        &mut self,
        owner_index: usize,
        template_id: &str,
        gear: &GearCatalog,
        events: &mut Vec<ResolutionEvent>,
    ) {
        let owner = self.combatants[owner_index].seat;
        let Some(template) = gear.minions.iter().find(|minion| minion.id == template_id) else {
            return;
        };
        let existing_idx = self
            .combatants
            .iter()
            .position(|c| c.minion_owner == Some(owner));
        if existing_idx.is_none() {
            let occupied_count = self
                .combatants
                .iter()
                .filter(|c| c.seat.team == owner.team)
                .count();
            if occupied_count >= 4 {
                return;
            }
        }
        if let Some(existing) = existing_idx {
            let old_seat = self.combatants[existing].seat;
            self.combatants.remove(existing);
            events.push(ResolutionEvent::MinionDismissed {
                owner,
                minion: old_seat,
            });
        }
        let occupied = self
            .combatants
            .iter()
            .filter(|c| c.seat.team == owner.team)
            .map(|c| c.seat.slot)
            .collect::<BTreeSet<_>>();
        let Some(slot) = (0..4).find(|slot| !occupied.contains(slot)) else {
            return;
        };
        let seat = SeatId {
            team: owner.team,
            slot,
        };
        let minion = CombatantState {
            seat,
            school: template.school,
            hp: template.max_hp,
            max_hp: template.max_hp,
            gear: Default::default(),
            white_pips: template.starting_white_pips,
            power_pips: template.starting_power_pips,
            hand: template.spells.clone(),
            hand_source: vec![SpellSourceKind::Trained; template.spells.len()],
            charms: Vec::new(),
            wards: Vec::new(),
            over_time: Vec::new(),
            stun_rounds: 0,
            stun_immune: false,
            draw_pile: Vec::new(),
            sideboard: Vec::new(),
            discard_pile: Vec::new(),
            spent_tc_pile: Vec::new(),
            minion_owner: Some(owner),
        };
        self.combatants.push(minion);
        events.push(ResolutionEvent::MinionSummoned {
            owner,
            minion: seat,
        });
    }

    fn dismiss_minion(&mut self, owner_index: usize, events: &mut Vec<ResolutionEvent>) {
        let owner = self.combatants[owner_index].seat;
        if let Some(index) = self
            .combatants
            .iter()
            .position(|c| c.minion_owner == Some(owner))
        {
            let minion = self.combatants.remove(index).seat;
            events.push(ResolutionEvent::MinionDismissed { owner, minion });
        }
    }

    fn heal(
        &mut self,
        caster_index: usize,
        target_index: usize,
        base: u16,
        events: &mut Vec<ResolutionEvent>,
    ) {
        if !self.combatants[target_index].is_alive() {
            return;
        }
        let caster_seat = self.combatants[caster_index].seat;
        let target_seat = self.combatants[target_index].seat;
        let mut amount = scale_heal(
            base,
            100 + i32::from(self.combatants[caster_index].gear.outgoing_heal_pct),
        );

        // Caster outgoing heal charms (LIFO, deduped, consumed)
        let mut used_caster_keys = HashSet::new();
        let mut consumed_caster = Vec::new();
        let mut idx = self.combatants[caster_index].charms.len();
        while idx > 0 {
            idx -= 1;
            let effect = &self.combatants[caster_index].charms[idx];
            if effect.kind != HangingEffectKind::HealModifier {
                continue;
            }
            let key = DedupKey {
                spell_id: effect.spell_id,
                source_kind: effect.source_kind,
                value_bp: effect.value_bp,
            };
            if used_caster_keys.insert(key) {
                amount = scale_bp_local(amount, effect.value_bp);
                consumed_caster.push(idx);
            }
        }
        for idx in consumed_caster {
            self.combatants[caster_index].charms.remove(idx);
        }

        // Active global heal modifier (Sanctuary / Doom and Gloom)
        if let Some(global) = self.globals.last().filter(|g| {
            g.kind == GlobalKind::HealMod
                && (g.school == School::Universal
                    || g.school == self.combatants[caster_index].school
                    || g.school == School::Life)
        }) {
            amount = scale_bp_local(amount, global.value_bp);
        }

        // Target incoming heal wards (Infection, LIFO, deduped, consumed)
        let mut used_target_keys = HashSet::new();
        let mut consumed_target = Vec::new();
        let mut idx = self.combatants[target_index].wards.len();
        while idx > 0 {
            idx -= 1;
            let effect = &self.combatants[target_index].wards[idx];
            if effect.kind != HangingEffectKind::HealModifier {
                continue;
            }
            let key = DedupKey {
                spell_id: effect.spell_id,
                source_kind: effect.source_kind,
                value_bp: effect.value_bp,
            };
            if used_target_keys.insert(key) {
                amount = scale_bp_local(amount, effect.value_bp);
                consumed_target.push(idx);
            }
        }
        for idx in consumed_target {
            self.combatants[target_index].wards.remove(idx);
        }

        amount = scale_heal(
            amount,
            100 + i32::from(self.combatants[target_index].gear.incoming_heal_pct),
        );
        let actual =
            amount.min(self.combatants[target_index].max_hp - self.combatants[target_index].hp);
        self.combatants[target_index].hp += actual;
        events.push(ResolutionEvent::Healed {
            source: caster_seat,
            target: target_seat,
            amount: actual,
        });
    }

    fn tick_over_time(&mut self, target_index: usize, events: &mut Vec<ResolutionEvent>) {
        let seat = self.combatants[target_index].seat;
        let effects = std::mem::take(&mut self.combatants[target_index].over_time);
        for mut effect in effects {
            if effect.remaining_rounds == 0 {
                continue;
            }
            if effect.applied_round >= self.round {
                self.combatants[target_index].over_time.push(effect);
                continue;
            }
            if !self.combatants[target_index].is_alive() {
                continue;
            }
            let amount = effect.amount_per_tick;
            if effect.is_heal {
                let before = self.combatants[target_index].hp;
                self.combatants[target_index].hp = before
                    .saturating_add(amount)
                    .min(self.combatants[target_index].max_hp);
                events.push(ResolutionEvent::OverTimeTick {
                    source: effect.source,
                    target: seat,
                    amount: self.combatants[target_index].hp - before,
                    is_heal: true,
                });
            } else if effect.initial_pending {
                // Pure DoT Tick 1: consumes target LIFO wards/prism + resist (caster buffs already snapshotted).
                effect.initial_pending = false;
                let target_gear = self.combatants[target_index].gear.clone();
                let mut wards = std::mem::take(&mut self.combatants[target_index].wards);
                let result = resolve_target_hit(
                    amount,
                    effect.school,
                    &target_gear,
                    &mut wards,
                    effect.drain_pct > 0,
                );
                self.combatants[target_index].wards = wards;
                self.combatants[target_index].hp = self.combatants[target_index]
                    .hp
                    .saturating_sub(result.damage);
                events.push(ResolutionEvent::OverTimeTick {
                    source: effect.source,
                    target: seat,
                    amount: result.damage,
                    is_heal: false,
                });
            } else {
                // Subsequent DoT ticks: ignore single-use shields/traps/prisms, apply target resist.
                let dealt =
                    resolve_dot_tick(amount, effect.school, &self.combatants[target_index].gear);
                self.combatants[target_index].hp =
                    self.combatants[target_index].hp.saturating_sub(dealt);
                events.push(ResolutionEvent::OverTimeTick {
                    source: effect.source,
                    target: seat,
                    amount: dealt,
                    is_heal: false,
                });
            }
            effect.remaining_rounds -= 1;
            if effect.remaining_rounds > 0 {
                self.combatants[target_index].over_time.push(effect);
            }
        }
    }

    fn roll_u16(&mut self, min: u16, max: u16) -> u16 {
        if max <= min {
            min
        } else {
            min + (self.next_random() % (u32::from(max - min) + 1)) as u16
        }
    }

    fn shuffle(&mut self, cards: &mut [SpellId]) {
        for index in (1..cards.len()).rev() {
            let swap = self.next_random() as usize % (index + 1);
            cards.swap(index, swap);
        }
    }

    fn outcome(&self) -> Option<crate::types::DuelOutcome> {
        let player_alive = self
            .combatants
            .iter()
            .any(|c| c.seat.team == TeamSide::Player && c.is_alive());
        let enemy_alive = self
            .combatants
            .iter()
            .any(|c| c.seat.team == TeamSide::Enemy && c.is_alive());
        match (player_alive, enemy_alive) {
            (true, true) => None,
            (true, false) => Some(crate::types::DuelOutcome::PlayerWin),
            (false, true) => Some(crate::types::DuelOutcome::EnemyWin),
            (false, false) => Some(crate::types::DuelOutcome::Draw),
        }
    }

    fn next_random(&mut self) -> u32 {
        let mut rng = Mulberry32::new(self.seed);
        let value = rng.next_u32();
        self.seed = rng.state();
        value
    }
}

fn spendable(pool: PipPool, cost: u8, same_school: bool) -> bool {
    effective_pips(pool, same_school) >= cost
}

fn legal_targets(state: &DuelState, caster: SeatId, kind: TargetKind) -> Vec<TargetChoice> {
    match kind {
        TargetKind::SingleEnemy => state
            .combatants
            .iter()
            .filter(|c| c.seat.team != caster.team && c.is_alive())
            .map(|c| TargetChoice::Seat(c.seat))
            .collect(),
        TargetKind::AllEnemies => vec![TargetChoice::AllEnemies],
        TargetKind::SingleAlly => state
            .combatants
            .iter()
            .filter(|c| c.seat.team == caster.team && c.is_alive())
            .map(|c| TargetChoice::Seat(c.seat))
            .collect(),
        TargetKind::AllAllies => vec![TargetChoice::AllAllies],
        TargetKind::SelfOnly => vec![TargetChoice::SelfSeat],
        TargetKind::OwnMinion => {
            if state
                .combatants
                .iter()
                .any(|c| c.minion_owner == Some(caster) && c.is_alive())
            {
                vec![TargetChoice::OwnMinion]
            } else {
                Vec::new()
            }
        }
        TargetKind::GlobalField => vec![TargetChoice::Global],
    }
}

fn resolution_order(first: TeamSide) -> Vec<SeatId> {
    let second = if first == TeamSide::Player {
        TeamSide::Enemy
    } else {
        TeamSide::Player
    };
    [first, second]
        .into_iter()
        .flat_map(|team| (0..4).map(move |slot| SeatId { team, slot }))
        .collect()
}

fn remove_indices_desc(stack: &mut Vec<HangingEffect>, indices: &BTreeSet<usize>) {
    for &index in indices.iter().rev() {
        if index < stack.len() {
            stack.remove(index);
        }
    }
}

fn cleanse_charms(
    stack: &mut Vec<HangingEffect>,
    positive: bool,
    count: u8,
) -> Vec<HangingEffectKind> {
    let mut removed = Vec::new();
    let mut index = stack.len();
    while index > 0 && removed.len() < usize::from(count) {
        index -= 1;
        let effect = &stack[index];
        let is_positive = match effect.kind {
            HangingEffectKind::Dispel => false,
            _ => effect.value_bp > 0,
        };
        if is_positive == positive {
            removed.push(stack.remove(index).kind);
        }
    }
    removed
}

fn remove_wards(
    stack: &mut Vec<HangingEffect>,
    positive: bool,
    count: u8,
) -> Vec<HangingEffectKind> {
    let mut removed = Vec::new();
    let mut index = stack.len();
    while index > 0 && removed.len() < usize::from(count) {
        index -= 1;
        let effect = &stack[index];
        let is_positive = match effect.kind {
            HangingEffectKind::Shield | HangingEffectKind::Absorb => true,
            HangingEffectKind::Trap | HangingEffectKind::Prism => false,
            HangingEffectKind::HealModifier => effect.value_bp > 0,
            HangingEffectKind::StunBlock => continue,
            _ => effect.value_bp < 0,
        };
        if is_positive == positive {
            removed.push(stack.remove(index).kind);
        }
    }
    removed
}

fn scale_heal(amount: u16, percent: i32) -> u16 {
    (i64::from(amount) * i64::from(percent) / 100).clamp(0, i64::from(u16::MAX)) as u16
}

fn scale_bp_local(amount: u16, value_bp: i32) -> u16 {
    (i64::from(amount) * i64::from(10_000 + value_bp) / 10_000).clamp(0, i64::from(u16::MAX)) as u16
}
