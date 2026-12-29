// SPDX-License-Identifier: GPL-3.0-only

use std::sync::atomic::AtomicBool;

use wdt_core::pips::{PipPool, can_cast_x, effective_pips};
use wdt_core::{
    BotView, CastOrPass, HangingEffect, HangingEffectKind, RoundPlan, SeatId, TargetChoice,
};
use wdt_model::{CharmKind, EffectAtom, PipCost, School, SpellCatalog, WardKind};

use crate::{
    SearchConfig,
    eval::{PlannerContext, choose_plan_with_context, evaluate_stk},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TeamAssignment {
    pub seat: SeatId,
    pub role: super::TeamRole,
}

pub fn choose_team_plans(
    views: &[BotView],
    spells: &SpellCatalog,
    config: SearchConfig,
) -> Vec<(SeatId, RoundPlan)> {
    let cancel = AtomicBool::new(false);
    let mut plans = Vec::new();
    for view in views {
        let assignments = assign_roles(view);
        let reserved = trap_reserved_targets(view, spells);
        let mut role_config = config;
        role_config.team_role = assignments
            .iter()
            .find(|assignment| assignment.seat == view.observer)
            .map_or(super::TeamRole::Flex, |assignment| assignment.role);
        if reserved.iter().any(|(_, hitter)| *hitter == view.observer) {
            role_config.team_role = super::TeamRole::Hitter;
        }
        if let Some(result) = choose_plan_with_context(
            view,
            spells,
            role_config,
            PlannerContext {
                reserved_targets: &reserved,
                human_ally: None,
            },
            &cancel,
        ) {
            plans.push((view.observer, result.plan));
        }
    }
    plans
}

/// Plans round actions for AI companions fighting alongside a human player (`human_seat`).
/// Never emits a plan for `human_seat`, prioritizes emergency healing (`< 55%` HP),
/// supports the human carry with blades/shields/Feint/traps/prisms, and strictly protects
/// high-multiplier traps (`value_bp >= 4500`, including Feint) from low-damage wand/chip breaks.
pub fn choose_companion_plans(
    views: &[BotView],
    human_seat: SeatId,
    spells: &SpellCatalog,
    config: SearchConfig,
) -> Vec<(SeatId, RoundPlan)> {
    let cancel = AtomicBool::new(false);
    let mut plans = Vec::new();
    let mut projected_charms: Vec<(SeatId, HangingEffect)> = Vec::new();
    let mut projected_wards: Vec<(SeatId, HangingEffect)> = Vec::new();

    for view in views {
        if view.observer == human_seat || view.observer.team != human_seat.team {
            continue;
        }
        let mut working_view = view.clone();
        for (seat, effect) in &projected_charms {
            if let Some(c) = working_view.combatants.iter_mut().find(|c| c.seat == *seat) {
                c.charms.push(effect.clone());
            }
        }
        for (seat, effect) in &projected_wards {
            if let Some(c) = working_view.combatants.iter_mut().find(|c| c.seat == *seat) {
                c.wards.push(effect.clone());
            }
        }

        let reserved: Vec<(SeatId, SeatId)> = working_view
            .combatants
            .iter()
            .filter(|target| target.seat.team != human_seat.team && target.hp > 0)
            .filter(|target| {
                target
                    .wards
                    .iter()
                    .any(|ward| ward.kind == HangingEffectKind::Trap && ward.value_bp >= 4_500)
            })
            .map(|target| (target.seat, human_seat))
            .collect();

        let mut role_config = config;
        role_config.team_role =
            assign_companion_role(&working_view, human_seat, config.team_role, spells);

        if let Some(result) = choose_plan_with_context(
            &working_view,
            spells,
            role_config,
            PlannerContext {
                reserved_targets: &reserved,
                human_ally: Some(human_seat),
            },
            &cancel,
        ) {
            record_projected_effects(
                &working_view,
                &result.plan,
                spells,
                &mut projected_charms,
                &mut projected_wards,
            );
            plans.push((view.observer, result.plan));
        }
    }

    plans
}

fn assign_companion_role(
    view: &BotView,
    human_seat: SeatId,
    requested: super::TeamRole,
    spells: &SpellCatalog,
) -> super::TeamRole {
    if requested != super::TeamRole::Flex {
        return requested;
    }
    let Some(me) = view.combatants.iter().find(|c| c.seat == view.observer) else {
        return super::TeamRole::Flex;
    };
    let ally_needs_heal = view.combatants.iter().any(|c| {
        c.seat.team == human_seat.team
            && c.hp > 0
            && u32::from(c.hp) * 100 / u32::from(c.max_hp.max(1)) < 55
    });
    if ally_needs_heal && has_affordable_heal(view, me, spells) {
        return super::TeamRole::Healer;
    }
    match me.school {
        School::Life => super::TeamRole::Healer,
        School::Balance | School::Ice => super::TeamRole::Buffer,
        School::Death => super::TeamRole::Disruptor,
        School::Fire | School::Storm | School::Myth => super::TeamRole::Hitter,
        _ => super::TeamRole::Flex,
    }
}

fn has_affordable_heal(
    view: &BotView,
    me: &wdt_core::bot_view::PublicCombatant,
    spells: &SpellCatalog,
) -> bool {
    let pips = PipPool {
        white: me.white_pips,
        power: me.power_pips,
    };
    view.observer_hand.iter().any(|&id| {
        spells.get(id).is_some_and(|spell| {
            let affordable = match spell.pip_cost {
                PipCost::Fixed(0) => true,
                PipCost::Fixed(cost) => effective_pips(pips, spell.school == me.school) >= cost,
                PipCost::AllPips => can_cast_x(pips),
            };
            let has_heal = spell
                .effects
                .iter()
                .any(|e| matches!(e, EffectAtom::Heal { .. } | EffectAtom::Hot { .. }));
            let has_self_damage = spell
                .effects
                .iter()
                .any(|e| matches!(e, EffectAtom::SelfDamage { .. }));
            affordable && has_heal && !has_self_damage
        })
    })
}

fn record_projected_effects(
    view: &BotView,
    plan: &RoundPlan,
    spells: &SpellCatalog,
    projected_charms: &mut Vec<(SeatId, HangingEffect)>,
    projected_wards: &mut Vec<(SeatId, HangingEffect)>,
) {
    let CastOrPass::Cast { hand_index, target } = &plan.action else {
        return;
    };
    let Some(&spell_id) = view.observer_hand.get(*hand_index) else {
        return;
    };
    let Some(spell) = spells.get(spell_id) else {
        return;
    };
    let source_kind = view
        .observer_hand_source
        .get(*hand_index)
        .copied()
        .unwrap_or(spell.source_kind);
    let resolve_seats = |is_self: bool| -> Vec<SeatId> {
        if is_self {
            return vec![view.observer];
        }
        match target {
            TargetChoice::Seat(seat) => vec![*seat],
            TargetChoice::SelfSeat => vec![view.observer],
            TargetChoice::AllAllies => view
                .combatants
                .iter()
                .filter(|c| c.seat.team == view.observer.team && c.hp > 0)
                .map(|c| c.seat)
                .collect(),
            TargetChoice::AllEnemies => view
                .combatants
                .iter()
                .filter(|c| c.seat.team != view.observer.team && c.hp > 0)
                .map(|c| c.seat)
                .collect(),
            TargetChoice::OwnMinion | TargetChoice::Global => Vec::new(),
        }
    };

    for effect in &spell.effects {
        match effect {
            EffectAtom::AddCharm {
                school,
                value_bp,
                kind: CharmKind::DamageMod,
                target_self,
            } if *value_bp > 0 => {
                for seat in resolve_seats(*target_self) {
                    projected_charms.push((
                        seat,
                        HangingEffect {
                            spell_id,
                            source_kind,
                            school: *school,
                            value_bp: *value_bp,
                            kind: HangingEffectKind::Charm,
                            remaining: None,
                            prism_to: None,
                            charges: 0,
                        },
                    ));
                }
            }
            EffectAtom::AddWard {
                school,
                value_bp,
                kind: ward_kind @ (WardKind::Trap | WardKind::Shield),
                target_self,
            } => {
                let kind = if *ward_kind == WardKind::Trap {
                    HangingEffectKind::Trap
                } else {
                    HangingEffectKind::Shield
                };
                for seat in resolve_seats(*target_self) {
                    projected_wards.push((
                        seat,
                        HangingEffect {
                            spell_id,
                            source_kind,
                            school: *school,
                            value_bp: *value_bp,
                            kind,
                            remaining: None,
                            prism_to: None,
                            charges: 0,
                        },
                    ));
                }
            }
            EffectAtom::AddPrism { from, to } => {
                for seat in resolve_seats(false) {
                    projected_wards.push((
                        seat,
                        HangingEffect {
                            spell_id,
                            source_kind,
                            school: *from,
                            value_bp: 0,
                            kind: HangingEffectKind::Prism,
                            remaining: None,
                            prism_to: Some(*to),
                            charges: 1,
                        },
                    ));
                }
            }
            _ => {}
        }
    }
}

pub fn assign_roles(view: &BotView) -> Vec<TeamAssignment> {
    let mut allies = view
        .combatants
        .iter()
        .filter(|c| c.seat.team == view.observer.team && c.hp > 0)
        .collect::<Vec<_>>();
    allies.sort_by_key(|c| {
        (
            std::cmp::Reverse(c.power_pips * 2 + c.white_pips),
            c.seat.slot,
        )
    });
    let hitter = allies.first().map(|c| c.seat);
    let healer = allies
        .iter()
        .filter(|c| Some(c.seat) != hitter)
        .min_by_key(|c| {
            (
                u32::from(c.hp) * 100 / u32::from(c.max_hp.max(1)),
                c.seat.slot,
            )
        })
        .map(|c| c.seat);
    let mut roles = Vec::new();
    for ally in allies {
        let role = if Some(ally.seat) == hitter {
            super::TeamRole::Hitter
        } else if Some(ally.seat) == healer {
            super::TeamRole::Healer
        } else if matches!(
            ally.school,
            wdt_model::School::Balance | wdt_model::School::Life
        ) {
            super::TeamRole::Buffer
        } else {
            super::TeamRole::Disruptor
        };
        roles.push(TeamAssignment {
            seat: ally.seat,
            role,
        });
    }
    roles
}

pub fn trap_reserved_targets(view: &BotView, spells: &SpellCatalog) -> Vec<(SeatId, SeatId)> {
    let hitter = assign_roles(view)
        .into_iter()
        .find(|assignment| assignment.role == super::TeamRole::Hitter)
        .map(|assignment| assignment.seat);
    let Some(hitter) = hitter else {
        return Vec::new();
    };
    view.combatants
        .iter()
        .filter(|target| target.seat.team != view.observer.team && target.hp > 0)
        .filter(|target| {
            target
                .wards
                .iter()
                .any(|ward| ward.kind == HangingEffectKind::Trap && ward.value_bp >= 5_000)
        })
        .filter(|target| {
            evaluate_stk(view, spells, hitter, target.seat)
                .turns_to_lethal
                .is_some_and(|turns| turns <= 2)
        })
        .map(|target| (target.seat, hitter))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use wdt_core::{TeamSide, bot_view::PublicCombatant};

    #[test]
    fn support_does_not_take_reserved_hitter_trap_target() {
        let spells = SpellCatalog {
            spells: vec![wdt_model::SpellDef {
                id: wdt_model::SpellId(1),
                slug: "test_hit".into(),
                school: wdt_model::School::Fire,
                source_kind: wdt_model::SpellSourceKind::Trained,
                pip_cost: wdt_model::PipCost::Fixed(1),
                base_accuracy: 100,
                target_kind: wdt_model::TargetKind::SingleEnemy,
                max_copies: 4,
                required_level: 1,
                training_point_cost: 0,
                effects: vec![wdt_model::EffectAtom::Damage {
                    school: wdt_model::School::Fire,
                    min: 100,
                    max: 100,
                    per_pip: None,
                }],
                sprite_slug: "test_hit".into(),
            }],
        };
        let view = BotView {
            observer: SeatId {
                team: TeamSide::Player,
                slot: 0,
            },
            round: 2,
            first_team: TeamSide::Player,
            globals: Vec::new(),
            combatants: vec![
                PublicCombatant {
                    seat: SeatId {
                        team: TeamSide::Player,
                        slot: 0,
                    },
                    school: wdt_model::School::Fire,
                    gear: Default::default(),
                    hp: 900,
                    max_hp: 1000,
                    white_pips: 1,
                    power_pips: 3,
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
                    school: wdt_model::School::Life,
                    gear: Default::default(),
                    hp: 500,
                    max_hp: 1000,
                    white_pips: 2,
                    power_pips: 0,
                    hand_count: 5,
                    stun_rounds: 0,
                    charms: Vec::new(),
                    wards: Vec::new(),
                },
                PublicCombatant {
                    seat: SeatId {
                        team: TeamSide::Enemy,
                        slot: 0,
                    },
                    school: wdt_model::School::Ice,
                    gear: Default::default(),
                    hp: 80,
                    max_hp: 1000,
                    white_pips: 0,
                    power_pips: 0,
                    hand_count: 0,
                    stun_rounds: 0,
                    charms: Vec::new(),
                    wards: vec![wdt_core::HangingEffect {
                        spell_id: wdt_model::SpellId(0),
                        source_kind: wdt_model::SpellSourceKind::TreasureCard,
                        school: wdt_model::School::Universal,
                        value_bp: 7500,
                        kind: HangingEffectKind::Trap,
                        remaining: None,
                        prism_to: None,
                        charges: 0,
                    }],
                },
            ],
            observer_hand: Vec::new(),
            observer_hand_source: Vec::new(),
            observer_sideboard: Vec::new(),
            observer_draw_counts: BTreeMap::new(),
        };
        let reservations = trap_reserved_targets(&view, &spells);
        assert_eq!(
            reservations,
            vec![(view.combatants[2].seat, view.combatants[0].seat)]
        );
    }

    #[test]
    fn support_buffs_hitter_instead_of_stealing_reserved_feint() {
        let spells = SpellCatalog::embedded();
        let hitter = SeatId {
            team: TeamSide::Player,
            slot: 0,
        };
        let support = SeatId {
            team: TeamSide::Player,
            slot: 1,
        };
        let enemy = SeatId {
            team: TeamSide::Enemy,
            slot: 0,
        };
        let support_view = BotView {
            observer: support,
            round: 3,
            first_team: TeamSide::Player,
            globals: Vec::new(),
            combatants: vec![
                PublicCombatant {
                    seat: hitter,
                    school: wdt_model::School::Fire,
                    gear: Default::default(),
                    hp: 900,
                    max_hp: 1000,
                    white_pips: 0,
                    power_pips: 4,
                    hand_count: 5,
                    stun_rounds: 0,
                    charms: Vec::new(),
                    wards: Vec::new(),
                },
                PublicCombatant {
                    seat: support,
                    school: wdt_model::School::Balance,
                    gear: Default::default(),
                    hp: 900,
                    max_hp: 1000,
                    white_pips: 2,
                    power_pips: 0,
                    hand_count: 2,
                    stun_rounds: 0,
                    charms: Vec::new(),
                    wards: Vec::new(),
                },
                PublicCombatant {
                    seat: enemy,
                    school: wdt_model::School::Ice,
                    gear: Default::default(),
                    hp: 900,
                    max_hp: 1000,
                    white_pips: 1,
                    power_pips: 0,
                    hand_count: 0,
                    stun_rounds: 0,
                    charms: Vec::new(),
                    wards: vec![wdt_core::HangingEffect {
                        spell_id: wdt_model::SpellId(118),
                        source_kind: wdt_model::SpellSourceKind::Trained,
                        school: wdt_model::School::Universal,
                        value_bp: 7_000,
                        kind: HangingEffectKind::Trap,
                        remaining: None,
                        prism_to: None,
                        charges: 0,
                    }],
                },
            ],
            // Support holds Wand Hit Balance (266) + Balanceblade (93)
            observer_hand: vec![wdt_model::SpellId(266), wdt_model::SpellId(93)],
            observer_hand_source: vec![
                wdt_model::SpellSourceKind::ItemCard,
                wdt_model::SpellSourceKind::Trained,
            ],
            observer_sideboard: Vec::new(),
            observer_draw_counts: BTreeMap::new(),
        };
        let plans = choose_team_plans(
            &[support_view],
            &spells,
            SearchConfig {
                difficulty: crate::AiDifficulty::Grandmaster,
                ..SearchConfig::default()
            },
        );
        assert_eq!(plans.len(), 1);
        assert_eq!(
            plans[0].1.action,
            CastOrPass::Cast {
                hand_index: 1,
                target: TargetChoice::Seat(hitter),
            }
        );
    }

    #[test]
    fn companion_heals_low_hp_human_instead_of_passing() {
        let spells = SpellCatalog::embedded();
        let human_seat = SeatId {
            team: TeamSide::Player,
            slot: 0,
        };
        let companion_seat = SeatId {
            team: TeamSide::Player,
            slot: 1,
        };
        let enemy_seat = SeatId {
            team: TeamSide::Enemy,
            slot: 0,
        };
        let make_view = |white_pips: u8, power_pips: u8, hand: Vec<wdt_model::SpellId>| BotView {
            observer: companion_seat,
            round: 3,
            first_team: TeamSide::Player,
            globals: Vec::new(),
            combatants: vec![
                PublicCombatant {
                    seat: human_seat,
                    school: School::Fire,
                    gear: Default::default(),
                    hp: 350,
                    max_hp: 1000,
                    white_pips: 2,
                    power_pips: 1,
                    hand_count: 5,
                    stun_rounds: 0,
                    charms: Vec::new(),
                    wards: Vec::new(),
                },
                PublicCombatant {
                    seat: companion_seat,
                    school: School::Life,
                    gear: Default::default(),
                    hp: 900,
                    max_hp: 1000,
                    white_pips,
                    power_pips,
                    hand_count: hand.len(),
                    stun_rounds: 0,
                    charms: Vec::new(),
                    wards: Vec::new(),
                },
                PublicCombatant {
                    seat: enemy_seat,
                    school: School::Ice,
                    gear: Default::default(),
                    hp: 900,
                    max_hp: 1000,
                    white_pips: 2,
                    power_pips: 1,
                    hand_count: 5,
                    stun_rounds: 0,
                    charms: Vec::new(),
                    wards: Vec::new(),
                },
            ],
            observer_hand_source: vec![wdt_model::SpellSourceKind::Trained; hand.len()],
            observer_hand: hand,
            observer_sideboard: Vec::new(),
            observer_draw_counts: BTreeMap::new(),
        };

        // Case 1: 4 Life pips with Sprite (48), Satyr (49), and Imp (14) -> heals human with Satyr.
        let satyr_view = make_view(
            0,
            2,
            vec![
                wdt_model::SpellId(48),
                wdt_model::SpellId(49),
                wdt_model::SpellId(14),
            ],
        );
        let plans = choose_companion_plans(
            &[satyr_view],
            human_seat,
            &spells,
            SearchConfig {
                difficulty: crate::AiDifficulty::Adept,
                ..SearchConfig::default()
            },
        );
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].0, companion_seat);
        assert_eq!(
            plans[0].1.action,
            CastOrPass::Cast {
                hand_index: 1,
                target: TargetChoice::Seat(human_seat),
            }
        );

        // Case 2: 1 white pip with Sprite (48) and Imp (14) -> heals human with Sprite HoT.
        let sprite_view = make_view(1, 0, vec![wdt_model::SpellId(48), wdt_model::SpellId(14)]);
        let sprite_plans = choose_companion_plans(
            &[sprite_view],
            human_seat,
            &spells,
            SearchConfig {
                difficulty: crate::AiDifficulty::Adept,
                ..SearchConfig::default()
            },
        );
        assert_eq!(sprite_plans.len(), 1);
        assert_eq!(
            sprite_plans[0].1.action,
            CastOrPass::Cast {
                hand_index: 0,
                target: TargetChoice::Seat(human_seat),
            }
        );
    }

    #[test]
    fn companion_buffs_human_and_never_wastes_feint_with_wand() {
        let spells = SpellCatalog::embedded();
        let human_seat = SeatId {
            team: TeamSide::Player,
            slot: 0,
        };
        let companion_seat = SeatId {
            team: TeamSide::Player,
            slot: 1,
        };
        let enemy_seat = SeatId {
            team: TeamSide::Enemy,
            slot: 0,
        };
        let base_combatants = vec![
            PublicCombatant {
                seat: human_seat,
                school: School::Fire,
                gear: Default::default(),
                hp: 900,
                max_hp: 1000,
                white_pips: 2,
                power_pips: 1,
                hand_count: 5,
                stun_rounds: 0,
                charms: Vec::new(),
                wards: Vec::new(),
            },
            PublicCombatant {
                seat: companion_seat,
                school: School::Balance,
                gear: Default::default(),
                hp: 900,
                max_hp: 1000,
                white_pips: 1,
                power_pips: 0,
                hand_count: 3,
                stun_rounds: 0,
                charms: Vec::new(),
                wards: Vec::new(),
            },
            PublicCombatant {
                seat: enemy_seat,
                school: School::Ice,
                gear: Default::default(),
                hp: 1200,
                max_hp: 1200,
                white_pips: 2,
                power_pips: 1,
                hand_count: 5,
                stun_rounds: 0,
                charms: Vec::new(),
                wards: vec![HangingEffect {
                    spell_id: wdt_model::SpellId(118),
                    source_kind: wdt_model::SpellSourceKind::Trained,
                    school: School::Universal,
                    value_bp: 7_000,
                    kind: HangingEffectKind::Trap,
                    remaining: None,
                    prism_to: None,
                    charges: 0,
                }],
            },
        ];

        // Holds 0-pip Wand Hit (266, 25 dmg) + Balanceblade (93) + Tower Shield (96).
        let buff_view = BotView {
            observer: companion_seat,
            round: 2,
            first_team: TeamSide::Player,
            globals: Vec::new(),
            combatants: base_combatants.clone(),
            observer_hand: vec![
                wdt_model::SpellId(266),
                wdt_model::SpellId(93),
                wdt_model::SpellId(96),
            ],
            observer_hand_source: vec![
                wdt_model::SpellSourceKind::ItemCard,
                wdt_model::SpellSourceKind::Trained,
                wdt_model::SpellSourceKind::Trained,
            ],
            observer_sideboard: Vec::new(),
            observer_draw_counts: BTreeMap::new(),
        };
        let plans = choose_companion_plans(
            &[buff_view],
            human_seat,
            &spells,
            SearchConfig {
                difficulty: crate::AiDifficulty::Grandmaster,
                ..SearchConfig::default()
            },
        );
        assert_eq!(plans.len(), 1);
        assert_ne!(
            plans[0].1.action,
            CastOrPass::Cast {
                hand_index: 0,
                target: TargetChoice::Seat(enemy_seat),
            }
        );
        assert!(matches!(
            plans[0].1.action,
            CastOrPass::Cast {
                hand_index: 1 | 2,
                target: TargetChoice::Seat(seat),
            } if seat == human_seat
        ));

        // Even when holding ONLY the 0-pip 25-dmg wand, companion passes rather than breaking Feint.
        let wand_only_view = BotView {
            observer: companion_seat,
            round: 2,
            first_team: TeamSide::Player,
            globals: Vec::new(),
            combatants: base_combatants,
            observer_hand: vec![wdt_model::SpellId(266)],
            observer_hand_source: vec![wdt_model::SpellSourceKind::ItemCard],
            observer_sideboard: Vec::new(),
            observer_draw_counts: BTreeMap::new(),
        };
        let wand_plans = choose_companion_plans(
            &[wand_only_view],
            human_seat,
            &spells,
            SearchConfig {
                difficulty: crate::AiDifficulty::Grandmaster,
                ..SearchConfig::default()
            },
        );
        assert_eq!(wand_plans.len(), 1);
        assert_eq!(wand_plans[0].1.action, CastOrPass::Pass);
    }

    #[test]
    fn companion_never_generates_plan_for_human_seat() {
        let spells = SpellCatalog::embedded();
        let human_seat = SeatId {
            team: TeamSide::Player,
            slot: 0,
        };
        let companion_seat = SeatId {
            team: TeamSide::Player,
            slot: 1,
        };
        let enemy_seat = SeatId {
            team: TeamSide::Enemy,
            slot: 0,
        };
        let combatants = vec![
            PublicCombatant {
                seat: human_seat,
                school: School::Fire,
                gear: Default::default(),
                hp: 800,
                max_hp: 800,
                white_pips: 2,
                power_pips: 1,
                hand_count: 1,
                stun_rounds: 0,
                charms: Vec::new(),
                wards: Vec::new(),
            },
            PublicCombatant {
                seat: companion_seat,
                school: School::Balance,
                gear: Default::default(),
                hp: 800,
                max_hp: 800,
                white_pips: 1,
                power_pips: 0,
                hand_count: 1,
                stun_rounds: 0,
                charms: Vec::new(),
                wards: Vec::new(),
            },
            PublicCombatant {
                seat: enemy_seat,
                school: School::Ice,
                gear: Default::default(),
                hp: 900,
                max_hp: 900,
                white_pips: 1,
                power_pips: 0,
                hand_count: 4,
                stun_rounds: 0,
                charms: Vec::new(),
                wards: Vec::new(),
            },
        ];
        let human_view = BotView {
            observer: human_seat,
            round: 1,
            first_team: TeamSide::Player,
            globals: Vec::new(),
            combatants: combatants.clone(),
            observer_hand: vec![wdt_model::SpellId(34)],
            observer_hand_source: vec![wdt_model::SpellSourceKind::Trained],
            observer_sideboard: Vec::new(),
            observer_draw_counts: BTreeMap::new(),
        };
        let companion_view = BotView {
            observer: companion_seat,
            round: 1,
            first_team: TeamSide::Player,
            globals: Vec::new(),
            combatants,
            observer_hand: vec![wdt_model::SpellId(93)],
            observer_hand_source: vec![wdt_model::SpellSourceKind::Trained],
            observer_sideboard: Vec::new(),
            observer_draw_counts: BTreeMap::new(),
        };
        let plans = choose_companion_plans(
            &[human_view, companion_view],
            human_seat,
            &spells,
            SearchConfig::default(),
        );
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].0, companion_seat);
        assert!(plans.iter().all(|(seat, _)| *seat != human_seat));
    }
}
