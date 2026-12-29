// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use wdt_core::{
    ActiveOverTime, CastOrPass, CombatantState, DuelOutcome, DuelPhase, DuelSetup, DuelState,
    GlobalEffect, HangingEffect, HangingEffectKind, ResolutionEvent, SeatId, TeamSide,
};
use wdt_model::{
    GearCatalog, GearStats, GlobalKind, PuzzleDef, School, SpellCatalog, SpellId, SpellSourceKind,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PuzzleAction {
    Cast { spell_id: SpellId },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PuzzleSolution {
    pub solvable: bool,
    pub explored_nodes: u64,
    pub spell_ids: Vec<String>,
    pub winning_line: Vec<PuzzleAction>,
}

struct SearchNode {
    state: DuelState,
    rounds_used: u8,
    line: Vec<PuzzleAction>,
}

pub fn verify_puzzle_solvable(
    puzzle: &PuzzleDef,
    spells: &SpellCatalog,
    gear: &GearCatalog,
    max_nodes: u64,
) -> PuzzleSolution {
    let Some(initial_state) = build_duel_state_from_puzzle(puzzle, spells, gear) else {
        return PuzzleSolution {
            solvable: false,
            explored_nodes: 0,
            spell_ids: Vec::new(),
            winning_line: Vec::new(),
        };
    };

    let player_seat = SeatId {
        team: TeamSide::Player,
        slot: 0,
    };
    let max_rounds = puzzle.max_rounds.max(1);
    let mut visited = HashSet::new();
    let mut queue = VecDeque::new();
    let mut explored_nodes = 0u64;

    visited.insert(duel_state_hash(&initial_state, 0));
    queue.push_back(SearchNode {
        state: initial_state,
        rounds_used: 0,
        line: Vec::new(),
    });

    while let Some(node) = queue.pop_front() {
        if explored_nodes >= max_nodes {
            break;
        }
        explored_nodes += 1;

        if node.state.phase == DuelPhase::Finished {
            if is_player_win(&node.state) && !node.line.is_empty() {
                return build_solution(true, explored_nodes, node.line);
            }
            continue;
        }
        if node.rounds_used >= max_rounds {
            continue;
        }

        // 1. Expand all legal cast actions from the player's current hand.
        let legal_actions = node.state.legal_cast_actions(player_seat, spells);
        let mut seen_cast_pairs = BTreeSet::new();
        for action in &legal_actions {
            let CastOrPass::Cast { hand_index, target } = action else {
                continue;
            };
            let Some(spell_id) = node
                .state
                .hand(player_seat)
                .and_then(|hand| hand.get(*hand_index).copied())
            else {
                continue;
            };
            if !seen_cast_pairs.insert((spell_id, format!("{target:?}"))) {
                continue;
            }
            let mut next_state = node.state.clone();
            let plans = build_round_plans(&next_state, player_seat, action.clone(), spells);
            let Ok(events) = next_state.submit_round_plans(plans, spells, gear) else {
                continue;
            };
            let mut next_line = node.line.clone();
            next_line.push(PuzzleAction::Cast { spell_id });
            if events.contains(&ResolutionEvent::Finished(DuelOutcome::PlayerWin)) {
                return build_solution(true, explored_nodes, next_line);
            }
            if next_state.phase == DuelPhase::Planning && node.rounds_used + 1 < max_rounds {
                let hash = duel_state_hash(&next_state, node.rounds_used + 1);
                if visited.insert(hash) {
                    queue.push_back(SearchNode {
                        state: next_state,
                        rounds_used: node.rounds_used + 1,
                        line: next_line,
                    });
                }
            }
        }

        // 2. Expand optional discard + draw_treasure_card -> cast newly drawn TC.
        if let Some(player) = node.state.combatants.iter().find(|c| c.seat == player_seat)
            && !player.sideboard.is_empty()
            && player.stun_rounds == 0
        {
            let mut tc_state = node.state.clone();
            let prepared = if player.hand.len() >= 7 {
                tc_state.discard_hand_card(player_seat, 0).is_ok()
            } else {
                true
            };
            if prepared && tc_state.draw_treasure_card(player_seat).is_ok() {
                let drawn_idx = tc_state
                    .hand(player_seat)
                    .map_or(0, |h| h.len().saturating_sub(1));
                let drawn_id = tc_state
                    .hand(player_seat)
                    .and_then(|h| h.get(drawn_idx).copied());
                if let Some(spell_id) = drawn_id {
                    for action in tc_state.legal_cast_actions(player_seat, spells) {
                        if let CastOrPass::Cast { hand_index, .. } = &action
                            && *hand_index == drawn_idx
                        {
                            let mut next_state = tc_state.clone();
                            let plans = build_round_plans(&next_state, player_seat, action, spells);
                            if let Ok(events) = next_state.submit_round_plans(plans, spells, gear) {
                                let mut next_line = node.line.clone();
                                next_line.push(PuzzleAction::Cast { spell_id });
                                if events
                                    .contains(&ResolutionEvent::Finished(DuelOutcome::PlayerWin))
                                {
                                    return build_solution(true, explored_nodes, next_line);
                                }
                                if next_state.phase == DuelPhase::Planning
                                    && node.rounds_used + 1 < max_rounds
                                {
                                    let hash = duel_state_hash(&next_state, node.rounds_used + 1);
                                    if visited.insert(hash) {
                                        queue.push_back(SearchNode {
                                            state: next_state,
                                            rounds_used: node.rounds_used + 1,
                                            line: next_line,
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // 3. Expand Pass when waiting for DoT ticks or saving pips for a higher-cost spell.
        let enemy_has_dot = node
            .state
            .combatants
            .iter()
            .any(|c| c.seat.team == TeamSide::Enemy && c.is_alive() && !c.over_time.is_empty());
        let can_gain_pip = node.state.combatants.iter().any(|c| {
            c.seat == player_seat
                && (c.white_pips + c.power_pips < 7
                    || (c.white_pips > 0 && c.gear.power_pip_chance > 0))
        });
        if enemy_has_dot || can_gain_pip {
            let mut next_state = node.state.clone();
            let plans = build_round_plans(&next_state, player_seat, CastOrPass::Pass, spells);
            if let Ok(events) = next_state.submit_round_plans(plans, spells, gear) {
                if events.contains(&ResolutionEvent::Finished(DuelOutcome::PlayerWin))
                    && !node.line.is_empty()
                {
                    return build_solution(true, explored_nodes, node.line);
                }
                if next_state.phase == DuelPhase::Planning && node.rounds_used + 1 < max_rounds {
                    let hash = duel_state_hash(&next_state, node.rounds_used + 1);
                    if visited.insert(hash) {
                        queue.push_back(SearchNode {
                            state: next_state,
                            rounds_used: node.rounds_used + 1,
                            line: node.line.clone(),
                        });
                    }
                }
            }
        }
    }

    PuzzleSolution {
        solvable: false,
        explored_nodes,
        spell_ids: Vec::new(),
        winning_line: Vec::new(),
    }
}

fn build_solution(
    solvable: bool,
    explored_nodes: u64,
    winning_line: Vec<PuzzleAction>,
) -> PuzzleSolution {
    let spell_ids = winning_line
        .iter()
        .map(|action| match action {
            PuzzleAction::Cast { spell_id } => spell_id.0.to_string(),
        })
        .collect();
    PuzzleSolution {
        solvable,
        explored_nodes,
        spell_ids,
        winning_line,
    }
}

fn build_round_plans(
    state: &DuelState,
    player_seat: SeatId,
    player_action: CastOrPass,
    spells: &SpellCatalog,
) -> Vec<(SeatId, CastOrPass)> {
    let mut plans = vec![(player_seat, player_action)];
    for c in &state.combatants {
        if c.seat == player_seat || !c.is_alive() {
            continue;
        }
        let action = if c.seat.team == TeamSide::Enemy && c.stun_rounds == 0 && !c.hand.is_empty() {
            // Enemies in scripted puzzles cast their first affordable spell if given spell_ids.
            state
                .legal_cast_actions(c.seat, spells)
                .into_iter()
                .find(|act| matches!(act, CastOrPass::Cast { .. }))
                .unwrap_or(CastOrPass::Pass)
        } else {
            CastOrPass::Pass
        };
        plans.push((c.seat, action));
    }
    plans
}

fn is_player_win(state: &DuelState) -> bool {
    let player_alive = state
        .combatants
        .iter()
        .any(|c| c.seat.team == TeamSide::Player && c.is_alive());
    let enemy_alive = state
        .combatants
        .iter()
        .any(|c| c.seat.team == TeamSide::Enemy && c.is_alive());
    player_alive && !enemy_alive
}

fn build_duel_state_from_puzzle(
    puzzle: &PuzzleDef,
    spells: &SpellCatalog,
    gear: &GearCatalog,
) -> Option<DuelState> {
    let scenario = puzzle.scenario.as_object()?;
    let player_obj = scenario.get("player")?.as_object()?;
    let enemies_arr = scenario.get("enemies")?.as_array()?;
    if enemies_arr.is_empty() {
        return None;
    }

    let seed = scenario
        .get("seed")
        .and_then(Value::as_u64)
        .unwrap_or(puzzle.seed) as u32;
    let first_team = match scenario.get("first_team").and_then(Value::as_str) {
        Some("enemy") => TeamSide::Enemy,
        _ => TeamSide::Player,
    };

    let player_seat = SeatId {
        team: TeamSide::Player,
        slot: 0,
    };
    let player_school = parse_school(
        player_obj
            .get("school")
            .and_then(Value::as_str)
            .unwrap_or("fire"),
    );
    let player_hp = player_obj.get("hp").and_then(Value::as_u64).unwrap_or(850) as u16;
    let player_max_hp = player_obj
        .get("max_hp")
        .and_then(Value::as_u64)
        .unwrap_or(u64::from(player_hp)) as u16;
    let player_white = player_obj
        .get("white_pips")
        .and_then(Value::as_u64)
        .unwrap_or(0) as u8;
    let player_power = player_obj
        .get("power_pips")
        .and_then(Value::as_u64)
        .unwrap_or(0) as u8;
    let hand = parse_spell_id_list(player_obj.get("hand_spell_ids"));
    let discard_pile = parse_spell_id_list(player_obj.get("discard_spell_ids"));
    let sideboard = parse_spell_id_list(player_obj.get("sideboard_spell_ids"));
    let draw_pile = if let Some(explicit) = player_obj.get("draw_pile_spell_ids") {
        parse_spell_id_list(Some(explicit))
    } else {
        Vec::new()
    };

    let mut player_gear = GearStats {
        max_hp: player_max_hp,
        starting_white_pips: player_white,
        starting_power_pips: player_power,
        power_pip_chance: player_obj
            .get("power_pip_chance")
            .and_then(Value::as_u64)
            .unwrap_or(0) as u8,
        accuracy_bonus: parse_school_i16_map(player_obj.get("accuracy_bonus")),
        damage_pct: parse_school_i16_map(player_obj.get("damage_pct")),
        resist_pct: parse_school_i16_map(player_obj.get("resist_pct")),
        ..GearStats::default()
    };
    if let Some(flat_acc) = player_obj.get("accuracy_bonus").and_then(Value::as_i64) {
        for s in [
            School::Fire,
            School::Ice,
            School::Storm,
            School::Myth,
            School::Life,
            School::Death,
            School::Balance,
            School::Universal,
        ] {
            player_gear.accuracy_bonus.insert(s, flat_acc as i16);
        }
    }

    let mut player_charms = parse_hanging_list(player_obj.get("charms"), true);
    let mut player_wards = parse_hanging_list(player_obj.get("wards"), false);
    if let Some(he) = scenario.get("hanging_effects").and_then(Value::as_object) {
        player_charms.extend(parse_hanging_list(he.get("player_charms"), true));
        player_wards.extend(parse_hanging_list(he.get("player_wards"), false));
    }
    if let Some(charges) = player_obj
        .get("stun_block_charges")
        .and_then(Value::as_u64)
        .filter(|&c| c > 0)
    {
        player_wards.push(HangingEffect {
            spell_id: SpellId(98),
            source_kind: SpellSourceKind::Trained,
            school: School::Universal,
            value_bp: 0,
            kind: HangingEffectKind::StunBlock,
            remaining: None,
            prism_to: None,
            charges: charges as u8,
        });
    }

    let hand_source = hand
        .iter()
        .map(|id| {
            spells
                .get(*id)
                .map_or(SpellSourceKind::Trained, |s| s.source_kind)
        })
        .collect();

    let mut combatants = vec![CombatantState {
        seat: player_seat,
        school: player_school,
        hp: player_hp,
        max_hp: player_max_hp,
        gear: player_gear,
        white_pips: player_white,
        power_pips: player_power,
        hand,
        hand_source,
        charms: player_charms,
        wards: player_wards,
        over_time: Vec::new(),
        stun_rounds: 0,
        stun_immune: false,
        draw_pile,
        sideboard,
        discard_pile,
        spent_tc_pile: Vec::new(),
        minion_owner: None,
    }];

    let shared_enemy_wards = scenario
        .get("hanging_effects")
        .and_then(Value::as_object)
        .map(|he| parse_hanging_list(he.get("enemy_wards"), false))
        .unwrap_or_default();

    for (idx, enemy_val) in enemies_arr.iter().enumerate() {
        let enemy_obj = enemy_val.as_object()?;
        let slot = enemy_obj
            .get("seat")
            .and_then(Value::as_u64)
            .unwrap_or(idx as u64) as u8;
        let school = parse_school(
            enemy_obj
                .get("school")
                .and_then(Value::as_str)
                .unwrap_or("fire"),
        );
        let hp = enemy_obj.get("hp").and_then(Value::as_u64).unwrap_or(700) as u16;
        let max_hp = enemy_obj
            .get("max_hp")
            .and_then(Value::as_u64)
            .unwrap_or(u64::from(hp)) as u16;
        let white_pips = enemy_obj
            .get("white_pips")
            .and_then(Value::as_u64)
            .unwrap_or(0) as u8;
        let power_pips = enemy_obj
            .get("power_pips")
            .and_then(Value::as_u64)
            .unwrap_or(0) as u8;
        let enemy_hand = parse_spell_id_list(enemy_obj.get("spell_ids"));
        let enemy_hand_source = enemy_hand
            .iter()
            .map(|id| {
                spells
                    .get(*id)
                    .map_or(SpellSourceKind::Trained, |s| s.source_kind)
            })
            .collect();

        let enemy_gear = GearStats {
            max_hp,
            starting_white_pips: white_pips,
            starting_power_pips: power_pips,
            resist_pct: parse_school_i16_map(enemy_obj.get("resist_pct")),
            ..GearStats::default()
        };

        let mut wards = Vec::new();
        if idx == 0 {
            wards.extend(shared_enemy_wards.clone());
        }
        wards.extend(parse_hanging_list(enemy_obj.get("wards"), false));
        if let Some(absorb) = enemy_obj
            .get("absorb")
            .and_then(Value::as_u64)
            .filter(|&a| a > 0)
        {
            wards.push(HangingEffect {
                spell_id: SpellId(103),
                source_kind: SpellSourceKind::Trained,
                school: School::Universal,
                value_bp: 0,
                kind: HangingEffectKind::Absorb,
                remaining: Some(absorb as u16),
                prism_to: None,
                charges: 0,
            });
        }
        let charms = parse_hanging_list(enemy_obj.get("charms"), true);
        let over_time = parse_over_time_list(enemy_obj.get("over_time"), player_seat);

        combatants.push(CombatantState {
            seat: SeatId {
                team: TeamSide::Enemy,
                slot,
            },
            school,
            hp,
            max_hp,
            gear: enemy_gear,
            white_pips,
            power_pips,
            hand: enemy_hand,
            hand_source: enemy_hand_source,
            charms,
            wards,
            over_time,
            stun_rounds: 0,
            stun_immune: false,
            draw_pile: Vec::new(),
            sideboard: Vec::new(),
            discard_pile: Vec::new(),
            spent_tc_pile: Vec::new(),
            minion_owner: None,
        });
    }

    let mut state = DuelState::new(
        DuelSetup {
            seed,
            combatants,
            first_team,
        },
        spells,
        gear,
    )
    .ok()?;

    if let Some(globals_arr) = scenario.get("globals").and_then(Value::as_array) {
        for g in globals_arr {
            if let Some(obj) = g.as_object() {
                let school = parse_school(
                    obj.get("school")
                        .and_then(Value::as_str)
                        .unwrap_or("universal"),
                );
                let kind = match obj.get("kind").and_then(Value::as_str) {
                    Some("heal_mod") => GlobalKind::HealMod,
                    Some("power_pip_chance_mod") => GlobalKind::PowerPipChanceMod,
                    _ => GlobalKind::DamageMod,
                };
                let value_bp = obj.get("value_bp").and_then(Value::as_i64).unwrap_or(0) as i32;
                state.globals.push(GlobalEffect {
                    school,
                    kind,
                    value_bp,
                    source: player_seat,
                });
            }
        }
    }

    Some(state)
}

fn parse_spell_id_list(val: Option<&Value>) -> Vec<SpellId> {
    val.and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_u64().map(|id| SpellId(id as u16)))
                .collect()
        })
        .unwrap_or_default()
}

fn parse_school(name: &str) -> School {
    match name.to_ascii_lowercase().as_str() {
        "fire" => School::Fire,
        "ice" => School::Ice,
        "storm" => School::Storm,
        "myth" => School::Myth,
        "life" => School::Life,
        "death" => School::Death,
        "balance" => School::Balance,
        _ => School::Universal,
    }
}

fn parse_school_i16_map(val: Option<&Value>) -> BTreeMap<School, i16> {
    let mut map = BTreeMap::new();
    if let Some(obj) = val.and_then(Value::as_object) {
        for (k, v) in obj {
            if let Some(n) = v.as_i64() {
                map.insert(parse_school(k), n as i16);
            }
        }
    }
    map
}

fn parse_hanging_list(val: Option<&Value>, default_charm: bool) -> Vec<HangingEffect> {
    let Some(arr) = val.and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .enumerate()
        .filter_map(|(idx, item)| {
            let obj = item.as_object()?;
            let kind_str = obj.get("kind").and_then(Value::as_str).unwrap_or("");
            let kind = match kind_str {
                "charm" | "blade" | "weakness" => HangingEffectKind::Charm,
                "trap" => HangingEffectKind::Trap,
                "shield" => HangingEffectKind::Shield,
                "prism" => HangingEffectKind::Prism,
                "absorb" => HangingEffectKind::Absorb,
                "dispel" => HangingEffectKind::Dispel,
                "accuracy" => HangingEffectKind::Accuracy,
                "heal_modifier" => HangingEffectKind::HealModifier,
                "stun_block" => HangingEffectKind::StunBlock,
                _ if default_charm => HangingEffectKind::Charm,
                _ => HangingEffectKind::Trap,
            };
            let school = if kind == HangingEffectKind::Prism {
                parse_school(
                    obj.get("from")
                        .or_else(|| obj.get("school"))
                        .and_then(Value::as_str)
                        .unwrap_or("fire"),
                )
            } else {
                parse_school(
                    obj.get("school")
                        .and_then(Value::as_str)
                        .unwrap_or("universal"),
                )
            };
            let prism_to = (kind == HangingEffectKind::Prism)
                .then(|| parse_school(obj.get("to").and_then(Value::as_str).unwrap_or("ice")));
            let value_bp = obj.get("value_bp").and_then(Value::as_i64).unwrap_or(0) as i32;
            let spell_id = SpellId(
                obj.get("spell_id")
                    .and_then(Value::as_u64)
                    .unwrap_or(900 + idx as u64) as u16,
            );
            let source_kind = match obj.get("source_kind").and_then(Value::as_str) {
                Some("treasure_card") => SpellSourceKind::TreasureCard,
                Some("item_card") => SpellSourceKind::ItemCard,
                Some("pet_card") => SpellSourceKind::PetCard,
                _ => SpellSourceKind::Trained,
            };
            let remaining = (kind == HangingEffectKind::Absorb).then(|| {
                obj.get("amount")
                    .or_else(|| obj.get("remaining"))
                    .and_then(Value::as_u64)
                    .unwrap_or(400) as u16
            });
            let charges = obj.get("charges").and_then(Value::as_u64).unwrap_or(
                if kind == HangingEffectKind::StunBlock {
                    2
                } else if kind == HangingEffectKind::Prism {
                    1
                } else {
                    0
                },
            ) as u8;
            Some(HangingEffect {
                spell_id,
                source_kind,
                school,
                value_bp,
                kind,
                remaining,
                prism_to,
                charges,
            })
        })
        .collect()
}

fn parse_over_time_list(val: Option<&Value>, source: SeatId) -> Vec<ActiveOverTime> {
    let Some(arr) = val.and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let obj = item.as_object()?;
            Some(ActiveOverTime {
                source,
                applied_round: obj
                    .get("applied_round")
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as u32,
                school: parse_school(obj.get("school").and_then(Value::as_str).unwrap_or("fire")),
                remaining_rounds: obj
                    .get("remaining_rounds")
                    .and_then(Value::as_u64)
                    .unwrap_or(2) as u8,
                amount_per_tick: obj
                    .get("amount_per_tick")
                    .and_then(Value::as_u64)
                    .unwrap_or(80) as u16,
                is_heal: obj.get("is_heal").and_then(Value::as_bool).unwrap_or(false),
                initial_pending: obj
                    .get("initial_pending")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                drain_pct: 0,
            })
        })
        .collect()
}

fn duel_state_hash(state: &DuelState, rounds_used: u8) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    let bytes = serde_json::to_vec(state).unwrap_or_default();
    for byte in bytes.into_iter().chain([rounds_used]) {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn impossible_puzzle_is_rejected_by_real_simulation() {
        let spells = SpellCatalog::embedded();
        let gear = GearCatalog::embedded();
        let impossible = PuzzleDef {
            id: "impossible_probe".into(),
            difficulty: "apprentice".into(),
            seed: 12345,
            max_rounds: 2,
            title_key: "test".into(),
            description_key: "test".into(),
            solution_spell_ids: vec![SpellId(34)],
            scenario: serde_json::json!({
                "seed": 12345,
                "player": {
                    "school": "fire",
                    "hp": 400,
                    "max_hp": 400,
                    "white_pips": 1,
                    "power_pips": 0,
                    "hand_spell_ids": [34],
                    "deck_spell_ids": [34],
                    "discard_spell_ids": [],
                    "sideboard_spell_ids": []
                },
                "enemies": [{
                    "seat": 0,
                    "school": "fire",
                    "hp": 9999,
                    "max_hp": 9999,
                    "resist_pct": {},
                    "wards": []
                }],
                "hanging_effects": {
                    "player_charms": [],
                    "player_wards": [],
                    "enemy_wards": []
                }
            }),
        };
        let result = verify_puzzle_solvable(&impossible, &spells, &gear, 10_000);
        assert!(!result.solvable);
        assert!(result.winning_line.is_empty());
    }
}
