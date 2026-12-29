// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;

use serde_json::Value;
use wdt_core::lifo::{DedupKey, HitInput, resolve_hit};
use wdt_core::pips::{PipPool, can_cast_x, effective_pips, spend_all_pips, spend_pips};
use wdt_core::types::{
    CastOrPass, CombatantState, DuelSetup, GlobalEffect, HangingEffect, HangingEffectKind,
    ResolutionEvent, SeatId, TargetChoice, TeamSide,
};
use wdt_core::{
    BotView, DuelPhase, DuelState, ResolutionStepKind, WDPos, apply_damage_pipeline,
    estimate_damage_range,
};
use wdt_model::{
    CharmKind, EffectAtom, GearCatalog, GearStats, GlobalKind, PipCost, School, SpellCatalog,
    SpellDef, SpellId, SpellSourceKind, TargetKind, WardKind,
};

fn fixture(id: &str) -> Value {
    let root: Value =
        serde_json::from_str(include_str!("../../../tests/differential/probes.json")).unwrap();
    root["probes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|probe| probe["id"] == id)
        .unwrap()
        .clone()
}

fn effect(
    school: School,
    value_bp: i32,
    kind: HangingEffectKind,
    id: u16,
    source: SpellSourceKind,
) -> HangingEffect {
    HangingEffect {
        spell_id: SpellId(id),
        source_kind: source,
        school,
        value_bp,
        kind,
        remaining: None,
        prism_to: None,
        charges: 0,
    }
}

fn hit(
    base: u16,
    school: School,
    gear: &GearStats,
    wards: &mut Vec<HangingEffect>,
    is_drain: bool,
) -> wdt_core::HitResult {
    resolve_hit(
        HitInput {
            base,
            initial_school: school,
            caster_gear: gear,
            target_gear: gear,
            global: None,
            is_drain,
        },
        &mut vec![],
        wards,
    )
}

fn combatant(seat: SeatId, school: School) -> CombatantState {
    CombatantState {
        seat,
        school,
        hp: 1000,
        max_hp: 1000,
        gear: GearStats::default(),
        white_pips: 1,
        power_pips: 0,
        hand: vec![],
        hand_source: vec![],
        charms: vec![],
        wards: vec![],
        over_time: vec![],
        stun_rounds: 0,
        stun_immune: false,
        draw_pile: vec![],
        sideboard: vec![],
        discard_pile: vec![],
        spent_tc_pile: vec![],
        minion_owner: None,
    }
}

fn spell_def(
    id: u16,
    school: School,
    pip_cost: PipCost,
    base_accuracy: u8,
    target_kind: TargetKind,
    effects: Vec<EffectAtom>,
) -> SpellDef {
    let slug = format!("probe_spell_{id}");
    SpellDef {
        id: SpellId(id),
        slug: slug.clone(),
        school,
        source_kind: SpellSourceKind::Trained,
        pip_cost,
        base_accuracy,
        target_kind,
        max_copies: 4,
        required_level: 1,
        training_point_cost: 0,
        effects,
        sprite_slug: slug,
    }
}

fn tc_spell_def(
    id: u16,
    school: School,
    pip_cost: PipCost,
    base_accuracy: u8,
    target_kind: TargetKind,
    effects: Vec<EffectAtom>,
) -> SpellDef {
    SpellDef {
        source_kind: SpellSourceKind::TreasureCard,
        ..spell_def(id, school, pip_cost, base_accuracy, target_kind, effects)
    }
}

fn empty_gear() -> GearCatalog {
    GearCatalog {
        decks: vec![],
        gear_presets: vec![],
        minions: vec![],
        companions: vec![],
    }
}

#[test]
fn p01_pip_cap_7_upgrade() {
    let _ = fixture("p01_pip_cap_7_upgrade");
    let mut pool = PipPool { white: 1, power: 6 };
    pool.grant_power_pip();
    assert_eq!(pool, PipPool { white: 0, power: 7 });
}

#[test]
fn p02_pip_same_school_odd_overpay() {
    let _ = fixture("p02_pip_same_school_odd_overpay");
    let mut pool = PipPool { white: 0, power: 3 };
    assert_eq!(spend_pips(&mut pool, 5, true).unwrap().power, 3);
    assert_eq!(pool.power, 0);
}

#[test]
fn p03_pip_off_school_prefers_white() {
    let _ = fixture("p03_pip_off_school_prefers_white");
    let mut pool = PipPool { white: 2, power: 3 };
    spend_pips(&mut pool, 4, false).unwrap();
    assert_eq!(pool, PipPool { white: 0, power: 1 });
}

#[test]
fn p04_x_pip_on_vs_off_school() {
    let _ = fixture("p04_x_pip_on_vs_off_school");
    let pool = PipPool { white: 1, power: 2 };
    assert_eq!(effective_pips(pool, true), 5);
    assert_eq!(effective_pips(pool, false), 3);
    assert!(can_cast_x(pool));
    assert_eq!(spend_all_pips(&mut PipPool { white: 0, power: 0 }), None);
}

#[test]
fn p05_fizzle_keeps_pips_and_wards() {
    let _ = fixture("p05_fizzle_keeps_pips_and_wards");
    let player = SeatId {
        team: TeamSide::Player,
        slot: 0,
    };
    let enemy = SeatId {
        team: TeamSide::Enemy,
        slot: 0,
    };
    let spells = SpellCatalog {
        spells: vec![spell_def(
            501,
            School::Fire,
            PipCost::Fixed(5),
            0,
            TargetKind::SingleEnemy,
            vec![EffectAtom::Damage {
                school: School::Fire,
                min: 300,
                max: 300,
                per_pip: None,
            }],
        )],
    };
    let mut p = combatant(player, School::Fire);
    p.white_pips = 5;
    p.power_pips = 0;
    p.hand = vec![SpellId(501)];
    p.charms.push(effect(
        School::Fire,
        3500,
        HangingEffectKind::Charm,
        84,
        SpellSourceKind::Trained,
    ));

    let mut e = combatant(enemy, School::Ice);
    e.wards.push(effect(
        School::Universal,
        -5000,
        HangingEffectKind::Shield,
        96,
        SpellSourceKind::Trained,
    ));
    e.wards.push(effect(
        School::Fire,
        2500,
        HangingEffectKind::Trap,
        116,
        SpellSourceKind::Trained,
    ));

    let gear = empty_gear();
    let mut state = DuelState::new(
        DuelSetup {
            seed: 42,
            first_team: TeamSide::Player,
            combatants: vec![p, e],
        },
        &spells,
        &gear,
    )
    .unwrap();

    let events = state
        .submit_round_plans(
            vec![
                (
                    player,
                    CastOrPass::Cast {
                        hand_index: 0,
                        target: TargetChoice::Seat(enemy),
                    },
                ),
                (enemy, CastOrPass::Pass),
            ],
            &spells,
            &gear,
        )
        .unwrap();

    assert!(events.contains(&ResolutionEvent::SpellFizzled { seat: player }));
    // Player kept all 5 pips on fizzle (+1 white pip granted for Round 2 = 6 total, NOT 1).
    assert_eq!(state.combatants[0].white_pips, 6);
    assert_eq!(state.combatants[0].power_pips, 0);
    // Damage blade and both enemy wards remain untouched.
    assert_eq!(state.combatants[0].charms.len(), 1);
    assert_eq!(state.combatants[1].wards.len(), 2);
    assert_eq!(state.combatants[1].hp, 1000);
    // Normal fizzled card returns to draw_pile (not discard_pile) and is redrawn on Round 2.
    assert!(state.combatants[0].discard_pile.is_empty());
    assert!(state.combatants[0].spent_tc_pile.is_empty());
    assert!(
        state.combatants[0].hand.contains(&SpellId(501))
            || state.combatants[0].draw_pile.contains(&SpellId(501))
    );
}

#[test]
fn p06_fizzle_tc_returns_sideboard() {
    let _ = fixture("p06_fizzle_tc_returns_sideboard");
    let player = SeatId {
        team: TeamSide::Player,
        slot: 0,
    };
    let enemy = SeatId {
        team: TeamSide::Enemy,
        slot: 0,
    };
    let spells = SpellCatalog {
        spells: vec![tc_spell_def(
            502,
            School::Fire,
            PipCost::Fixed(2),
            0,
            TargetKind::SingleEnemy,
            vec![EffectAtom::Damage {
                school: School::Fire,
                min: 200,
                max: 200,
                per_pip: None,
            }],
        )],
    };
    let mut p = combatant(player, School::Fire);
    p.white_pips = 2;
    p.hand = vec![SpellId(502)];
    let e = combatant(enemy, School::Ice);
    let gear = empty_gear();
    let mut state = DuelState::new(
        DuelSetup {
            seed: 7,
            first_team: TeamSide::Player,
            combatants: vec![p, e],
        },
        &spells,
        &gear,
    )
    .unwrap();

    let events = state
        .submit_round_plans(
            vec![
                (
                    player,
                    CastOrPass::Cast {
                        hand_index: 0,
                        target: TargetChoice::Seat(enemy),
                    },
                ),
                (enemy, CastOrPass::Pass),
            ],
            &spells,
            &gear,
        )
        .unwrap();

    assert!(events.contains(&ResolutionEvent::SpellFizzled { seat: player }));
    assert_eq!(state.combatants[0].sideboard, vec![SpellId(502)]);
    assert!(state.combatants[0].hand.is_empty());
    assert!(state.combatants[0].draw_pile.is_empty());
    assert!(state.combatants[0].discard_pile.is_empty());
    assert!(state.combatants[0].spent_tc_pile.is_empty());
    // Kept 2 pips + 1 round-2 pip = 3 white pips.
    assert_eq!(state.combatants[0].white_pips, 3);
}

#[test]
fn p07_acc_debuff_consumed_on_fizzle() {
    let _ = fixture("p07_acc_debuff_consumed_on_fizzle");
    let player = SeatId {
        team: TeamSide::Player,
        slot: 0,
    };
    let enemy = SeatId {
        team: TeamSide::Enemy,
        slot: 0,
    };
    let spells = SpellCatalog {
        spells: vec![spell_def(
            503,
            School::Fire,
            PipCost::Fixed(1),
            40,
            TargetKind::SingleEnemy,
            vec![EffectAtom::Damage {
                school: School::Fire,
                min: 100,
                max: 100,
                per_pip: None,
            }],
        )],
    };
    let mut p = combatant(player, School::Fire);
    p.white_pips = 1;
    p.hand = vec![SpellId(503)];
    // Damage blade must survive fizzle; Black Mantle (-45%) makes 40 - 45 -> 0% acc and MUST be consumed.
    p.charms.push(effect(
        School::Fire,
        3500,
        HangingEffectKind::Charm,
        84,
        SpellSourceKind::Trained,
    ));
    p.charms.push(effect(
        School::Universal,
        -4500,
        HangingEffectKind::Accuracy,
        92,
        SpellSourceKind::Trained,
    ));
    let e = combatant(enemy, School::Ice);
    let gear = empty_gear();
    let mut state = DuelState::new(
        DuelSetup {
            seed: 99,
            first_team: TeamSide::Player,
            combatants: vec![p, e],
        },
        &spells,
        &gear,
    )
    .unwrap();

    let events = state
        .submit_round_plans(
            vec![
                (
                    player,
                    CastOrPass::Cast {
                        hand_index: 0,
                        target: TargetChoice::Seat(enemy),
                    },
                ),
                (enemy, CastOrPass::Pass),
            ],
            &spells,
            &gear,
        )
        .unwrap();

    assert!(events.contains(&ResolutionEvent::SpellFizzled { seat: player }));
    assert_eq!(
        state.combatants[0]
            .charms
            .iter()
            .filter(|c| c.kind == HangingEffectKind::Accuracy)
            .count(),
        0
    );
    assert_eq!(
        state.combatants[0]
            .charms
            .iter()
            .filter(|c| c.kind == HangingEffectKind::Charm)
            .count(),
        1
    );
    assert_eq!(state.combatants[1].hp, 1000);
}

#[test]
fn p08_dedup_same_source_same_value() {
    let _ = fixture("p08_dedup_same_source_same_value");
    let key = DedupKey {
        spell_id: SpellId(1),
        source_kind: SpellSourceKind::Trained,
        value_bp: 3500,
    };
    assert_eq!(apply_damage_pipeline(100, [key, key]), 135);
}

#[test]
fn p09_stack_cross_source_feint_3x() {
    let _ = fixture("p09_stack_cross_source_feint_3x");
    let keys = [
        DedupKey {
            spell_id: SpellId(1),
            source_kind: SpellSourceKind::Trained,
            value_bp: 7000,
        },
        DedupKey {
            spell_id: SpellId(2),
            source_kind: SpellSourceKind::TreasureCard,
            value_bp: 7500,
        },
        DedupKey {
            spell_id: SpellId(3),
            source_kind: SpellSourceKind::Trained,
            value_bp: 3000,
        },
    ];
    assert_eq!(apply_damage_pipeline(100, keys), 386);
}

#[test]
fn p10_stack_same_source_diff_value() {
    let _ = fixture("p10_stack_same_source_diff_value");
    let keys = [
        DedupKey {
            spell_id: SpellId(1),
            source_kind: SpellSourceKind::Trained,
            value_bp: 3500,
        },
        DedupKey {
            spell_id: SpellId(1),
            source_kind: SpellSourceKind::Trained,
            value_bp: 4000,
        },
    ];
    assert_eq!(apply_damage_pipeline(100, keys), 189);
}

#[test]
fn p11_intermediate_trunc_rounding() {
    let _ = fixture("p11_intermediate_trunc_rounding");
    let keys = [
        DedupKey {
            spell_id: SpellId(1),
            source_kind: SpellSourceKind::Trained,
            value_bp: 3333,
        },
        DedupKey {
            spell_id: SpellId(2),
            source_kind: SpellSourceKind::Trained,
            value_bp: 3333,
        },
    ];
    assert_eq!(apply_damage_pipeline(101, keys), 178);
}

#[test]
fn p12_prism_sandwich_double_trap() {
    let _ = fixture("p12_prism_sandwich_double_trap");
    let gear = GearStats::default();
    let mut wards = vec![
        effect(
            School::Ice,
            5000,
            HangingEffectKind::Trap,
            1,
            SpellSourceKind::Trained,
        ),
        HangingEffect {
            prism_to: Some(School::Ice),
            ..effect(
                School::Fire,
                0,
                HangingEffectKind::Prism,
                2,
                SpellSourceKind::Trained,
            )
        },
        effect(
            School::Fire,
            5000,
            HangingEffectKind::Trap,
            3,
            SpellSourceKind::Trained,
        ),
    ];
    let result = hit(100, School::Fire, &gear, &mut wards, false);
    assert_eq!(result.final_school, School::Ice);
    assert_eq!(result.damage, 225);
    assert!(wards.is_empty());
}

#[test]
fn p13_prism_wrong_order_skips_trap() {
    let _ = fixture("p13_prism_wrong_order_skips_trap");
    let gear = GearStats::default();
    let mut wards = vec![
        HangingEffect {
            prism_to: Some(School::Ice),
            ..effect(
                School::Fire,
                0,
                HangingEffectKind::Prism,
                1,
                SpellSourceKind::Trained,
            )
        },
        effect(
            School::Ice,
            5000,
            HangingEffectKind::Trap,
            2,
            SpellSourceKind::Trained,
        ),
    ];
    let result = hit(100, School::Fire, &gear, &mut wards, false);
    assert_eq!(result.final_school, School::Ice);
    assert_eq!(result.damage, 100);
    assert_eq!(wards.len(), 1);
}

#[test]
fn p14_prism_bypasses_earlier_shield() {
    let _ = fixture("p14_prism_bypasses_earlier_shield");
    let gear = GearStats::default();
    let mut wards = vec![
        effect(
            School::Fire,
            -5000,
            HangingEffectKind::Shield,
            1,
            SpellSourceKind::Trained,
        ),
        HangingEffect {
            prism_to: Some(School::Ice),
            ..effect(
                School::Fire,
                0,
                HangingEffectKind::Prism,
                2,
                SpellSourceKind::Trained,
            )
        },
    ];
    let result = hit(100, School::Fire, &gear, &mut wards, false);
    assert_eq!(result.final_school, School::Ice);
    assert_eq!(result.damage, 100);
    assert_eq!(wards.len(), 1);
}

#[test]
fn p15_dot_initial_breaks_shield_ticks_ignore() {
    let _ = fixture("p15_dot_initial_breaks_shield_ticks_ignore");
    let player = SeatId {
        team: TeamSide::Player,
        slot: 0,
    };
    let enemy = SeatId {
        team: TeamSide::Enemy,
        slot: 0,
    };
    let spells = SpellCatalog {
        spells: vec![spell_def(
            515,
            School::Fire,
            PipCost::Fixed(2),
            100,
            TargetKind::SingleEnemy,
            vec![EffectAtom::Dot {
                school: School::Fire,
                initial_min: 100,
                initial_max: 100,
                tick_total: 300,
                rounds: 3,
                per_pip_tick_total: None,
            }],
        )],
    };
    let mut p = combatant(player, School::Fire);
    p.white_pips = 2;
    p.hand = vec![SpellId(515)];
    let mut e = combatant(enemy, School::Ice);
    e.wards.push(effect(
        School::Fire,
        -6000,
        HangingEffectKind::Shield,
        901,
        SpellSourceKind::Trained,
    ));
    let gear = empty_gear();
    let mut state = DuelState::new(
        DuelSetup {
            seed: 15,
            first_team: TeamSide::Player,
            combatants: vec![p, e],
        },
        &spells,
        &gear,
    )
    .unwrap();

    // Round 1: initial 100 hits -60% shield -> 40 damage, breaks shield.
    let ev1 = state
        .submit_round_plans(
            vec![
                (
                    player,
                    CastOrPass::Cast {
                        hand_index: 0,
                        target: TargetChoice::Seat(enemy),
                    },
                ),
                (enemy, CastOrPass::Pass),
            ],
            &spells,
            &gear,
        )
        .unwrap();
    assert!(ev1.contains(&ResolutionEvent::Damage {
        source: player,
        target: enemy,
        amount: 40,
    }));
    assert_eq!(state.combatants[1].hp, 960);
    assert!(state.combatants[1].wards.is_empty());

    // Place a fresh -60% shield before ticks; subsequent DoT ticks MUST ignore shields.
    state.combatants[1].wards.push(effect(
        School::Fire,
        -6000,
        HangingEffectKind::Shield,
        902,
        SpellSourceKind::Trained,
    ));

    for expected_hp in [860u16, 760, 660] {
        let ev = state
            .submit_round_plans(
                vec![(player, CastOrPass::Pass), (enemy, CastOrPass::Pass)],
                &spells,
                &gear,
            )
            .unwrap();
        assert!(ev.contains(&ResolutionEvent::OverTimeTick {
            source: player,
            target: enemy,
            amount: 100,
            is_heal: false,
        }));
        assert_eq!(state.combatants[1].hp, expected_hp);
        assert_eq!(state.combatants[1].wards.len(), 1);
    }
    assert!(state.combatants[1].over_time.is_empty());
}

#[test]
fn p16_pure_dot_tick1_consumes_ward() {
    let _ = fixture("p16_pure_dot_tick1_consumes_ward");
    let player = SeatId {
        team: TeamSide::Player,
        slot: 0,
    };
    let enemy = SeatId {
        team: TeamSide::Enemy,
        slot: 0,
    };
    let spells = SpellCatalog {
        spells: vec![spell_def(
            516,
            School::Fire,
            PipCost::Fixed(2),
            100,
            TargetKind::SingleEnemy,
            vec![EffectAtom::Dot {
                school: School::Fire,
                initial_min: 0,
                initial_max: 0,
                tick_total: 300,
                rounds: 3,
                per_pip_tick_total: None,
            }],
        )],
    };
    let mut p = combatant(player, School::Fire);
    p.white_pips = 2;
    p.hand = vec![SpellId(516)];
    let mut e = combatant(enemy, School::Ice);
    e.wards.push(effect(
        School::Fire,
        5000,
        HangingEffectKind::Trap,
        911,
        SpellSourceKind::Trained,
    ));
    let gear = empty_gear();
    let mut state = DuelState::new(
        DuelSetup {
            seed: 16,
            first_team: TeamSide::Player,
            combatants: vec![p, e],
        },
        &spells,
        &gear,
    )
    .unwrap();

    // Round 1: pure DoT does NOT damage or consume trap on cast.
    state
        .submit_round_plans(
            vec![
                (
                    player,
                    CastOrPass::Cast {
                        hand_index: 0,
                        target: TargetChoice::Seat(enemy),
                    },
                ),
                (enemy, CastOrPass::Pass),
            ],
            &spells,
            &gear,
        )
        .unwrap();
    assert_eq!(state.combatants[1].hp, 1000);
    assert_eq!(state.combatants[1].wards.len(), 1);

    // Round 2 (Tick 1): consumes +50% trap -> deals 150.
    let ev2 = state
        .submit_round_plans(
            vec![(player, CastOrPass::Pass), (enemy, CastOrPass::Pass)],
            &spells,
            &gear,
        )
        .unwrap();
    assert!(ev2.contains(&ResolutionEvent::OverTimeTick {
        source: player,
        target: enemy,
        amount: 150,
        is_heal: false,
    }));
    assert_eq!(state.combatants[1].hp, 850);
    assert!(state.combatants[1].wards.is_empty());

    // Place a fresh +50% trap; Ticks 2 and 3 MUST ignore it and deal 100 each.
    state.combatants[1].wards.push(effect(
        School::Fire,
        5000,
        HangingEffectKind::Trap,
        912,
        SpellSourceKind::Trained,
    ));

    for expected_hp in [750u16, 650] {
        let ev = state
            .submit_round_plans(
                vec![(player, CastOrPass::Pass), (enemy, CastOrPass::Pass)],
                &spells,
                &gear,
            )
            .unwrap();
        assert!(ev.contains(&ResolutionEvent::OverTimeTick {
            source: player,
            target: enemy,
            amount: 100,
            is_heal: false,
        }));
        assert_eq!(state.combatants[1].hp, expected_hp);
        assert_eq!(state.combatants[1].wards.len(), 1);
    }
    assert!(state.combatants[1].over_time.is_empty());
}

#[test]
fn p17_drain_bypasses_absorb_and_uses_prism() {
    let _ = fixture("p17_drain_bypasses_absorb_and_uses_prism");
    let gear = GearStats::default();
    let mut wards = vec![effect(
        School::Universal,
        0,
        HangingEffectKind::Absorb,
        1,
        SpellSourceKind::Trained,
    )];
    wards[0].remaining = Some(100);
    let result = hit(100, School::Fire, &gear, &mut wards, true);
    assert_eq!(result.damage, 100);
    assert_eq!(wards[0].remaining, Some(100));
}

#[test]
fn p18_drain_heal_modifier_boundary() {
    let _ = fixture("p18_drain_heal_modifier_boundary");
    let player = SeatId {
        team: TeamSide::Player,
        slot: 0,
    };
    let enemy = SeatId {
        team: TeamSide::Enemy,
        slot: 0,
    };
    let spells = SpellCatalog {
        spells: vec![
            spell_def(
                518,
                School::Death,
                PipCost::Fixed(0),
                100,
                TargetKind::SingleEnemy,
                vec![EffectAtom::Drain {
                    school: School::Death,
                    min: 100,
                    max: 100,
                    drain_pct: 50,
                }],
            ),
            spell_def(
                519,
                School::Death,
                PipCost::Fixed(0),
                100,
                TargetKind::SelfOnly,
                vec![EffectAtom::Heal { min: 100, max: 100 }],
            ),
        ],
    };
    let mut p = combatant(player, School::Death);
    p.hp = 500;
    p.max_hp = 1000;
    p.gear.outgoing_heal_pct = 40;
    p.gear.incoming_heal_pct = 20;
    p.hand = vec![SpellId(518), SpellId(519)];
    p.charms.push(effect(
        School::Universal,
        3000,
        HangingEffectKind::HealModifier,
        82,
        SpellSourceKind::Trained,
    ));
    p.wards.push(effect(
        School::Universal,
        -5000,
        HangingEffectKind::HealModifier,
        80,
        SpellSourceKind::Trained,
    ));
    let e = combatant(enemy, School::Life);
    let gear = empty_gear();
    let mut state = DuelState::new(
        DuelSetup {
            seed: 18,
            first_team: TeamSide::Player,
            combatants: vec![p, e],
        },
        &spells,
        &gear,
    )
    .unwrap();
    state.globals.push(GlobalEffect {
        school: School::Universal,
        kind: GlobalKind::HealMod,
        value_bp: -6500,
        source: enemy,
    });

    // Round 1: Drain heals EXACTLY 50, ignoring Doom and Gloom, Guiding Light, Infection, and heal gear.
    state
        .submit_round_plans(
            vec![
                (
                    player,
                    CastOrPass::Cast {
                        hand_index: 0,
                        target: TargetChoice::Seat(enemy),
                    },
                ),
                (enemy, CastOrPass::Pass),
            ],
            &spells,
            &gear,
        )
        .unwrap();
    assert_eq!(state.combatants[1].hp, 900);
    assert_eq!(state.combatants[0].hp, 550);
    assert_eq!(state.combatants[0].charms.len(), 1);
    assert_eq!(state.combatants[0].wards.len(), 1);

    // Round 2: Pure heal IS modified by outgoing (+40%) -> Guiding Light (+30%) -> Doom (-65%)
    // -> Infection (-50%) -> incoming (+20%) = 37 HP, and consumes both heal modifiers.
    state
        .submit_round_plans(
            vec![
                (
                    player,
                    CastOrPass::Cast {
                        hand_index: 0,
                        target: TargetChoice::SelfSeat,
                    },
                ),
                (enemy, CastOrPass::Pass),
            ],
            &spells,
            &gear,
        )
        .unwrap();
    assert_eq!(state.combatants[0].hp, 587);
    assert!(state.combatants[0].charms.is_empty());
    assert!(state.combatants[0].wards.is_empty());
}

#[test]
fn p19_multihit_breaks_shield_and_wastes_feint() {
    let _ = fixture("p19_multihit_breaks_shield_and_wastes_feint");
    let player = SeatId {
        team: TeamSide::Player,
        slot: 0,
    };
    let enemy = SeatId {
        team: TeamSide::Enemy,
        slot: 0,
    };
    let spells = SpellCatalog {
        spells: vec![spell_def(
            171,
            School::Myth,
            PipCost::Fixed(7),
            100,
            TargetKind::SingleEnemy,
            vec![EffectAtom::MultiHit {
                hits: vec![(School::Myth, 50, 50), (School::Myth, 650, 650)],
            }],
        )],
    };
    let gear = empty_gear();

    // Case A: Shield + Feint are BOTH eaten by hit 1 (50 * 0.3 = 15, * 1.7 = 25), hit 2 deals 650.
    let mut p = combatant(player, School::Myth);
    p.power_pips = 4;
    p.hand = vec![SpellId(171)];
    let mut e = combatant(enemy, School::Ice);
    e.wards.push(effect(
        School::Universal,
        7000,
        HangingEffectKind::Trap,
        118,
        SpellSourceKind::Trained,
    ));
    e.wards.push(effect(
        School::Myth,
        -7000,
        HangingEffectKind::Shield,
        107,
        SpellSourceKind::Trained,
    ));
    let mut state = DuelState::new(
        DuelSetup {
            seed: 19,
            first_team: TeamSide::Player,
            combatants: vec![p, e],
        },
        &spells,
        &gear,
    )
    .unwrap();
    let est = estimate_damage_range(
        &state.bot_view(player),
        player,
        SpellId(171),
        enemy,
        &spells,
    );
    assert_eq!((est.min_dmg, est.max_dmg), (675, 675));

    state
        .submit_round_plans(
            vec![
                (
                    player,
                    CastOrPass::Cast {
                        hand_index: 0,
                        target: TargetChoice::Seat(enemy),
                    },
                ),
                (enemy, CastOrPass::Pass),
            ],
            &spells,
            &gear,
        )
        .unwrap();
    assert_eq!(state.combatants[1].hp, 325);
    assert!(state.combatants[1].wards.is_empty());

    // Case B: Caster Myth blade (+35%) buffs BOTH hits while hit 1 breaks the -70% shield.
    let mut p2 = combatant(player, School::Myth);
    p2.power_pips = 4;
    p2.hand = vec![SpellId(171)];
    p2.charms.push(effect(
        School::Myth,
        3500,
        HangingEffectKind::Charm,
        76,
        SpellSourceKind::Trained,
    ));
    let mut e2 = combatant(enemy, School::Ice);
    e2.wards.push(effect(
        School::Myth,
        -7000,
        HangingEffectKind::Shield,
        107,
        SpellSourceKind::Trained,
    ));
    let mut state2 = DuelState::new(
        DuelSetup {
            seed: 20,
            first_team: TeamSide::Player,
            combatants: vec![p2, e2],
        },
        &spells,
        &gear,
    )
    .unwrap();
    // Hit 1: 50 * 1.35 = 67 -> * 0.3 = 20. Hit 2: 650 * 1.35 = 877. Total = 897.
    let est2 = estimate_damage_range(
        &state2.bot_view(player),
        player,
        SpellId(171),
        enemy,
        &spells,
    );
    assert_eq!((est2.min_dmg, est2.max_dmg), (897, 897));
    state2
        .submit_round_plans(
            vec![
                (
                    player,
                    CastOrPass::Cast {
                        hand_index: 0,
                        target: TargetChoice::Seat(enemy),
                    },
                ),
                (enemy, CastOrPass::Pass),
            ],
            &spells,
            &gear,
        )
        .unwrap();
    assert_eq!(state2.combatants[1].hp, 103);
    assert!(state2.combatants[0].charms.is_empty());
    assert!(state2.combatants[1].wards.is_empty());
}

#[test]
fn p20_hydra_per_head_school_matching() {
    let _ = fixture("p20_hydra_per_head_school_matching");
    let player = SeatId {
        team: TeamSide::Player,
        slot: 0,
    };
    let enemy = SeatId {
        team: TeamSide::Enemy,
        slot: 0,
    };
    let spells = SpellCatalog {
        spells: vec![spell_def(
            520,
            School::Balance,
            PipCost::Fixed(6),
            100,
            TargetKind::SingleEnemy,
            vec![EffectAtom::MultiHit {
                hits: vec![
                    (School::Fire, 100, 100),
                    (School::Ice, 100, 100),
                    (School::Storm, 100, 100),
                ],
            }],
        )],
    };
    let mut p = combatant(player, School::Balance);
    p.power_pips = 3;
    p.hand = vec![SpellId(520)];
    p.charms.push(effect(
        School::Fire,
        1000,
        HangingEffectKind::Charm,
        84,
        SpellSourceKind::Trained,
    ));
    p.charms.push(effect(
        School::Ice,
        2000,
        HangingEffectKind::Charm,
        81,
        SpellSourceKind::Trained,
    ));
    p.charms.push(effect(
        School::Storm,
        3000,
        HangingEffectKind::Charm,
        69,
        SpellSourceKind::Trained,
    ));
    // Unrelated Myth blade must survive untouched.
    p.charms.push(effect(
        School::Myth,
        3500,
        HangingEffectKind::Charm,
        76,
        SpellSourceKind::Trained,
    ));
    let e = combatant(enemy, School::Death);
    let gear = empty_gear();
    let mut state = DuelState::new(
        DuelSetup {
            seed: 20,
            first_team: TeamSide::Player,
            combatants: vec![p, e],
        },
        &spells,
        &gear,
    )
    .unwrap();

    let events = state
        .submit_round_plans(
            vec![
                (
                    player,
                    CastOrPass::Cast {
                        hand_index: 0,
                        target: TargetChoice::Seat(enemy),
                    },
                ),
                (enemy, CastOrPass::Pass),
            ],
            &spells,
            &gear,
        )
        .unwrap();
    let damages: Vec<u16> = events
        .iter()
        .filter_map(|ev| match ev {
            ResolutionEvent::Damage { amount, .. } => Some(*amount),
            _ => None,
        })
        .collect();
    assert_eq!(damages, vec![110, 120, 130]);
    assert_eq!(state.combatants[1].hp, 640);
    assert_eq!(state.combatants[0].charms.len(), 1);
    assert_eq!(state.combatants[0].charms[0].school, School::Myth);
}

#[test]
fn p21_aoe_shared_blades_independent_wards() {
    let _ = fixture("p21_aoe_shared_blades_independent_wards");
    let player = SeatId {
        team: TeamSide::Player,
        slot: 0,
    };
    let e0 = SeatId {
        team: TeamSide::Enemy,
        slot: 0,
    };
    let e1 = SeatId {
        team: TeamSide::Enemy,
        slot: 1,
    };
    let spells = SpellCatalog {
        spells: vec![spell_def(
            521,
            School::Fire,
            PipCost::Fixed(4),
            100,
            TargetKind::AllEnemies,
            vec![EffectAtom::Damage {
                school: School::Fire,
                min: 100,
                max: 100,
                per_pip: None,
            }],
        )],
    };
    let mut p = combatant(player, School::Fire);
    p.power_pips = 2;
    p.hand = vec![SpellId(521)];
    p.charms.push(effect(
        School::Fire,
        5000,
        HangingEffectKind::Charm,
        84,
        SpellSourceKind::Trained,
    ));
    let mut b0 = combatant(e0, School::Ice);
    b0.wards.push(effect(
        School::Fire,
        -5000,
        HangingEffectKind::Shield,
        117,
        SpellSourceKind::Trained,
    ));
    let b1 = combatant(e1, School::Ice);
    let gear = empty_gear();
    let mut state = DuelState::new(
        DuelSetup {
            seed: 21,
            first_team: TeamSide::Player,
            combatants: vec![p, b0, b1],
        },
        &spells,
        &gear,
    )
    .unwrap();

    let events = state
        .submit_round_plans(
            vec![
                (
                    player,
                    CastOrPass::Cast {
                        hand_index: 0,
                        target: TargetChoice::AllEnemies,
                    },
                ),
                (e0, CastOrPass::Pass),
                (e1, CastOrPass::Pass),
            ],
            &spells,
            &gear,
        )
        .unwrap();
    assert!(events.contains(&ResolutionEvent::Damage {
        source: player,
        target: e0,
        amount: 75,
    }));
    assert!(events.contains(&ResolutionEvent::Damage {
        source: player,
        target: e1,
        amount: 150,
    }));
    assert_eq!(state.combatants[1].hp, 925);
    assert_eq!(state.combatants[2].hp, 850);
    assert!(state.combatants[0].charms.is_empty());
    assert!(state.combatants[1].wards.is_empty());
}

#[test]
fn p22_dispel_consumes_pips_and_x_pips() {
    let _ = fixture("p22_dispel_consumes_pips_and_x_pips");
    let player = SeatId {
        team: TeamSide::Player,
        slot: 0,
    };
    let enemy = SeatId {
        team: TeamSide::Enemy,
        slot: 0,
    };
    let spells = SpellCatalog {
        spells: vec![
            spell_def(
                522,
                School::Balance,
                PipCost::AllPips,
                100,
                TargetKind::SingleEnemy,
                vec![EffectAtom::Damage {
                    school: School::Balance,
                    min: 100,
                    max: 100,
                    per_pip: Some(100),
                }],
            ),
            spell_def(
                523,
                School::Balance,
                PipCost::Fixed(2),
                100,
                TargetKind::SingleEnemy,
                vec![EffectAtom::AddDispel {
                    school: School::Balance,
                }],
            ),
        ],
    };
    let mut p = combatant(player, School::Balance);
    p.white_pips = 2;
    p.power_pips = 2;
    p.hand = vec![SpellId(522)];
    p.charms.push(effect(
        School::Balance,
        2500,
        HangingEffectKind::Charm,
        93,
        SpellSourceKind::Trained,
    ));
    p.charms.push(effect(
        School::Balance,
        0,
        HangingEffectKind::Dispel,
        174,
        SpellSourceKind::Trained,
    ));
    let mut e = combatant(enemy, School::Fire);
    e.white_pips = 2;
    e.hand = vec![SpellId(523)];
    e.wards.push(effect(
        School::Balance,
        3000,
        HangingEffectKind::Trap,
        113,
        SpellSourceKind::Trained,
    ));
    let gear = empty_gear();
    let mut state = DuelState::new(
        DuelSetup {
            seed: 22,
            first_team: TeamSide::Player,
            combatants: vec![p, e],
        },
        &spells,
        &gear,
    )
    .unwrap();

    // Player's X-pip spell is dispelled: spends ALL pips (white=0, power=0, then +1 white on R2),
    // strips Balance charm, leaves enemy Trap untouched, and enemy casts fresh Dispel onto Player.
    let events = state
        .submit_round_plans(
            vec![
                (
                    player,
                    CastOrPass::Cast {
                        hand_index: 0,
                        target: TargetChoice::Seat(enemy),
                    },
                ),
                (
                    enemy,
                    CastOrPass::Cast {
                        hand_index: 0,
                        target: TargetChoice::Seat(player),
                    },
                ),
            ],
            &spells,
            &gear,
        )
        .unwrap();
    assert!(events.contains(&ResolutionEvent::SpellDispelled { seat: player }));
    assert_eq!(state.combatants[0].power_pips, 0);
    assert_eq!(state.combatants[0].white_pips, 1); // 0 after X-pip dispel + 1 round-2 pip
    assert_eq!(state.combatants[0].discard_pile, vec![SpellId(522)]);
    assert_eq!(state.combatants[1].hp, 1000);
    assert_eq!(state.combatants[1].wards.len(), 1);
    // Old Dispel & Balance blade were consumed; enemy's AddDispel applied fresh Dispel onto Player.
    assert_eq!(state.combatants[0].charms.len(), 1);
    assert_eq!(
        state.combatants[0].charms[0].kind,
        HangingEffectKind::Dispel
    );
    assert!(state.combatants[1].charms.is_empty());
}

#[test]
fn p23_stun_block_minion_slot_and_dead_redirect() {
    let _ = fixture("p23_stun_block_minion_slot_and_dead_redirect");
    let a0 = SeatId {
        team: TeamSide::Player,
        slot: 0,
    };
    let a1 = SeatId {
        team: TeamSide::Player,
        slot: 1,
    };
    let b2 = SeatId {
        team: TeamSide::Enemy,
        slot: 2,
    };
    let b3 = SeatId {
        team: TeamSide::Enemy,
        slot: 3,
    };
    let spells = SpellCatalog {
        spells: vec![
            spell_def(
                150,
                School::Myth,
                PipCost::Fixed(0),
                100,
                TargetKind::SelfOnly,
                vec![EffectAtom::SummonMinion {
                    minion_template_id: "golem".into(),
                }],
            ),
            spell_def(
                530,
                School::Fire,
                PipCost::Fixed(1),
                100,
                TargetKind::SingleEnemy,
                vec![EffectAtom::Damage {
                    school: School::Fire,
                    min: 100,
                    max: 100,
                    per_pip: None,
                }],
            ),
            spell_def(
                531,
                School::Ice,
                PipCost::Fixed(0),
                100,
                TargetKind::SingleEnemy,
                vec![EffectAtom::ApplyStun { rounds: 1 }],
            ),
        ],
    };
    let mut p0 = combatant(a0, School::Myth);
    p0.hand = vec![SpellId(150)];
    p0.wards.push(HangingEffect {
        spell_id: SpellId(98),
        source_kind: SpellSourceKind::Trained,
        school: School::Universal,
        value_bp: 0,
        kind: HangingEffectKind::StunBlock,
        remaining: None,
        prism_to: None,
        charges: 2,
    });
    let mut p1 = combatant(a1, School::Fire);
    p1.white_pips = 2;
    p1.hand = vec![SpellId(530), SpellId(530)];

    let mut e2 = combatant(b2, School::Ice);
    e2.hp = 50;
    let mut e3 = combatant(b3, School::Ice);
    e3.hand = vec![SpellId(531)];

    let gear = GearCatalog::embedded();
    let mut state = DuelState::new(
        DuelSetup {
            seed: 23,
            first_team: TeamSide::Player,
            combatants: vec![p0, p1, e2, e3],
        },
        &spells,
        &gear,
    )
    .unwrap();

    // Round 1: A0 summons Golem into lowest open slot (slot 2), A1 kills B2, B3 stuns A0 (blocked -> 1 charge left).
    let ev1 = state
        .submit_round_plans(
            vec![
                (
                    a0,
                    CastOrPass::Cast {
                        hand_index: 0,
                        target: TargetChoice::SelfSeat,
                    },
                ),
                (
                    a1,
                    CastOrPass::Cast {
                        hand_index: 0,
                        target: TargetChoice::Seat(b2),
                    },
                ),
                (b2, CastOrPass::Pass),
                (
                    b3,
                    CastOrPass::Cast {
                        hand_index: 0,
                        target: TargetChoice::Seat(a0),
                    },
                ),
            ],
            &spells,
            &gear,
        )
        .unwrap();
    let expected_minion_seat = SeatId {
        team: TeamSide::Player,
        slot: 2,
    };
    assert!(ev1.contains(&ResolutionEvent::MinionSummoned {
        owner: a0,
        minion: expected_minion_seat,
    }));
    let minion = state
        .combatants
        .iter()
        .find(|c| c.seat == expected_minion_seat)
        .expect("minion occupies slot 2");
    assert_eq!(minion.minion_owner, Some(a0));
    assert_eq!(minion.hp, 120);
    assert_eq!(state.combatants[0].stun_rounds, 0);
    assert_eq!(state.combatants[0].wards[0].charges, 1);
    assert_eq!(
        state.combatants.iter().find(|c| c.seat == b2).unwrap().hp,
        0
    );

    // Round 2: A1 targets dead B2 -> redirects cleanly to lowest alive enemy seat B3.
    state
        .submit_round_plans(
            vec![
                (a0, CastOrPass::Pass),
                (
                    a1,
                    CastOrPass::Cast {
                        hand_index: 0,
                        target: TargetChoice::Seat(b2),
                    },
                ),
                (b3, CastOrPass::Pass),
            ],
            &spells,
            &gear,
        )
        .unwrap();
    assert_eq!(
        state.combatants.iter().find(|c| c.seat == b3).unwrap().hp,
        900
    );
}

#[test]
fn p24_reshuffle_and_earthquake_boundaries() {
    let _ = fixture("p24_reshuffle_and_earthquake_boundaries");
    let player = SeatId {
        team: TeamSide::Player,
        slot: 0,
    };
    let enemy = SeatId {
        team: TeamSide::Enemy,
        slot: 0,
    };
    let spells = SpellCatalog {
        spells: vec![
            spell_def(
                1,
                School::Myth,
                PipCost::Fixed(1),
                100,
                TargetKind::SingleEnemy,
                vec![EffectAtom::Damage {
                    school: School::Myth,
                    min: 50,
                    max: 50,
                    per_pip: None,
                }],
            ),
            spell_def(
                2,
                School::Myth,
                PipCost::Fixed(1),
                100,
                TargetKind::SingleEnemy,
                vec![EffectAtom::Damage {
                    school: School::Myth,
                    min: 50,
                    max: 50,
                    per_pip: None,
                }],
            ),
            spell_def(
                3,
                School::Myth,
                PipCost::Fixed(1),
                100,
                TargetKind::SingleEnemy,
                vec![EffectAtom::Damage {
                    school: School::Myth,
                    min: 50,
                    max: 50,
                    per_pip: None,
                }],
            ),
            tc_spell_def(
                4,
                School::Myth,
                PipCost::Fixed(1),
                100,
                TargetKind::SingleEnemy,
                vec![EffectAtom::Damage {
                    school: School::Myth,
                    min: 50,
                    max: 50,
                    per_pip: None,
                }],
            ),
            spell_def(
                524,
                School::Universal,
                PipCost::Fixed(4),
                100,
                TargetKind::SelfOnly,
                vec![EffectAtom::Reshuffle],
            ),
            spell_def(
                525,
                School::Myth,
                PipCost::Fixed(6),
                100,
                TargetKind::AllEnemies,
                vec![
                    EffectAtom::Damage {
                        school: School::Myth,
                        min: 310,
                        max: 310,
                        per_pip: None,
                    },
                    EffectAtom::CleanseCharms {
                        positive: true,
                        count: u8::MAX,
                    },
                    EffectAtom::CleanseCharms {
                        positive: false,
                        count: u8::MAX,
                    },
                    EffectAtom::RemoveWards {
                        positive: true,
                        count: u8::MAX,
                    },
                    EffectAtom::RemoveWards {
                        positive: false,
                        count: u8::MAX,
                    },
                ],
            ),
        ],
    };
    let mut p = combatant(player, School::Myth);
    p.white_pips = 0;
    p.power_pips = 7; // 7 power pips: 4 for off-school Reshuffle -> 3 left (6 same-school Myth pips for Earthquake!)
    p.hand = vec![
        SpellId(524),
        SpellId(525),
        SpellId(1),
        SpellId(1),
        SpellId(1),
        SpellId(1),
        SpellId(1),
    ];
    p.draw_pile = vec![SpellId(1)];
    p.discard_pile = vec![SpellId(2), SpellId(3)];
    p.spent_tc_pile = vec![SpellId(4)];

    let mut e = combatant(enemy, School::Ice);
    e.charms.push(effect(
        School::Ice,
        4000,
        HangingEffectKind::Charm,
        81,
        SpellSourceKind::Trained,
    ));
    e.charms.push(effect(
        School::Universal,
        -2500,
        HangingEffectKind::Charm,
        66,
        SpellSourceKind::Trained,
    ));
    e.wards.push(effect(
        School::Ice,
        -8000,
        HangingEffectKind::Shield,
        104,
        SpellSourceKind::Trained,
    ));
    e.wards.push(effect(
        School::Fire,
        2500,
        HangingEffectKind::Trap,
        116,
        SpellSourceKind::Trained,
    ));

    let gear = empty_gear();
    let mut state = DuelState::new(
        DuelSetup {
            seed: 24,
            first_team: TeamSide::Player,
            combatants: vec![p, e],
        },
        &spells,
        &gear,
    )
    .unwrap();

    // Round 1: Cast Reshuffle. Discards [2,3] shuffle into draw_pile [1]; TC [4] stays spent; Reshuffle stays in discard.
    state
        .submit_round_plans(
            vec![
                (
                    player,
                    CastOrPass::Cast {
                        hand_index: 0,
                        target: TargetChoice::SelfSeat,
                    },
                ),
                (enemy, CastOrPass::Pass),
            ],
            &spells,
            &gear,
        )
        .unwrap();
    assert_eq!(state.combatants[0].discard_pile, vec![SpellId(524)]);
    assert_eq!(state.combatants[0].spent_tc_pile, vec![SpellId(4)]);
    // 1 card was drawn at Round 2 start into hand[6]; together with draw_pile it must equal {1, 2, 3}.
    let mut reshuffled_pool = state.combatants[0].draw_pile.clone();
    reshuffled_pool.push(state.combatants[0].hand[6]);
    reshuffled_pool.sort_unstable();
    assert_eq!(reshuffled_pool, vec![SpellId(1), SpellId(2), SpellId(3)]);

    // Round 2: Cast Earthquake (now at hand_index 0). Deals 310 damage AND clears ALL enemy charms & wards.
    state
        .submit_round_plans(
            vec![
                (
                    player,
                    CastOrPass::Cast {
                        hand_index: 0,
                        target: TargetChoice::AllEnemies,
                    },
                ),
                (enemy, CastOrPass::Pass),
            ],
            &spells,
            &gear,
        )
        .unwrap();
    assert_eq!(state.combatants[1].hp, 690);
    assert!(state.combatants[1].charms.is_empty());
    assert!(state.combatants[1].wards.is_empty());
}

#[test]
fn bot_view_hides_mutating_private_state() {
    let player = SeatId {
        team: TeamSide::Player,
        slot: 0,
    };
    let enemy = SeatId {
        team: TeamSide::Enemy,
        slot: 0,
    };
    let mut setup = DuelSetup {
        seed: 13,
        first_team: TeamSide::Player,
        combatants: vec![
            combatant(player, School::Fire),
            combatant(enemy, School::Ice),
        ],
    };
    setup.combatants[0].hand = vec![SpellId(10), SpellId(11)];
    setup.combatants[0].sideboard = vec![SpellId(189), SpellId(194)];
    setup.combatants[0].draw_pile = vec![SpellId(12), SpellId(13)];
    setup.combatants[1].hand = vec![SpellId(1), SpellId(2)];
    setup.combatants[1].draw_pile.push(SpellId(2));
    setup.combatants[1].sideboard.push(SpellId(3));

    let spells = SpellCatalog { spells: vec![] };
    let gear = empty_gear();
    let state = DuelState::new(setup.clone(), &spells, &gear).unwrap();
    let view_before = state.bot_view(player);
    assert_eq!(view_before.observer_hand, vec![SpellId(10), SpellId(11)]);
    assert_eq!(
        view_before.observer_sideboard,
        vec![SpellId(189), SpellId(194)]
    );
    assert_eq!(
        view_before.observer_draw_counts,
        BTreeMap::from([(SpellId(12), 1), (SpellId(13), 1)])
    );
    let before = serde_json::to_vec(&view_before).unwrap();

    // Mutate opponent private state (keeping public hand_count identical), PRNG seed,
    // and observer's own draw_pile/sideboard order.
    setup.seed = 99;
    setup.combatants[0].draw_pile = vec![SpellId(13), SpellId(12)];
    setup.combatants[0].sideboard = vec![SpellId(194), SpellId(189)];
    setup.combatants[1].hand = vec![SpellId(9), SpellId(8)];
    setup.combatants[1].draw_pile = vec![SpellId(7), SpellId(6)];
    setup.combatants[1].sideboard = vec![SpellId(5), SpellId(4)];
    let changed = DuelState::new(setup, &spells, &gear).unwrap();
    let after = serde_json::to_vec(&changed.bot_view(player)).unwrap();
    assert_eq!(before, after);
}

#[test]
fn masked_wdpos_rejects_private_fields() {
    let view = BotView {
        observer: SeatId {
            team: TeamSide::Player,
            slot: 0,
        },
        round: 1,
        first_team: TeamSide::Player,
        globals: vec![],
        combatants: vec![],
        observer_hand: vec![SpellId(34)],
        observer_hand_source: vec![SpellSourceKind::Trained],
        observer_sideboard: vec![SpellId(189)],
        observer_draw_counts: BTreeMap::from([(SpellId(34), 2)]),
    };
    let line = WDPos::Masked(view.clone()).encode().unwrap();
    assert_eq!(WDPos::parse_masked_strict(&line).unwrap(), view);
    let leaked = line.replace("\"round\":1", "\"round\":1,\"seed\":42");
    assert!(WDPos::parse_masked_strict(&leaked).is_err());
    let leaked_draw = line.replace("\"round\":1", "\"round\":1,\"draw_pile\":[]");
    assert!(WDPos::parse_masked_strict(&leaked_draw).is_err());
}

#[test]
fn traced_round_matches_untraced_identically() {
    let a0 = SeatId {
        team: TeamSide::Player,
        slot: 0,
    };
    let b0 = SeatId {
        team: TeamSide::Enemy,
        slot: 0,
    };
    let spells = SpellCatalog {
        spells: vec![
            spell_def(
                601,
                School::Fire,
                PipCost::Fixed(1),
                85,
                TargetKind::SingleEnemy,
                vec![EffectAtom::Damage {
                    school: School::Fire,
                    min: 100,
                    max: 150,
                    per_pip: None,
                }],
            ),
            spell_def(
                602,
                School::Ice,
                PipCost::Fixed(1),
                80,
                TargetKind::SingleEnemy,
                vec![EffectAtom::Damage {
                    school: School::Ice,
                    min: 80,
                    max: 120,
                    per_pip: None,
                }],
            ),
            spell_def(
                603,
                School::Fire,
                PipCost::Fixed(2),
                100,
                TargetKind::SingleEnemy,
                vec![EffectAtom::Dot {
                    school: School::Fire,
                    initial_min: 40,
                    initial_max: 40,
                    tick_total: 120,
                    rounds: 2,
                    per_pip_tick_total: None,
                }],
            ),
        ],
    };
    let mut p = combatant(a0, School::Fire);
    p.white_pips = 4;
    p.hand = vec![SpellId(601), SpellId(603)];
    p.draw_pile = vec![SpellId(601)];
    let mut e = combatant(b0, School::Ice);
    e.white_pips = 4;
    e.hand = vec![SpellId(602)];
    e.draw_pile = vec![SpellId(602)];

    let gear = GearCatalog::embedded();
    let mut state_untraced = DuelState::new(
        DuelSetup {
            seed: 20261229,
            first_team: TeamSide::Player,
            combatants: vec![p, e],
        },
        &spells,
        &gear,
    )
    .unwrap();
    let mut state_traced = state_untraced.clone();

    let round1_plans = vec![
        (
            a0,
            CastOrPass::Cast {
                hand_index: 1,
                target: TargetChoice::Seat(b0),
            },
        ),
        (
            b0,
            CastOrPass::Cast {
                hand_index: 0,
                target: TargetChoice::Seat(a0),
            },
        ),
    ];
    let events1 = state_untraced
        .submit_round_plans(round1_plans.clone(), &spells, &gear)
        .unwrap();
    let trace1 = state_traced
        .submit_round_plans_traced(round1_plans, &spells, &gear)
        .unwrap();
    assert_eq!(state_traced, state_untraced);
    assert_eq!(trace1.events, events1);
    let flattened1: Vec<ResolutionEvent> = trace1
        .steps
        .iter()
        .flat_map(|s| s.events.iter().cloned())
        .collect();
    assert_eq!(flattened1, trace1.events);
    assert_eq!(trace1.steps.last().unwrap().post_step_state, state_traced);

    let round2_plans = vec![
        (
            a0,
            CastOrPass::Cast {
                hand_index: 0,
                target: TargetChoice::Seat(b0),
            },
        ),
        (b0, CastOrPass::Pass),
    ];
    let events2 = state_untraced
        .submit_round_plans(round2_plans.clone(), &spells, &gear)
        .unwrap();
    let trace2 = state_traced
        .submit_round_plans_traced(round2_plans, &spells, &gear)
        .unwrap();
    assert_eq!(state_traced, state_untraced);
    assert_eq!(trace2.events, events2);
    assert!(
        trace2.steps[0]
            .events
            .contains(&ResolutionEvent::OverTimeTick {
                source: a0,
                target: b0,
                amount: 60,
                is_heal: false,
            })
    );
    assert_eq!(trace2.steps.last().unwrap().post_step_state, state_traced);
}

#[test]
fn traced_steps_capture_intermediate_hp_per_caster() {
    let a0 = SeatId {
        team: TeamSide::Player,
        slot: 0,
    };
    let b0 = SeatId {
        team: TeamSide::Enemy,
        slot: 0,
    };
    let spells = SpellCatalog {
        spells: vec![
            spell_def(
                611,
                School::Fire,
                PipCost::Fixed(1),
                100,
                TargetKind::SingleEnemy,
                vec![EffectAtom::Damage {
                    school: School::Fire,
                    min: 120,
                    max: 120,
                    per_pip: None,
                }],
            ),
            spell_def(
                612,
                School::Ice,
                PipCost::Fixed(1),
                100,
                TargetKind::SingleEnemy,
                vec![EffectAtom::Damage {
                    school: School::Ice,
                    min: 90,
                    max: 90,
                    per_pip: None,
                }],
            ),
        ],
    };
    let mut p = combatant(a0, School::Fire);
    p.white_pips = 2;
    p.hand = vec![SpellId(611)];
    let mut e = combatant(b0, School::Ice);
    e.white_pips = 2;
    e.hand = vec![SpellId(612)];

    let gear = GearCatalog::embedded();
    let mut state = DuelState::new(
        DuelSetup {
            seed: 4242,
            first_team: TeamSide::Player,
            combatants: vec![p, e],
        },
        &spells,
        &gear,
    )
    .unwrap();

    let trace = state
        .submit_round_plans_traced(
            vec![
                (
                    a0,
                    CastOrPass::Cast {
                        hand_index: 0,
                        target: TargetChoice::Seat(b0),
                    },
                ),
                (
                    b0,
                    CastOrPass::Cast {
                        hand_index: 0,
                        target: TargetChoice::Seat(a0),
                    },
                ),
            ],
            &spells,
            &gear,
        )
        .unwrap();

    assert_eq!(trace.steps.len(), 4);
    assert_eq!(trace.steps[0].actor, None);
    assert_eq!(trace.steps[0].kind, ResolutionStepKind::RoundStart);
    assert_eq!(trace.steps[0].post_step_state.combatants[0].hp, 1000);
    assert_eq!(trace.steps[0].post_step_state.combatants[1].hp, 1000);

    // After A0 casts: B0 has taken 120 damage, A0 has NOT yet been hit by B0.
    assert_eq!(trace.steps[1].actor, Some(a0));
    assert_eq!(
        trace.steps[1].kind,
        ResolutionStepKind::SeatCast {
            spell_id: SpellId(611),
            target: TargetChoice::Seat(b0),
            resolved_targets: vec![b0],
            fizzled: false,
            dispelled: false,
        }
    );
    assert_eq!(trace.steps[1].post_step_state.combatants[0].hp, 1000);
    assert_eq!(trace.steps[1].post_step_state.combatants[1].hp, 880);
    assert!(trace.steps[1].events.contains(&ResolutionEvent::Damage {
        source: a0,
        target: b0,
        amount: 120,
    }));

    // After B0 casts: A0 now takes 90 damage while B0 remains at 880.
    assert_eq!(trace.steps[2].actor, Some(b0));
    assert_eq!(
        trace.steps[2].kind,
        ResolutionStepKind::SeatCast {
            spell_id: SpellId(612),
            target: TargetChoice::Seat(a0),
            resolved_targets: vec![a0],
            fizzled: false,
            dispelled: false,
        }
    );
    assert_eq!(trace.steps[2].post_step_state.combatants[0].hp, 910);
    assert_eq!(trace.steps[2].post_step_state.combatants[1].hp, 880);
    assert!(trace.steps[2].events.contains(&ResolutionEvent::Damage {
        source: b0,
        target: a0,
        amount: 90,
    }));

    // RoundEnd transitions to Round 2 Planning with final HP preserved.
    assert_eq!(trace.steps[3].actor, None);
    assert_eq!(trace.steps[3].kind, ResolutionStepKind::RoundEnd);
    assert_eq!(trace.steps[3].post_step_state.phase, DuelPhase::Planning);
    assert_eq!(trace.steps[3].post_step_state.round, 2);
    assert_eq!(trace.steps[3].post_step_state, state);
}

#[test]
fn ally_targeting_blade_shield_heal_works_on_self_and_teammate() {
    let a0 = SeatId {
        team: TeamSide::Player,
        slot: 0,
    };
    let a1 = SeatId {
        team: TeamSide::Player,
        slot: 1,
    };
    let b0 = SeatId {
        team: TeamSide::Enemy,
        slot: 0,
    };
    let b1 = SeatId {
        team: TeamSide::Enemy,
        slot: 1,
    };
    let spells = SpellCatalog {
        spells: vec![
            spell_def(
                621,
                School::Fire,
                PipCost::Fixed(0),
                100,
                TargetKind::SingleAlly,
                vec![EffectAtom::AddCharm {
                    school: School::Fire,
                    value_bp: 3500,
                    kind: CharmKind::DamageMod,
                    target_self: false,
                }],
            ),
            spell_def(
                622,
                School::Ice,
                PipCost::Fixed(0),
                100,
                TargetKind::SingleAlly,
                vec![EffectAtom::AddWard {
                    school: School::Universal,
                    value_bp: -5000,
                    kind: WardKind::Shield,
                    target_self: false,
                }],
            ),
            spell_def(
                623,
                School::Life,
                PipCost::Fixed(2),
                100,
                TargetKind::SingleAlly,
                vec![EffectAtom::Heal { min: 250, max: 250 }],
            ),
        ],
    };
    let mut p0 = combatant(a0, School::Fire);
    p0.hp = 600;
    p0.white_pips = 2;
    p0.hand = vec![SpellId(621)];
    let mut p1 = combatant(a1, School::Life);
    p1.white_pips = 4;
    p1.hand = vec![SpellId(622), SpellId(623)];
    let e0 = combatant(b0, School::Ice);
    let e1 = combatant(b1, School::Death);

    let gear = GearCatalog::embedded();
    let mut state = DuelState::new(
        DuelSetup {
            seed: 2026,
            first_team: TeamSide::Player,
            combatants: vec![p0, p1, e0, e1],
        },
        &spells,
        &gear,
    )
    .unwrap();

    // Both self and teammate targets must be legal for SingleAlly spells.
    let a0_actions = state.legal_cast_actions(a0, &spells);
    assert!(a0_actions.contains(&CastOrPass::Cast {
        hand_index: 0,
        target: TargetChoice::Seat(a0),
    }));
    assert!(a0_actions.contains(&CastOrPass::Cast {
        hand_index: 0,
        target: TargetChoice::Seat(a1),
    }));

    // Round 1: A0 blades self (Seat(a0)), A1 casts Tower Shield onto A0 (Seat(a0)).
    let trace1 = state
        .submit_round_plans_traced(
            vec![
                (
                    a0,
                    CastOrPass::Cast {
                        hand_index: 0,
                        target: TargetChoice::Seat(a0),
                    },
                ),
                (
                    a1,
                    CastOrPass::Cast {
                        hand_index: 0,
                        target: TargetChoice::Seat(a0),
                    },
                ),
                (b0, CastOrPass::Pass),
                (b1, CastOrPass::Pass),
            ],
            &spells,
            &gear,
        )
        .unwrap();

    assert_eq!(state.combatants[0].charms.len(), 1);
    assert_eq!(state.combatants[0].charms[0].school, School::Fire);
    assert_eq!(state.combatants[0].charms[0].value_bp, 3500);
    assert_eq!(state.combatants[0].charms[0].kind, HangingEffectKind::Charm);
    assert_eq!(state.combatants[0].wards.len(), 1);
    assert_eq!(state.combatants[0].wards[0].school, School::Universal);
    assert_eq!(state.combatants[0].wards[0].value_bp, -5000);
    assert_eq!(state.combatants[0].wards[0].kind, HangingEffectKind::Shield);
    assert!(state.combatants[1].charms.is_empty());
    assert!(state.combatants[1].wards.is_empty());
    assert_eq!(
        trace1.steps[1].kind,
        ResolutionStepKind::SeatCast {
            spell_id: SpellId(621),
            target: TargetChoice::Seat(a0),
            resolved_targets: vec![a0],
            fizzled: false,
            dispelled: false,
        }
    );
    assert_eq!(
        trace1.steps[2].kind,
        ResolutionStepKind::SeatCast {
            spell_id: SpellId(622),
            target: TargetChoice::Seat(a0),
            resolved_targets: vec![a0],
            fizzled: false,
            dispelled: false,
        }
    );

    // Round 2: A1 heals A0 (now at hand_index 0).
    let trace2 = state
        .submit_round_plans_traced(
            vec![
                (a0, CastOrPass::Pass),
                (
                    a1,
                    CastOrPass::Cast {
                        hand_index: 0,
                        target: TargetChoice::Seat(a0),
                    },
                ),
                (b0, CastOrPass::Pass),
                (b1, CastOrPass::Pass),
            ],
            &spells,
            &gear,
        )
        .unwrap();

    assert_eq!(state.combatants[0].hp, 850);
    assert_eq!(state.combatants[1].hp, 1000);
    assert!(trace2.events.contains(&ResolutionEvent::Healed {
        source: a1,
        target: a0,
        amount: 250,
    }));
    assert_eq!(
        trace2.steps[2].kind,
        ResolutionStepKind::SeatCast {
            spell_id: SpellId(623),
            target: TargetChoice::Seat(a0),
            resolved_targets: vec![a0],
            fizzled: false,
            dispelled: false,
        }
    );
}

#[test]
fn bot_view_exposes_opponent_hand_count_without_leaking_card_ids() {
    let a0 = SeatId {
        team: TeamSide::Player,
        slot: 0,
    };
    let b0 = SeatId {
        team: TeamSide::Enemy,
        slot: 0,
    };
    let mut p = combatant(a0, School::Fire);
    p.hand = vec![SpellId(10), SpellId(11)];
    let mut e = combatant(b0, School::Ice);
    e.hand = vec![
        SpellId(771),
        SpellId(772),
        SpellId(773),
        SpellId(774),
        SpellId(775),
        SpellId(776),
        SpellId(777),
    ];
    e.draw_pile = vec![SpellId(881), SpellId(882)];
    e.sideboard = vec![SpellId(991)];

    let spells = SpellCatalog { spells: vec![] };
    let gear = GearCatalog::embedded();
    let state = DuelState::new(
        DuelSetup {
            seed: 987654321,
            first_team: TeamSide::Player,
            combatants: vec![p, e],
        },
        &spells,
        &gear,
    )
    .unwrap();

    let view = state.bot_view(a0);
    let a0_view = view.combatants.iter().find(|c| c.seat == a0).unwrap();
    let b0_view = view.combatants.iter().find(|c| c.seat == b0).unwrap();
    assert_eq!(a0_view.hand_count, 2);
    assert_eq!(b0_view.hand_count, 7);

    let encoded = WDPos::Masked(view.clone()).encode().unwrap();
    assert_eq!(WDPos::parse_masked_strict(&encoded).unwrap(), view);

    for secret_id in [771u16, 772, 773, 774, 775, 776, 777, 881, 882, 991] {
        assert!(!encoded.contains(&secret_id.to_string()));
    }
    assert!(!encoded.contains("987654321"));
    assert!(!encoded.contains("\"draw_pile\":"));
    assert!(!encoded.contains("\"sideboard\":"));
    assert!(!encoded.contains("\"seed\":"));
    assert!(!encoded.contains("\"hand\":"));
}
