// SPDX-License-Identifier: GPL-3.0-only

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc,
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
    time::Instant,
};

use ratatui::style::Color;
use wdt_ai::{AiDifficulty, SearchConfig, choose_companion_plans, choose_team_plans};
use wdt_core::{
    CastOrPass, CombatantState, DuelOutcome, DuelPhase, DuelSetup, DuelState, HangingEffect,
    HangingEffectKind, Mulberry32, ReplayRecorder, ResolutionEvent, ResolutionStep,
    ResolutionStepKind, RoundPlan, SeatId, TargetChoice, TeamSide,
};
use wdt_model::{
    ARC1_MAX_LEVEL, ARC1_TRAINING_LEVELS, CareerState, DeckList, DeckValidator, EffectAtom,
    EncounterDef, GearCatalog, GearStats, I18nCatalog, LessonDef, PuzzleDef, School, SpellCatalog,
    SpellDef, SpellId, SpellSourceKind, TargetKind,
};

use super::{engine, modals::DuelResultState};
use crate::{
    loc::{self, event_text, parse_school_slug, pick, school_label, seat_code, tr},
    presenter::{Presenter, Speed},
    renderer::{
        camera3d::{Camera3D, Vec3, seat_world_pos},
        circle3d::WorldBackdrop,
        vfx3d::VfxSystem,
    },
    storage::timestamp,
    theme::{SCHOOLS, school_color},
};

#[derive(Clone)]
pub struct DuelConfig {
    pub size: u8,
    pub player: School,
    pub enemy: School,
    pub difficulty: AiDifficulty,
    pub backdrop: WorldBackdrop,
    pub external: Option<String>,
}

impl Default for DuelConfig {
    fn default() -> Self {
        Self {
            size: 1,
            player: School::Fire,
            enemy: School::Death,
            difficulty: AiDifficulty::Apprentice,
            backdrop: WorldBackdrop::WizardCity,
            external: None,
        }
    }
}

impl DuelConfig {
    pub fn change(&mut self, row: usize, step: isize) {
        match row {
            0 => self.size = cycle(&[1, 2, 3, 4], self.size, step),
            1 => self.player = cycle(&SCHOOLS, self.player, step),
            2 => self.enemy = cycle(&SCHOOLS, self.enemy, step),
            3 => {
                self.difficulty = cycle(
                    &[
                        AiDifficulty::Apprentice,
                        AiDifficulty::Initiate,
                        AiDifficulty::Adept,
                        AiDifficulty::Grandmaster,
                    ],
                    self.difficulty,
                    step,
                )
            }
            4 => self.backdrop = cycle(&WorldBackdrop::ALL, self.backdrop, step),
            _ => {}
        }
    }
}

fn cycle<T: Copy + PartialEq>(values: &[T], current: T, step: isize) -> T {
    let i = values
        .iter()
        .position(|v| *v == current)
        .expect("valid duel selection");
    values[i.wrapping_add_signed(step + values.len() as isize) % values.len()]
}

#[derive(Clone)]
pub enum BattleMode {
    FreeDuel(DuelConfig),
    CareerEncounter {
        encounter: Box<EncounterDef>,
        external: Option<String>,
    },
    Puzzle {
        puzzle: Box<PuzzleDef>,
    },
    Tutorial {
        lesson_id: String,
        instruction: String,
        success_msg: String,
    },
}

/// Step-by-step 3D resolution choreography queue fed directly by `DuelState::submit_round_plans_traced`.
#[derive(Clone, Debug)]
pub struct RoundCinematic {
    pub pre_state: DuelState,
    pub steps: Vec<ResolutionStep>,
    pub step_idx: usize,
    pub step_elapsed: f32,
    pub step_duration: f32,
    pub step_started: bool,
    pub impact_triggered: bool,
}

impl RoundCinematic {
    pub fn current_step(&self) -> Option<&ResolutionStep> {
        self.steps.get(self.step_idx)
    }

    pub fn progress(&self) -> f32 {
        if self.step_duration <= 0.001 {
            1.0
        } else {
            (self.step_elapsed / self.step_duration).clamp(0.0, 1.0)
        }
    }
}

pub struct Battle {
    pub state: DuelState,
    pub presenter: Presenter,
    pub outcome: Option<DuelOutcome>,
    pub selected: Option<usize>,
    pub target: Option<SeatId>,
    pub inspect: bool,
    pub show_log: bool,
    pub error: Option<String>,
    pub title: String,
    pub spotlight: String,
    pub mode: BattleMode,
    pub result_shown: bool,
    pub camera: Camera3D,
    pub vfx: VfxSystem,
    pub backdrop: WorldBackdrop,
    pub cinematic: Option<RoundCinematic>,
    pub ai_allies: BTreeSet<SeatId>,
    seat_names: BTreeMap<SeatId, String>,
    seat_sprites: BTreeMap<SeatId, String>,
    encounter_id: Option<String>,
    recording: ReplayRecorder,
    plans: Vec<(SeatId, CastOrPass)>,
    enemy: Option<Receiver<Result<Vec<RoundPlan>, String>>>,
    difficulty: AiDifficulty,
    external: Option<String>,
    last_tick: Instant,
}

impl Battle {
    pub fn new(
        config: DuelConfig,
        spells: &SpellCatalog,
        gear: &GearCatalog,
        i18n: &I18nCatalog,
        lang: &str,
    ) -> Result<Self, String> {
        let seed = timestamp() as u32;
        let mut rng = Mulberry32::new(seed);
        let first_team = if rng.next_u32() & 1 == 0 {
            TeamSide::Player
        } else {
            TeamSide::Enemy
        };
        let mut combatants = Vec::new();
        let mut seat_names = BTreeMap::new();
        for (team, school) in [
            (TeamSide::Player, config.player),
            (TeamSide::Enemy, config.enemy),
        ] {
            for slot in 0..config.size {
                let seat = SeatId { team, slot };
                combatants.push(free_duel_combatant(seat, school, spells, gear, &mut rng)?);
                let role = if team == TeamSide::Player {
                    pick(lang, "学徒", "學徒", "Wizard", "魔術師")
                } else {
                    pick(lang, "对手", "對手", "Duelist", "対戦者")
                };
                seat_names.insert(
                    seat,
                    format!("{}{} #{}", school_label(school, lang), role, slot + 1),
                );
            }
        }
        let state = DuelState::new(
            DuelSetup {
                seed,
                combatants,
                first_team,
            },
            spells,
            gear,
        )
        .map_err(|error| error.to_string())?;
        let title = format!(
            "{} {}v{} · {} vs {}",
            pick(lang, "自由决斗", "自由決鬥", "Free Duel", "フリー決闘"),
            config.size,
            config.size,
            school_label(config.player, lang),
            school_label(config.enemy, lang)
        );
        let difficulty = config.difficulty;
        let backdrop = config.backdrop;
        let external = config.external.clone();
        Ok(Self::from_parts(
            state,
            title,
            seat_names,
            BTreeMap::new(),
            BTreeSet::new(),
            None,
            backdrop,
            BattleMode::FreeDuel(config),
            difficulty,
            external,
            i18n,
            lang,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new_encounter(
        encounter: &EncounterDef,
        career: &CareerState,
        deck: &DeckList,
        spells: &SpellCatalog,
        gear: &GearCatalog,
        external: Option<String>,
        i18n: &I18nCatalog,
        lang: &str,
    ) -> Result<Self, String> {
        let seed = timestamp() as u32;
        let mut rng = Mulberry32::new(seed);
        let mut combatants = Vec::new();
        let mut seat_names = BTreeMap::new();
        let mut seat_sprites = BTreeMap::new();
        let mut ai_allies = BTreeSet::new();

        // 1. Spawn Player Wizard at A0 with authentic level, gear, and deck
        let player_seat = SeatId {
            team: TeamSide::Player,
            slot: 0,
        };
        let wizard_school = career.wizard.school;
        let wizard_level = career.wizard.level.max(1);
        let preset = best_gear_preset(
            gear,
            &career.wizard.equipped_gear_id,
            wizard_school,
            wizard_level,
        );
        let effective_deck = if DeckValidator::validate(deck, spells, gear, None).is_ok()
            && !deck.main_cards.is_empty()
        {
            deck.clone()
        } else {
            build_starter_deck(
                wizard_school,
                wizard_level,
                spells,
                gear,
                Some(&career.wizard.learned_spells),
            )
        };
        let deck_gear = gear
            .deck(&effective_deck.deck_gear_id)
            .or_else(|| gear.decks.first());
        let mut draw_pile: Vec<SpellId> = effective_deck
            .main_cards
            .iter()
            .flat_map(|&(id, n)| std::iter::repeat_n(id, usize::from(n)))
            .collect();
        if let Some(dg) = deck_gear {
            for &id in &dg.item_cards {
                if !effective_deck.disabled_item_cards.contains(&id) {
                    draw_pile.push(id);
                }
            }
        }
        if let Some(p) = preset {
            for &id in &p.item_cards {
                if !effective_deck.disabled_item_cards.contains(&id) {
                    draw_pile.push(id);
                }
            }
        }
        if let Some(wand_id) = school_wand_hit(wizard_school, spells)
            && !draw_pile.contains(&wand_id)
        {
            draw_pile.push(wand_id);
        }
        shuffle_slice(&mut draw_pile, &mut rng);
        let hand: Vec<SpellId> = draw_pile.drain(..draw_pile.len().min(7)).collect();
        let hand_source = hand
            .iter()
            .map(|id| {
                spells
                    .get(*id)
                    .map_or(SpellSourceKind::Trained, |s| s.source_kind)
            })
            .collect();
        let mut sideboard: Vec<SpellId> = effective_deck
            .sideboard_tc
            .iter()
            .flat_map(|&(id, n)| std::iter::repeat_n(id, usize::from(n)))
            .collect();
        if sideboard.is_empty() {
            for (&id, &count) in &career.wizard.tc_inventory {
                if count > 0 {
                    sideboard.extend(std::iter::repeat_n(id, usize::from(count.min(2))));
                }
            }
        }
        let player_gear =
            preset.map_or_else(|| fallback_gear_stats(wizard_level), |p| p.stats.clone());
        combatants.push(CombatantState {
            seat: player_seat,
            school: wizard_school,
            hp: player_gear.max_hp.max(415),
            max_hp: player_gear.max_hp.max(415),
            gear: player_gear.clone(),
            white_pips: player_gear.starting_white_pips.max(1),
            power_pips: player_gear.starting_power_pips,
            hand,
            hand_source,
            charms: Vec::new(),
            wards: Vec::new(),
            over_time: Vec::new(),
            stun_rounds: 0,
            stun_immune: false,
            draw_pile,
            sideboard,
            discard_pile: Vec::new(),
            spent_tc_pile: Vec::new(),
            minion_owner: None,
        });
        let wizard_label =
            if career.wizard.name.trim().is_empty() || career.wizard.name == "Young Wizard" {
                pick(lang, "年轻巫师", "年輕巫師", "Young Wizard", "若き魔術師").to_owned()
            } else {
                career.wizard.name.clone()
            };
        seat_names.insert(player_seat, wizard_label);

        // 2. Spawn optional AI Companions (Team-Up) for multi-enemy encounters!
        let desired_allies = usize::from(
            career
                .wizard
                .companion_count
                .min(encounter.optional_ally_seats)
                .min(3),
        );
        if desired_allies > 0 && !gear.companions.is_empty() {
            let mut pool: Vec<&wdt_model::CompanionDef> = gear.companions_for_level(wizard_level);
            if pool.len() < desired_allies {
                pool = gear.companions.iter().collect();
            }
            // Prefer supportive/different-school companions first so team synergy shines!
            pool.sort_by_key(|c| {
                let role_rank: u8 = match c.role.as_str() {
                    "buffer" => 0,
                    "healer" => 1,
                    "flex" => 2,
                    _ => 3,
                };
                (
                    u8::from(c.school == wizard_school),
                    role_rank,
                    c.id.as_str(),
                )
            });
            for (idx, comp) in pool.into_iter().take(desired_allies).enumerate() {
                let ally_seat = SeatId {
                    team: TeamSide::Player,
                    slot: (idx + 1) as u8,
                };
                let hp = comp
                    .base_hp
                    .saturating_add(
                        comp.hp_per_level
                            .saturating_mul(u16::from(wizard_level.saturating_sub(1))),
                    )
                    .max(360);
                let mut ally_pool: Vec<SpellId> = comp
                    .spell_ids
                    .iter()
                    .copied()
                    .filter(|id| spells.get(*id).is_some())
                    .collect();
                if ally_pool.is_empty() {
                    ally_pool = default_school_spells(comp.school, wizard_level, spells);
                }
                let mut ally_draw = Vec::new();
                while ally_draw.len() < 16 {
                    ally_draw.extend(ally_pool.iter().copied());
                }
                shuffle_slice(&mut ally_draw, &mut rng);
                let ally_hand: Vec<SpellId> = ally_draw.drain(..ally_draw.len().min(7)).collect();
                let ally_hand_source = ally_hand
                    .iter()
                    .map(|id| {
                        spells
                            .get(*id)
                            .map_or(SpellSourceKind::Trained, |s| s.source_kind)
                    })
                    .collect();
                let ally_gear = GearStats {
                    max_hp: hp,
                    starting_white_pips: player_gear.starting_white_pips.max(1),
                    starting_power_pips: player_gear.starting_power_pips,
                    power_pip_chance: player_gear.power_pip_chance.max(20),
                    ..GearStats::default()
                };
                combatants.push(CombatantState {
                    seat: ally_seat,
                    school: comp.school,
                    hp,
                    max_hp: hp,
                    gear: ally_gear.clone(),
                    white_pips: ally_gear.starting_white_pips.max(1),
                    power_pips: ally_gear.starting_power_pips,
                    hand: ally_hand,
                    hand_source: ally_hand_source,
                    charms: Vec::new(),
                    wards: Vec::new(),
                    over_time: Vec::new(),
                    stun_rounds: 0,
                    stun_immune: false,
                    draw_pile: ally_draw,
                    sideboard: Vec::new(),
                    discard_pile: Vec::new(),
                    spent_tc_pile: Vec::new(),
                    minion_owner: None,
                });
                ai_allies.insert(ally_seat);
                seat_names.insert(ally_seat, tr(i18n, lang, &comp.name_key));
                if !comp.sprite_slug.is_empty() {
                    seat_sprites.insert(ally_seat, format!("characters/{}.px", comp.sprite_slug));
                }
            }
        }

        // 3. Spawn ALL real encounter.enemies!
        let mut difficulty = AiDifficulty::Apprentice;
        let mut used_slots = BTreeSet::new();
        if encounter.enemies.is_empty() {
            let school = encounter.boss_school.unwrap_or(School::Death);
            let mut boss = free_duel_combatant(
                SeatId {
                    team: TeamSide::Enemy,
                    slot: 0,
                },
                school,
                spells,
                gear,
                &mut rng,
            )?;
            if let Some(hp) = encounter.boss_hp {
                boss.hp = hp;
                boss.max_hp = hp;
            }
            seat_names.insert(boss.seat, tr(i18n, lang, &encounter.name_key));
            combatants.push(boss);
        } else {
            for enemy in &encounter.enemies {
                if enemy.seat >= 4 || !used_slots.insert(enemy.seat) {
                    continue;
                }
                difficulty = parse_difficulty(&enemy.ai_difficulty);
                let mut enemy_gear = GearStats {
                    max_hp: enemy.hp.max(50),
                    starting_white_pips: enemy.starting_white_pips.max(1),
                    starting_power_pips: enemy.starting_power_pips,
                    power_pip_chance: if enemy.starting_power_pips > 0 {
                        40
                    } else {
                        10
                    },
                    ..GearStats::default()
                };
                for (&sc, &pct) in &enemy.resist_pct {
                    enemy_gear.resist_pct.insert(sc, pct);
                }
                for (&sc, &weak_pct) in &enemy.weakness_pct {
                    let neg = if weak_pct > 0 { -weak_pct } else { weak_pct };
                    enemy_gear.resist_pct.insert(sc, neg);
                }
                let mut enemy_pool: Vec<SpellId> = enemy
                    .spell_ids
                    .iter()
                    .copied()
                    .filter(|id| spells.get(*id).is_some())
                    .collect();
                if enemy_pool.is_empty() {
                    enemy_pool.extend(default_school_spells(
                        enemy.school,
                        encounter.recommended_level,
                        spells,
                    ));
                }
                let mut enemy_draw = Vec::new();
                while enemy_draw.len() < 18 {
                    enemy_draw.extend(enemy_pool.iter().copied());
                }
                shuffle_slice(&mut enemy_draw, &mut rng);
                let enemy_hand: Vec<SpellId> =
                    enemy_draw.drain(..enemy_draw.len().min(7)).collect();
                let enemy_hand_source = enemy_hand
                    .iter()
                    .map(|id| {
                        spells
                            .get(*id)
                            .map_or(SpellSourceKind::Trained, |s| s.source_kind)
                    })
                    .collect();
                let seat = SeatId {
                    team: TeamSide::Enemy,
                    slot: enemy.seat,
                };
                combatants.push(CombatantState {
                    seat,
                    school: enemy.school,
                    hp: enemy.hp.max(50),
                    max_hp: enemy.hp.max(50),
                    gear: enemy_gear,
                    white_pips: enemy.starting_white_pips.min(7),
                    power_pips: enemy
                        .starting_power_pips
                        .min(7u8.saturating_sub(enemy.starting_white_pips.min(7))),
                    hand: enemy_hand,
                    hand_source: enemy_hand_source,
                    charms: Vec::new(),
                    wards: Vec::new(),
                    over_time: Vec::new(),
                    stun_rounds: 0,
                    stun_immune: enemy.hp >= 3000,
                    draw_pile: enemy_draw,
                    sideboard: Vec::new(),
                    discard_pile: Vec::new(),
                    spent_tc_pile: Vec::new(),
                    minion_owner: None,
                });
                let boss_short = {
                    let full = tr(i18n, lang, &encounter.name_key);
                    full.rsplit_once(" · ")
                        .map_or_else(|| full.clone(), |(_, tail)| tail.to_owned())
                };
                let display_name = if enemy.seat == 0 {
                    boss_short
                } else if crate::loc::is_cjk(lang) {
                    format!(
                        "{}{} {}",
                        boss_short,
                        pick(lang, "护卫", "護衛", "Guard", "護衛"),
                        enemy.seat
                    )
                } else if !enemy.name.is_empty() {
                    enemy.name.clone()
                } else {
                    format!(
                        "{} #{}",
                        pick(lang, "护卫", "護衛", "Guard", "護衛"),
                        enemy.seat + 1
                    )
                };
                seat_names.insert(seat, display_name);
            }
        }

        let state = DuelState::new(
            DuelSetup {
                seed,
                combatants,
                first_team: TeamSide::Player,
            },
            spells,
            gear,
        )
        .map_err(|error| error.to_string())?;
        let title = tr(i18n, lang, &encounter.name_key);
        let backdrop = WorldBackdrop::from_world_id(&encounter.world_id);
        Ok(Self::from_parts(
            state,
            title,
            seat_names,
            seat_sprites,
            ai_allies,
            Some(encounter.id.clone()),
            backdrop,
            BattleMode::CareerEncounter {
                encounter: Box::new(encounter.clone()),
                external: external.clone(),
            },
            difficulty,
            external,
            i18n,
            lang,
        ))
    }

    pub fn new_puzzle(
        puzzle: &PuzzleDef,
        spells: &SpellCatalog,
        gear: &GearCatalog,
        i18n: &I18nCatalog,
        lang: &str,
    ) -> Result<Self, String> {
        let sc = &puzzle.scenario;
        let seed = sc
            .get("seed")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(puzzle.seed) as u32;
        let p_obj = sc.get("player");
        let p_school = p_obj
            .and_then(|v| v.get("school"))
            .and_then(serde_json::Value::as_str)
            .and_then(parse_school_slug)
            .unwrap_or(School::Fire);
        let p_hp = p_obj
            .and_then(|v| v.get("hp"))
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(850) as u16;
        let p_max_hp = p_obj
            .and_then(|v| v.get("max_hp"))
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(1000) as u16;
        let p_white = p_obj
            .and_then(|v| v.get("white_pips"))
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(1) as u8;
        let p_power = p_obj
            .and_then(|v| v.get("power_pips"))
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(2) as u8;
        let p_hand = parse_spell_id_list(p_obj.and_then(|v| v.get("hand_spell_ids")), spells);
        let p_deck = parse_spell_id_list(p_obj.and_then(|v| v.get("deck_spell_ids")), spells);
        let p_side = parse_spell_id_list(p_obj.and_then(|v| v.get("sideboard_spell_ids")), spells);
        let p_disc = parse_spell_id_list(p_obj.and_then(|v| v.get("discard_spell_ids")), spells);

        let hanging = sc.get("hanging_effects");
        let player_charms = parse_hanging_list(hanging.and_then(|v| v.get("player_charms")), true);
        let player_wards = parse_hanging_list(hanging.and_then(|v| v.get("player_wards")), false);
        let enemy_wards_global =
            parse_hanging_list(hanging.and_then(|v| v.get("enemy_wards")), false);

        let mut combatants = Vec::new();
        let mut seat_names = BTreeMap::new();
        let player_seat = SeatId {
            team: TeamSide::Player,
            slot: 0,
        };
        let hand_source = p_hand
            .iter()
            .map(|id| {
                spells
                    .get(*id)
                    .map_or(SpellSourceKind::Trained, |s| s.source_kind)
            })
            .collect();
        combatants.push(CombatantState {
            seat: player_seat,
            school: p_school,
            hp: p_hp.max(1),
            max_hp: p_max_hp.max(p_hp.max(1)),
            gear: GearStats {
                max_hp: p_max_hp.max(p_hp.max(1)),
                starting_white_pips: p_white.min(7),
                starting_power_pips: p_power.min(7u8.saturating_sub(p_white.min(7))),
                power_pip_chance: 65,
                ..GearStats::default()
            },
            white_pips: p_white.min(7),
            power_pips: p_power.min(7u8.saturating_sub(p_white.min(7))),
            hand: p_hand,
            hand_source,
            charms: player_charms,
            wards: player_wards,
            over_time: Vec::new(),
            stun_rounds: 0,
            stun_immune: false,
            draw_pile: p_deck,
            sideboard: p_side,
            discard_pile: p_disc,
            spent_tc_pile: Vec::new(),
            minion_owner: None,
        });
        seat_names.insert(
            player_seat,
            pick(
                lang,
                "破局巫师",
                "破局巫師",
                "Puzzle Wizard",
                "パズル魔術師",
            )
            .to_owned(),
        );

        let mut used_slots = BTreeSet::new();
        if let Some(enemies) = sc.get("enemies").and_then(serde_json::Value::as_array) {
            for (idx, enemy_val) in enemies.iter().enumerate() {
                let slot = enemy_val
                    .get("seat")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(idx as u64) as u8;
                if slot >= 4 || !used_slots.insert(slot) {
                    continue;
                }
                let e_school = enemy_val
                    .get("school")
                    .and_then(serde_json::Value::as_str)
                    .and_then(parse_school_slug)
                    .unwrap_or(School::Death);
                let e_hp = enemy_val
                    .get("hp")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(700) as u16;
                let e_max = enemy_val
                    .get("max_hp")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(u64::from(e_hp)) as u16;
                let mut resist_pct = BTreeMap::new();
                if let Some(map) = enemy_val
                    .get("resist_pct")
                    .and_then(serde_json::Value::as_object)
                {
                    for (k, v) in map {
                        if let (Some(s), Some(val)) = (parse_school_slug(k), v.as_i64()) {
                            resist_pct.insert(s, val as i16);
                        }
                    }
                }
                let mut wards = parse_hanging_list(enemy_val.get("wards"), false);
                if slot == 0 {
                    wards.extend(enemy_wards_global.clone());
                }
                let fallback_spells = default_school_spells(e_school, 5, spells);
                let enemy_hand = fallback_spells.iter().copied().take(3).collect::<Vec<_>>();
                let enemy_hand_source = enemy_hand
                    .iter()
                    .map(|id| {
                        spells
                            .get(*id)
                            .map_or(SpellSourceKind::Trained, |s| s.source_kind)
                    })
                    .collect();
                let seat = SeatId {
                    team: TeamSide::Enemy,
                    slot,
                };
                combatants.push(CombatantState {
                    seat,
                    school: e_school,
                    hp: e_hp.max(1),
                    max_hp: e_max.max(e_hp.max(1)),
                    gear: GearStats {
                        max_hp: e_max.max(e_hp.max(1)),
                        starting_white_pips: 1,
                        starting_power_pips: 0,
                        power_pip_chance: 20,
                        resist_pct,
                        ..GearStats::default()
                    },
                    white_pips: 1,
                    power_pips: 0,
                    hand: enemy_hand,
                    hand_source: enemy_hand_source,
                    charms: Vec::new(),
                    wards,
                    over_time: Vec::new(),
                    stun_rounds: 0,
                    stun_immune: false,
                    draw_pile: fallback_spells,
                    sideboard: Vec::new(),
                    discard_pile: Vec::new(),
                    spent_tc_pile: Vec::new(),
                    minion_owner: None,
                });
                seat_names.insert(
                    seat,
                    format!(
                        "{}{} #{}",
                        school_label(e_school, lang),
                        pick(lang, "试炼魔偶", "試煉魔偶", "Trial Target", "試練標的"),
                        slot + 1
                    ),
                );
            }
        }

        let state = DuelState::new(
            DuelSetup {
                seed,
                combatants,
                first_team: TeamSide::Player,
            },
            spells,
            gear,
        )
        .map_err(|error| error.to_string())?;
        let title = format!(
            "{}: {}",
            pick(lang, "战术残局", "戰術殘局", "Puzzle", "戦術パズル"),
            tr(i18n, lang, &puzzle.title_key)
        );
        let diff = parse_difficulty(&puzzle.difficulty);
        Ok(Self::from_parts(
            state,
            title,
            seat_names,
            BTreeMap::new(),
            BTreeSet::new(),
            None,
            WorldBackdrop::Dragonspyre,
            BattleMode::Puzzle {
                puzzle: Box::new(puzzle.clone()),
            },
            diff,
            None,
            i18n,
            lang,
        ))
    }

    pub fn new_tutorial(
        lesson: &LessonDef,
        drill_idx: usize,
        spells: &SpellCatalog,
        gear: &GearCatalog,
        i18n: &I18nCatalog,
        lang: &str,
    ) -> Result<Self, String> {
        let drill = lesson
            .drills
            .get(drill_idx)
            .or_else(|| lesson.drills.first());
        let instruction = drill
            .map(|d| tr(i18n, lang, &d.instruction_key))
            .unwrap_or_else(|| tr(i18n, lang, &lesson.description_key));
        let success_msg = drill
            .map(|d| tr(i18n, lang, &d.success_key))
            .unwrap_or_else(|| {
                pick(
                    lang,
                    "演练完成!",
                    "演練完成!",
                    "Drill complete!",
                    "演習完了!",
                )
                .to_owned()
            });

        let (p_school, p_white, p_power, p_hand, enemy_wards, e_hp) = match lesson.id.as_str() {
            "lifo_prism" => (
                School::Fire,
                1u8,
                3u8,
                find_spells_by_slugs(
                    spells,
                    &[
                        "fire_prism",
                        "fire_trap",
                        "fire_cat",
                        "fire_elf",
                        "item_wand_hit_fire",
                    ],
                ),
                vec![HangingEffect {
                    spell_id: SpellId(1),
                    source_kind: SpellSourceKind::Trained,
                    school: School::Fire,
                    value_bp: -8000,
                    kind: HangingEffectKind::Shield,
                    remaining: None,
                    prism_to: None,
                    charges: 0,
                }],
                220u16,
            ),
            "damage_types" => (
                School::Death,
                1,
                3,
                find_spells_by_slugs(
                    spells,
                    &[
                        "vampire",
                        "ghoul",
                        "dark_sprite",
                        "fire_elf",
                        "item_wand_hit_death",
                    ],
                ),
                vec![HangingEffect {
                    spell_id: SpellId(1),
                    source_kind: SpellSourceKind::Trained,
                    school: School::Universal,
                    value_bp: 0,
                    kind: HangingEffectKind::Absorb,
                    remaining: Some(300),
                    prism_to: None,
                    charges: 0,
                }],
                280,
            ),
            "defense_tools" => (
                School::Death,
                2,
                2,
                find_spells_by_slugs(
                    spells,
                    &[
                        "feint",
                        "stun_block",
                        "tower_shield",
                        "vampire",
                        "item_wand_hit_death",
                    ],
                ),
                Vec::new(),
                320,
            ),
            "tc_teamwork" => (
                School::Fire,
                1,
                2,
                find_spells_by_slugs(
                    spells,
                    &["fireblade", "fire_cat", "fire_snake", "item_wand_hit_fire"],
                ),
                Vec::new(),
                240,
            ),
            _ => (
                School::Fire,
                1,
                2,
                find_spells_by_slugs(
                    spells,
                    &["fire_cat", "fire_elf", "fireblade", "item_wand_hit_fire"],
                ),
                Vec::new(),
                180,
            ),
        };

        let tc_side = spells
            .spells
            .iter()
            .filter(|s| s.source_kind == SpellSourceKind::TreasureCard)
            .take(4)
            .map(|s| s.id)
            .collect::<Vec<_>>();
        let player_seat = SeatId {
            team: TeamSide::Player,
            slot: 0,
        };
        let enemy_seat = SeatId {
            team: TeamSide::Enemy,
            slot: 0,
        };
        let hand_source = p_hand
            .iter()
            .map(|id| {
                spells
                    .get(*id)
                    .map_or(SpellSourceKind::Trained, |s| s.source_kind)
            })
            .collect();
        let enemy_spells = default_school_spells(School::Ice, 1, spells);
        let enemy_hand: Vec<SpellId> = enemy_spells.iter().copied().take(3).collect();
        let enemy_hand_source = enemy_hand
            .iter()
            .map(|id| {
                spells
                    .get(*id)
                    .map_or(SpellSourceKind::Trained, |s| s.source_kind)
            })
            .collect();

        let combatants = vec![
            CombatantState {
                seat: player_seat,
                school: p_school,
                hp: 900,
                max_hp: 900,
                gear: GearStats {
                    max_hp: 900,
                    starting_white_pips: p_white,
                    starting_power_pips: p_power,
                    power_pip_chance: 60,
                    ..GearStats::default()
                },
                white_pips: p_white,
                power_pips: p_power,
                hand: p_hand.clone(),
                hand_source,
                charms: Vec::new(),
                wards: Vec::new(),
                over_time: Vec::new(),
                stun_rounds: 0,
                stun_immune: false,
                draw_pile: p_hand,
                sideboard: tc_side,
                discard_pile: Vec::new(),
                spent_tc_pile: Vec::new(),
                minion_owner: None,
            },
            CombatantState {
                seat: enemy_seat,
                school: School::Ice,
                hp: e_hp,
                max_hp: e_hp,
                gear: GearStats {
                    max_hp: e_hp,
                    starting_white_pips: 1,
                    starting_power_pips: 0,
                    power_pip_chance: 0,
                    ..GearStats::default()
                },
                white_pips: 1,
                power_pips: 0,
                hand: enemy_hand,
                hand_source: enemy_hand_source,
                charms: Vec::new(),
                wards: enemy_wards,
                over_time: Vec::new(),
                stun_rounds: 0,
                stun_immune: false,
                draw_pile: enemy_spells,
                sideboard: Vec::new(),
                discard_pile: Vec::new(),
                spent_tc_pile: Vec::new(),
                minion_owner: None,
            },
        ];

        let mut seat_names = BTreeMap::new();
        seat_names.insert(
            player_seat,
            pick(lang, "见习学徒", "見習學徒", "Apprentice", "見習い魔術師").to_owned(),
        );
        seat_names.insert(
            enemy_seat,
            pick(
                lang,
                "演练木偶",
                "演練木偶",
                "Training Puppet",
                "訓練ダミー",
            )
            .to_owned(),
        );
        let state = DuelState::new(
            DuelSetup {
                seed: 20260101,
                combatants,
                first_team: TeamSide::Player,
            },
            spells,
            gear,
        )
        .map_err(|e| e.to_string())?;
        let lesson_title = tr(i18n, lang, &lesson.title_key);
        let title = format!(
            "{}: {lesson_title}",
            pick(lang, "实战教学", "實戰教學", "Tutorial", "チュートリアル")
        );
        Ok(Self::from_parts(
            state,
            title,
            seat_names,
            BTreeMap::new(),
            BTreeSet::new(),
            None,
            WorldBackdrop::WizardCity,
            BattleMode::Tutorial {
                lesson_id: lesson.id.clone(),
                instruction,
                success_msg,
            },
            AiDifficulty::Apprentice,
            None,
            i18n,
            lang,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    fn from_parts(
        state: DuelState,
        title: String,
        seat_names: BTreeMap<SeatId, String>,
        seat_sprites: BTreeMap<SeatId, String>,
        ai_allies: BTreeSet<SeatId>,
        encounter_id: Option<String>,
        backdrop: WorldBackdrop,
        mode: BattleMode,
        difficulty: AiDifficulty,
        external: Option<String>,
        i18n: &I18nCatalog,
        lang: &str,
    ) -> Self {
        let default_target = state
            .combatants
            .iter()
            .find(|c| c.seat.team == TeamSide::Enemy && c.is_alive())
            .map(|c| c.seat);
        let spotlight = match &mode {
            BattleMode::Puzzle { puzzle } => format!(
                "{}: {}",
                pick(lang, "残局提示", "殘局提示", "Hint", "ヒント"),
                tr(i18n, lang, &puzzle.description_key)
            ),
            BattleMode::Tutorial { instruction, .. } => format!(
                "{}: {instruction}",
                pick(lang, "演练指引", "演練指引", "Objective", "課題")
            ),
            _ => pick(
                lang,
                "点选手牌点亮目标圆台 · 直点 3D 敌/友席施法 · Q/E 或拖拽 360° 旋镜",
                "點選手牌點亮目標圓台 · 直點 3D 敵/友席施法 · Q/E 或拖拽 360° 旋鏡",
                "Click card -> Click glowing 3D enemy/ally pad · Q/E or drag to orbit 360°",
                "カード選択→3D円台クリックで詠唱 · Q/Eまたはドラッグで360°回転",
            )
            .to_owned(),
        };
        let mut presenter = Presenter::default();
        presenter.push([format!(
            "{} · {}",
            title,
            pick(
                lang,
                "3D 决斗圈已开启!",
                "3D 決鬥圈已開啟!",
                "3D Duel Circle opened!",
                "3D決闘サークル展開!"
            )
        )]);
        Self {
            state,
            presenter,
            outcome: None,
            selected: None,
            target: default_target,
            inspect: false,
            show_log: false,
            error: None,
            title,
            spotlight,
            mode,
            result_shown: false,
            camera: Camera3D::planning_default(),
            vfx: VfxSystem::default(),
            backdrop,
            cinematic: None,
            ai_allies,
            seat_names,
            seat_sprites,
            encounter_id,
            recording: ReplayRecorder::new(),
            plans: Vec::new(),
            enemy: None,
            difficulty,
            external,
            last_tick: Instant::now(),
        }
    }

    pub fn seat_name(&self, seat: SeatId) -> String {
        self.seat_names
            .get(&seat)
            .cloned()
            .unwrap_or_else(|| seat_code(seat))
    }

    pub fn combatant_sprite_path(&self, seat: SeatId) -> String {
        if let Some(custom) = self.seat_sprites.get(&seat) {
            return custom.clone();
        }
        if seat.team == TeamSide::Enemy
            && seat.slot == 0
            && let Some(enc_id) = &self.encounter_id
        {
            return format!("characters/{enc_id}.px");
        }
        let school = self
            .shown()
            .combatants
            .iter()
            .find(|c| c.seat == seat)
            .map_or(School::Fire, |c| c.school);
        let slug = crate::theme::school_name(school).to_ascii_lowercase();
        format!("characters/wizard_{slug}.px")
    }

    pub fn team_slot_count(&self, team: TeamSide) -> usize {
        self.shown()
            .combatants
            .iter()
            .filter(|c| c.seat.team == team)
            .map(|c| usize::from(c.seat.slot) + 1)
            .max()
            .unwrap_or(1)
    }

    pub fn seat_world_pos_for(&self, seat: SeatId) -> Vec3 {
        seat_world_pos(seat, self.team_slot_count(seat.team))
    }

    pub fn is_resolving_cinematic(&self) -> bool {
        self.cinematic.is_some()
    }

    pub fn player(&self) -> Option<&CombatantState> {
        if self.outcome.is_some() || self.enemy.is_some() || self.cinematic.is_some() {
            return None;
        }
        self.state.combatants.iter().find(|c| {
            c.seat.team == TeamSide::Player
                && c.is_alive()
                && c.stun_rounds == 0
                && c.minion_owner.is_none()
                && !self.ai_allies.contains(&c.seat)
                && !self.plans.iter().any(|(seat, _)| *seat == c.seat)
        })
    }

    /// Returns the live intermediate snapshot during Beat 1–2 (`progress < 0.68`) and switches to
    /// `steps[i].post_step_state` right at Beat 3 impact (`progress >= 0.68`)!
    pub fn shown(&self) -> &DuelState {
        if let Some(cin) = &self.cinematic
            && let Some(step) = cin.steps.get(cin.step_idx)
        {
            if cin.progress() >= 0.68 {
                return &step.post_step_state;
            }
            if cin.step_idx > 0
                && let Some(prev) = cin.steps.get(cin.step_idx - 1)
            {
                return &prev.post_step_state;
            }
            return &cin.pre_state;
        }
        &self.state
    }

    pub fn current_cinematic_caption(
        &self,
        spells: &SpellCatalog,
        i18n: &I18nCatalog,
        lang: &str,
    ) -> Option<String> {
        let cin = self.cinematic.as_ref()?;
        let step = cin.current_step()?;
        let actor_str = step
            .actor
            .map(|s| format!("[{}] {}", seat_code(s), self.seat_name(s)))
            .unwrap_or_default();
        let body = match &step.kind {
            ResolutionStepKind::RoundStart => pick(
                lang,
                "回合开始 · 持续效果结算",
                "回合開始 · 持續效果結算",
                "Round Start · Over-Time effects",
                "ラウンド開始 · 継続効果",
            )
            .to_owned(),
            ResolutionStepKind::SeatCast {
                spell_id,
                resolved_targets,
                fizzled,
                dispelled,
                ..
            } => {
                let sp_name = spells.get(*spell_id).map_or_else(
                    || format!("#{}", spell_id.0),
                    |s| loc::spell_name(s, i18n, lang),
                );
                if *dispelled {
                    format!(
                        "{actor_str} {}【{sp_name}】→ {}",
                        pick(lang, "施放", "施放", "casts", "詠唱"),
                        pick(
                            lang,
                            "法术被驱散!",
                            "法術被驅散!",
                            "DISPELLED!",
                            "打ち消された!"
                        )
                    )
                } else if *fizzled {
                    format!(
                        "{actor_str} {}【{sp_name}】→ {}",
                        pick(lang, "施放", "施放", "casts", "詠唱"),
                        pick(
                            lang,
                            "施法哑火!(0耗豆)",
                            "施法啞火!(0耗豆)",
                            "FIZZLED! (0 pips lost)",
                            "不発!(豆消費なし)"
                        )
                    )
                } else {
                    let dmg_sum: u32 = step
                        .events
                        .iter()
                        .filter_map(|e| match e {
                            ResolutionEvent::Damage { amount, .. } => Some(u32::from(*amount)),
                            _ => None,
                        })
                        .sum();
                    let heal_sum: u32 = step
                        .events
                        .iter()
                        .filter_map(|e| match e {
                            ResolutionEvent::Healed { amount, .. } => Some(u32::from(*amount)),
                            _ => None,
                        })
                        .sum();
                    let tgt_desc = resolved_targets
                        .first()
                        .map(|t| format!("[{}] {}", seat_code(*t), self.seat_name(*t)))
                        .unwrap_or_default();
                    if cin.progress() >= 0.68 && dmg_sum > 0 {
                        format!(
                            "{actor_str} {}【{sp_name}】→ {} {tgt_desc} (-{dmg_sum} HP!)",
                            pick(lang, "施放", "施放", "casts", "詠唱"),
                            pick(lang, "命中", "命中", "hits", "命中")
                        )
                    } else if cin.progress() >= 0.68 && heal_sum > 0 {
                        format!(
                            "{actor_str} {}【{sp_name}】→ {tgt_desc} (+{heal_sum} HP!)",
                            pick(lang, "施放", "施放", "casts", "詠唱")
                        )
                    } else if !tgt_desc.is_empty() {
                        format!(
                            "{actor_str} {}【{sp_name}】→ {tgt_desc}",
                            pick(lang, "正在施放", "正在施放", "casting", "詠唱中")
                        )
                    } else {
                        format!(
                            "{actor_str} {}【{sp_name}】",
                            pick(lang, "正在施放", "正在施放", "casting", "詠唱中")
                        )
                    }
                }
            }
            ResolutionStepKind::SeatPass => format!(
                "{actor_str} {}",
                pick(lang, "选择跳过本回合", "選擇跳過本回合", "passes", "パス")
            ),
            ResolutionStepKind::SeatStunned => format!(
                "{actor_str} {}",
                pick(
                    lang,
                    "处于眩晕无法行动!",
                    "處於眩暈無法行動!",
                    "is stunned!",
                    "気絶状態!"
                )
            ),
            ResolutionStepKind::RoundEnd => pick(
                lang,
                "回合结束 · 发放魔豆与补牌",
                "回合結束 · 發放魔豆與補牌",
                "Round End · Granting pips & drawing cards",
                "ラウンド終了 · 魔豆付与＆ドロー",
            )
            .to_owned(),
        };
        Some(body)
    }

    pub fn available(&self, card: usize, spells: &SpellCatalog) -> Vec<TargetChoice> {
        self.player().map_or_else(Vec::new, |player| {
            self.state
                .legal_cast_actions(player.seat, spells)
                .into_iter()
                .filter_map(|action| match action {
                    CastOrPass::Cast { hand_index, target } if hand_index == card => Some(target),
                    _ => None,
                })
                .collect()
        })
    }

    /// Ordered alive seat targets that are legal for `card` (excludes illegal enemies/allies!).
    pub fn legal_target_seats(&self, card: usize, spells: &SpellCatalog) -> Vec<SeatId> {
        let mut seats: Vec<SeatId> = self
            .available(card, spells)
            .into_iter()
            .filter_map(|choice| match choice {
                TargetChoice::Seat(seat) => Some(seat),
                _ => None,
            })
            .filter(|seat| {
                self.state
                    .combatants
                    .iter()
                    .any(|c| c.seat == *seat && c.is_alive())
            })
            .collect();
        seats.sort_by_key(|s| (u8::from(s.team != TeamSide::Enemy), s.slot));
        seats.dedup();
        seats
    }

    /// Automatically snap `self.target` to the first legal target for the currently selected card
    /// (prefers self `[A1]` for `SingleAlly` buffs/heals, or first alive enemy for attacks).
    pub fn snap_target_to_legal(&mut self, spells: &SpellCatalog) {
        let Some(card) = self.selected else {
            return;
        };
        let legal_seats = self.legal_target_seats(card, spells);
        if !legal_seats.is_empty() {
            if self.target.is_some_and(|t| legal_seats.contains(&t)) {
                return;
            }
            let player_seat = self.player().map(|p| p.seat);
            if let Some(ps) = player_seat
                && legal_seats.contains(&ps)
            {
                self.target = Some(ps);
            } else {
                self.target = Some(legal_seats[0]);
            }
            return;
        }
        let choices = self.available(card, spells);
        if choices.contains(&TargetChoice::SelfSeat) {
            self.target = self.player().map(|p| p.seat);
        } else if choices.contains(&TargetChoice::AllEnemies) {
            self.target = self
                .state
                .combatants
                .iter()
                .find(|c| c.seat.team == TeamSide::Enemy && c.is_alive())
                .map(|c| c.seat);
        }
    }

    pub fn selected_is_reshuffle(&self, spells: &SpellCatalog) -> bool {
        self.player()
            .zip(self.selected)
            .and_then(|(player, index)| player.hand.get(index))
            .and_then(|id| spells.get(*id))
            .is_some_and(|spell| {
                spell
                    .effects
                    .iter()
                    .any(|effect| matches!(effect, EffectAtom::Reshuffle))
            })
    }

    pub fn selected_target_kind(&self, spells: &SpellCatalog) -> Option<TargetKind> {
        self.player()
            .zip(self.selected)
            .and_then(|(player, index)| player.hand.get(index))
            .and_then(|id| spells.get(*id))
            .map(|s| s.target_kind)
    }

    /// Immediately cast the selected card on the clicked 3D seat (works for enemy, self, and allies!).
    pub fn cast_on_seat(&mut self, seat: SeatId, spells: &SpellCatalog) -> bool {
        let Some(hand_index) = self.selected else {
            return false;
        };
        let available = self.available(hand_index, spells);
        if available.is_empty() {
            return false;
        }
        let player_seat = self.player().map(|p| p.seat);
        let chosen = if available.contains(&TargetChoice::Seat(seat)) {
            Some(TargetChoice::Seat(seat))
        } else if player_seat == Some(seat) && available.contains(&TargetChoice::SelfSeat) {
            Some(TargetChoice::SelfSeat)
        } else if seat.team == TeamSide::Enemy && available.contains(&TargetChoice::AllEnemies) {
            Some(TargetChoice::AllEnemies)
        } else if seat.team == TeamSide::Player && available.contains(&TargetChoice::AllAllies) {
            Some(TargetChoice::AllAllies)
        } else if available.contains(&TargetChoice::Global) {
            Some(TargetChoice::Global)
        } else {
            None
        };
        if let Some(target) = chosen {
            self.target = Some(seat);
            self.lock(CastOrPass::Cast { hand_index, target });
            true
        } else {
            false
        }
    }

    pub fn cast(&mut self, spells: &SpellCatalog) -> bool {
        let Some(hand_index) = self.selected else {
            return false;
        };
        let available = self.available(hand_index, spells);
        if available.is_empty() {
            return false;
        }
        let target = if let [only] = available.as_slice() {
            Some(only.clone())
        } else {
            self.target
                .map(TargetChoice::Seat)
                .filter(|target| available.contains(target))
                .or_else(|| available.first().cloned())
        };
        if let Some(target) = target {
            self.lock(CastOrPass::Cast { hand_index, target });
            true
        } else {
            false
        }
    }

    pub fn lock(&mut self, action: CastOrPass) {
        if let Some(seat) = self.player().map(|p| p.seat) {
            self.plans.push((seat, action));
            self.selected = None;
            self.error = None;
        }
    }

    pub fn discard(
        &mut self,
        index: usize,
        spells: &SpellCatalog,
        i18n: &I18nCatalog,
        lang: &str,
    ) -> Result<(), String> {
        if let Some(player) = self.player() {
            let event = self
                .state
                .discard_hand_card(player.seat, index)
                .map_err(|error| error.to_string())?;
            self.note(event, spells, i18n, lang);
            self.selected = None;
        }
        Ok(())
    }

    pub fn draw(
        &mut self,
        spells: &SpellCatalog,
        i18n: &I18nCatalog,
        lang: &str,
    ) -> Result<(), String> {
        if let Some(player) = self
            .player()
            .filter(|p| p.hand.len() < 7 && !p.sideboard.is_empty())
        {
            let event = self
                .state
                .draw_treasure_card(player.seat)
                .map_err(|error| error.to_string())?;
            self.note(event, spells, i18n, lang);
        }
        Ok(())
    }

    fn note(
        &mut self,
        event: ResolutionEvent,
        spells: &SpellCatalog,
        i18n: &I18nCatalog,
        lang: &str,
    ) {
        let line = event_text(&event, spells, i18n, lang);
        if matches!(
            event,
            ResolutionEvent::SpellCast { .. }
                | ResolutionEvent::Damage { .. }
                | ResolutionEvent::Healed { .. }
                | ResolutionEvent::SpellFizzled { .. }
                | ResolutionEvent::SpellDispelled { .. }
                | ResolutionEvent::Finished(_)
        ) {
            self.spotlight = line.clone();
        }
        self.presenter.push([line]);
        self.recording.record_events([event]);
    }

    /// Fast-forward the active cinematic step immediately (Space / click during resolution).
    pub fn skip_cinematic_step(&mut self, spells: &SpellCatalog, i18n: &I18nCatalog, lang: &str) {
        let Some(mut cin) = self.cinematic.take() else {
            return;
        };
        if let Some(step) = cin.steps.get(cin.step_idx).cloned()
            && !cin.impact_triggered
        {
            self.apply_step_impact(&step, spells, i18n, lang);
        }
        cin.step_idx += 1;
        cin.step_elapsed = 0.0;
        cin.step_started = false;
        cin.impact_triggered = false;
        self.vfx.clear_step();
        if cin.step_idx < cin.steps.len() {
            self.cinematic = Some(cin);
        } else {
            self.camera
                .set_planning_idle(self.seat_world_pos_for(SeatId {
                    team: TeamSide::Player,
                    slot: 0,
                }));
        }
    }

    /// Advance 3D camera choreography, VFX, and step-by-step `RoundCinematic` by `dt` seconds.
    pub fn advance_visuals(
        &mut self,
        dt: f32,
        speed: Speed,
        spells: &SpellCatalog,
        i18n: &I18nCatalog,
        lang: &str,
    ) {
        let dt = dt.clamp(0.0, 0.1);
        self.vfx.tick(dt);

        if self.cinematic.is_some() {
            if speed == Speed::Instant {
                while self.cinematic.is_some() {
                    self.skip_cinematic_step(spells, i18n, lang);
                }
                self.camera.step(dt);
                return;
            }
            let mut cin = self.cinematic.take().expect("cinematic present");
            if let Some(step) = cin.steps.get(cin.step_idx).cloned() {
                if !cin.step_started {
                    cin.step_started = true;
                    cin.step_duration = step_duration_for(&step.kind, speed);
                    if let Some(actor) = step.actor {
                        let actor_pos = self.seat_world_pos_for(actor);
                        self.camera.set_resolution_caster(actor, actor_pos);
                        if let ResolutionStepKind::SeatCast {
                            spell_id,
                            resolved_targets,
                            fizzled,
                            dispelled,
                            ..
                        } = &step.kind
                        {
                            let tgt_positions: Vec<Vec3> = resolved_targets
                                .iter()
                                .map(|&s| self.seat_world_pos_for(s))
                                .collect();
                            self.vfx.start_spell_vfx(
                                actor,
                                actor_pos,
                                &tgt_positions,
                                spells.get(*spell_id),
                                *fizzled,
                                *dispelled,
                            );
                        }
                    }
                }

                cin.step_elapsed += dt;
                let progress = cin.progress();
                if let Some(active_vfx) = self.vfx.active.as_mut() {
                    active_vfx.progress = progress;
                }

                // Beat 2 (32%+): Sweep camera to frame caster -> target trajectory & impact!
                if progress >= 0.32
                    && let Some(actor) = step.actor
                {
                    let actor_pos = self.seat_world_pos_for(actor);
                    let primary = match &step.kind {
                        ResolutionStepKind::SeatCast {
                            resolved_targets, ..
                        } => resolved_targets
                            .first()
                            .copied()
                            .map(|s| (s, self.seat_world_pos_for(s))),
                        _ => None,
                    };
                    self.camera.set_resolution_impact(actor, actor_pos, primary);
                }

                // Beat 3 (68%+): Impact moment -> flash, floating numbers, and state transition!
                if progress >= 0.68 && !cin.impact_triggered {
                    cin.impact_triggered = true;
                    self.apply_step_impact(&step, spells, i18n, lang);
                }

                if cin.step_elapsed >= cin.step_duration {
                    cin.step_idx += 1;
                    cin.step_elapsed = 0.0;
                    cin.step_started = false;
                    cin.impact_triggered = false;
                    self.vfx.clear_step();
                }

                if cin.step_idx < cin.steps.len() {
                    self.cinematic = Some(cin);
                } else {
                    self.camera
                        .set_planning_idle(self.seat_world_pos_for(SeatId {
                            team: TeamSide::Player,
                            slot: 0,
                        }));
                }
            }
        } else if let Some(player) = self.player() {
            let p_pos = self.seat_world_pos_for(player.seat);
            if self.selected.is_some()
                && let Some(tgt) = self.target
            {
                let t_pos = self.seat_world_pos_for(tgt);
                self.camera.set_aiming_target(p_pos, tgt, t_pos);
            } else {
                self.camera.set_planning_idle(p_pos);
            }
        }

        self.camera.step(dt);
    }

    fn apply_step_impact(
        &mut self,
        step: &ResolutionStep,
        spells: &SpellCatalog,
        i18n: &I18nCatalog,
        lang: &str,
    ) {
        for ev in &step.events {
            match ev {
                ResolutionEvent::Damage { target, amount, .. } => {
                    self.vfx.trigger_hit_flash(*target);
                    self.vfx.spawn_floater(
                        self.seat_world_pos_for(*target),
                        format!("-{amount}!"),
                        Color::Rgb(255, 108, 88),
                    );
                }
                ResolutionEvent::Healed { target, amount, .. } => {
                    self.vfx.spawn_floater(
                        self.seat_world_pos_for(*target),
                        format!("+{amount}"),
                        Color::Rgb(112, 238, 148),
                    );
                }
                ResolutionEvent::OverTimeTick {
                    target,
                    amount,
                    is_heal,
                    ..
                } => {
                    if !*is_heal {
                        self.vfx.trigger_hit_flash(*target);
                    }
                    self.vfx.spawn_floater(
                        self.seat_world_pos_for(*target),
                        if *is_heal {
                            format!("+{amount}")
                        } else {
                            format!("-{amount}")
                        },
                        if *is_heal {
                            Color::Rgb(112, 238, 148)
                        } else {
                            Color::Rgb(250, 152, 74)
                        },
                    );
                }
                ResolutionEvent::SpellFizzled { seat } => {
                    self.vfx.spawn_floater(
                        self.seat_world_pos_for(*seat),
                        pick(lang, "哑火!", "啞火!", "FIZZLE!", "不発!").to_owned(),
                        Color::Rgb(235, 142, 118),
                    );
                }
                ResolutionEvent::SpellDispelled { seat } => {
                    self.vfx.spawn_floater(
                        self.seat_world_pos_for(*seat),
                        pick(lang, "驱散!", "驅散!", "DISPEL!", "打消!").to_owned(),
                        Color::Rgb(218, 128, 255),
                    );
                }
                ResolutionEvent::EffectAdded { target, kind } => {
                    self.vfx.spawn_floater(
                        self.seat_world_pos_for(*target),
                        format!("+{}", loc::hanging_kind_label(*kind, lang)),
                        school_color(School::Balance),
                    );
                }
                _ => {}
            }
            let line = event_text(ev, spells, i18n, lang);
            if matches!(
                ev,
                ResolutionEvent::SpellCast { .. }
                    | ResolutionEvent::Damage { .. }
                    | ResolutionEvent::Healed { .. }
                    | ResolutionEvent::SpellFizzled { .. }
                    | ResolutionEvent::SpellDispelled { .. }
                    | ResolutionEvent::Finished(_)
            ) {
                self.spotlight = line.clone();
            }
            self.presenter.push([line]);
        }
    }

    pub fn tick(
        &mut self,
        now: Instant,
        speed: Speed,
        spells: &Arc<SpellCatalog>,
        gear: &GearCatalog,
        i18n: &I18nCatalog,
        lang: &str,
    ) -> Result<Option<DuelOutcome>, String> {
        let dt = now
            .saturating_duration_since(self.last_tick)
            .as_secs_f32()
            .clamp(0.0, 0.1);
        self.last_tick = now;

        self.presenter.advance(now, speed);
        self.advance_visuals(dt, speed, spells, i18n, lang);

        if self.cinematic.is_some() {
            return Ok(None);
        }
        if let Some(rx) = &self.enemy {
            let result = match rx.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return Ok(None),
                Err(TryRecvError::Disconnected) => Err("Opponent worker stopped".into()),
            };
            self.enemy = None;
            let result =
                result.and_then(|plans| self.resolve(plans, speed, spells, gear, i18n, lang));
            if let Err(error) = result {
                self.error = Some(error.clone());
                return Err(error);
            }
            return Ok(self.outcome.clone());
        }
        if self.player().is_none()
            && self.outcome.is_none()
            && self.error.is_none()
            && !self.finished()
        {
            self.start_ai_workers(Arc::clone(spells))?;
        }
        Ok(self.outcome.clone())
    }

    fn start_ai_workers(&mut self, spells: Arc<SpellCatalog>) -> Result<(), String> {
        let enemy_views: Vec<_> = self
            .state
            .combatants
            .iter()
            .filter(|c| c.seat.team == TeamSide::Enemy && c.is_alive() && c.stun_rounds == 0)
            .map(|c| self.state.bot_view(c.seat))
            .collect();
        let companion_views: Vec<_> = self
            .state
            .combatants
            .iter()
            .filter(|c| self.ai_allies.contains(&c.seat) && c.is_alive() && c.stun_rounds == 0)
            .map(|c| self.state.bot_view(c.seat))
            .collect();
        let human_seat = SeatId {
            team: TeamSide::Player,
            slot: 0,
        };
        let difficulty = self.difficulty;
        let external = self.external.clone();
        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("wdt-ai-round".into())
            .spawn(move || {
                let (time_budget_ms, samples) = match difficulty {
                    AiDifficulty::Apprentice => (60, 4),
                    AiDifficulty::Initiate => (120, 16),
                    AiDifficulty::Adept => (250, 48),
                    AiDifficulty::Grandmaster => (500, 96),
                };
                let mut combined = Vec::new();
                if !companion_views.is_empty() {
                    let ally_plans = choose_companion_plans(
                        &companion_views,
                        human_seat,
                        &spells,
                        SearchConfig {
                            difficulty: AiDifficulty::Adept,
                            time_budget_ms: 140,
                            samples: 24,
                            ..SearchConfig::default()
                        },
                    );
                    combined.extend(ally_plans.into_iter().map(|(_, p)| p));
                }
                let enemy_res = match external {
                    Some(command) => {
                        engine::plans(&command, &enemy_views, difficulty, time_budget_ms)
                    }
                    None => Ok(choose_team_plans(
                        &enemy_views,
                        &spells,
                        SearchConfig {
                            difficulty,
                            time_budget_ms,
                            samples,
                            ..SearchConfig::default()
                        },
                    )
                    .into_iter()
                    .map(|(_, plan)| plan)
                    .collect()),
                };
                let final_res = enemy_res.map(|e_plans| {
                    combined.extend(e_plans);
                    combined
                });
                let _ = tx.send(final_res);
            })
            .map_err(|e| e.to_string())?;
        self.enemy = Some(rx);
        Ok(())
    }

    /// Execute round resolution via `submit_round_plans_traced` and start the step-by-step 3D cinematic.
    pub fn resolve_round_traced(
        &mut self,
        ai_plans: Vec<RoundPlan>,
        speed: Speed,
        spells: &SpellCatalog,
        gear: &GearCatalog,
        i18n: &I18nCatalog,
        lang: &str,
    ) -> Result<(), String> {
        self.resolve(ai_plans, speed, spells, gear, i18n, lang)
    }

    fn resolve(
        &mut self,
        plans: Vec<RoundPlan>,
        speed: Speed,
        spells: &SpellCatalog,
        gear: &GearCatalog,
        i18n: &I18nCatalog,
        lang: &str,
    ) -> Result<(), String> {
        let pre_state = self.state.clone();
        let mut next = self.state.clone();
        let mut actions = self.plans.clone();
        let mut pre_events = Vec::new();
        let mut recorded = Vec::new();
        for plan in plans {
            let allowed = plan.seat.team == TeamSide::Enemy || self.ai_allies.contains(&plan.seat);
            if !allowed {
                return Err("Invalid AI seat".into());
            }
            for &index in &plan.discards {
                if let Ok(ev) = next.discard_hand_card(plan.seat, index) {
                    pre_events.push(ev);
                }
            }
            for _ in 0..plan.draw_tc_count {
                if let Ok(ev) = next.draw_treasure_card(plan.seat) {
                    pre_events.push(ev);
                }
            }
            let legal = next.legal_cast_actions(plan.seat, spells);
            let chosen = if legal.contains(&plan.action) {
                plan.action.clone()
            } else {
                CastOrPass::Pass
            };
            actions.push((plan.seat, chosen.clone()));
            recorded.push(RoundPlan {
                action: chosen,
                ..plan
            });
        }

        let trace = next
            .submit_round_plans_traced(actions, spells, gear)
            .map_err(|e| e.to_string())?;

        for (seat, action) in self.plans.drain(..) {
            self.recording.record_plan(RoundPlan {
                seat,
                action,
                discards: Vec::new(),
                draw_tc_count: 0,
            });
        }
        for plan in recorded {
            self.recording.record_plan(plan);
        }

        let mut all_events = pre_events;
        all_events.extend(trace.events.iter().cloned());

        // Puzzle round-limit check
        if let BattleMode::Puzzle { puzzle } = &self.mode
            && next.phase != DuelPhase::Finished
            && puzzle.max_rounds > 0
            && next.round > u32::from(puzzle.max_rounds)
        {
            next.phase = DuelPhase::Finished;
            all_events.push(ResolutionEvent::Finished(DuelOutcome::EnemyWin));
        }

        for ev in &all_events {
            if let ResolutionEvent::Finished(outcome) = ev {
                self.outcome = Some(outcome.clone());
            }
        }
        self.recording.record_events(all_events.iter().cloned());

        self.state = next;
        // Keep target aimed at an alive enemy if current target died.
        if self.target.is_none_or(|t| {
            !self
                .state
                .combatants
                .iter()
                .any(|c| c.seat == t && c.is_alive())
        }) {
            self.target = self
                .state
                .combatants
                .iter()
                .find(|c| c.seat.team == TeamSide::Enemy && c.is_alive())
                .map(|c| c.seat);
        }

        // Build clean step-by-step cinematic steps from `RoundTrace`!
        let mut steps: Vec<ResolutionStep> = trace
            .steps
            .into_iter()
            .filter(|s| match s.kind {
                ResolutionStepKind::RoundStart => s
                    .events
                    .iter()
                    .any(|e| matches!(e, ResolutionEvent::OverTimeTick { .. })),
                _ => true,
            })
            .collect();

        if speed == Speed::Instant || steps.is_empty() {
            for step in &steps {
                for ev in &step.events {
                    self.presenter.push([event_text(ev, spells, i18n, lang)]);
                }
            }
            self.cinematic = None;
        } else {
            let first_dur = step_duration_for(&steps[0].kind, speed);
            // Ensure RoundEnd reflects any puzzle timeout finish
            if let Some(last) = steps.last_mut() {
                last.post_step_state = self.state.clone();
            }
            self.cinematic = Some(RoundCinematic {
                pre_state,
                steps,
                step_idx: 0,
                step_elapsed: 0.0,
                step_duration: first_dur,
                step_started: false,
                impact_triggered: false,
            });
        }
        Ok(())
    }

    pub fn waiting(&self) -> bool {
        self.enemy.is_some()
    }

    pub fn replay(&self) -> &wdt_core::ReplayRecord {
        &self.recording.record
    }

    pub fn finished(&self) -> bool {
        self.state.phase == DuelPhase::Finished
    }
}

fn step_duration_for(kind: &ResolutionStepKind, speed: Speed) -> f32 {
    match (speed, kind) {
        (Speed::Instant, _) => 0.0,
        (Speed::Normal, ResolutionStepKind::SeatCast { .. }) => 1.35,
        (Speed::Normal, ResolutionStepKind::SeatPass | ResolutionStepKind::SeatStunned) => 0.55,
        (Speed::Normal, ResolutionStepKind::RoundStart | ResolutionStepKind::RoundEnd) => 0.32,
        (Speed::Fast, ResolutionStepKind::SeatCast { .. }) => 0.62,
        (Speed::Fast, ResolutionStepKind::SeatPass | ResolutionStepKind::SeatStunned) => 0.26,
        (Speed::Fast, ResolutionStepKind::RoundStart | ResolutionStepKind::RoundEnd) => 0.16,
    }
}

pub fn apply_battle_rewards(
    battle: &Battle,
    outcome: &DuelOutcome,
    career: &mut CareerState,
    spells: &SpellCatalog,
    i18n: &I18nCatalog,
    lang: &str,
) -> DuelResultState {
    let old_level = career.wizard.level.max(1);
    let mut xp_gained = 0u64;
    let mut gold_gained = 0u32;
    let mut first_clear = false;
    let mut unlocked_spells = Vec::new();
    let mut tp_gained = 0u8;
    let mut summary_note = None;

    match &battle.mode {
        BattleMode::CareerEncounter { encounter, .. } => {
            if *outcome == DuelOutcome::PlayerWin {
                first_clear = career.completed_encounters.insert(encounter.id.clone());
                let rewards = &encounter.first_clear_rewards;
                if first_clear {
                    xp_gained = rewards.xp.max(25);
                    gold_gained = rewards.gold.max(10);
                    for &sid in &rewards.spell_ids {
                        if let Some(sp) = spells.get(sid) {
                            if sp.source_kind == SpellSourceKind::TreasureCard {
                                *career.wizard.tc_inventory.entry(sid).or_insert(0) += 1;
                            } else {
                                career.wizard.learned_spells.insert(sid);
                            }
                            unlocked_spells.push(loc::spell_name(sp, i18n, lang));
                        }
                    }
                    for gear_id in &rewards.gear_ids {
                        career.unlock_gear(gear_id.clone());
                    }
                    if let Some(gear_id) = rewards.gear_ids.first() {
                        career.wizard.equipped_gear_id = gear_id.clone();
                    }
                } else {
                    xp_gained = (rewards.xp / 3).max(10);
                    gold_gained = (rewards.gold / 2).max(5);
                }
                career.wizard.experience = career.wizard.experience.saturating_add(xp_gained);
                career.wizard.gold = career.wizard.gold.saturating_add(gold_gained);
                let new_level = level_for_xp(career.wizard.experience).max(old_level);
                if new_level > old_level {
                    for lv in (old_level + 1)..=new_level {
                        if ARC1_TRAINING_LEVELS.contains(&lv) {
                            career.wizard.training_points =
                                career.wizard.training_points.saturating_add(1);
                            tp_gained = tp_gained.saturating_add(1);
                        }
                        for sp in &spells.spells {
                            if sp.school == career.wizard.school
                                && sp.source_kind == SpellSourceKind::Trained
                                && sp.required_level <= lv
                                && career.wizard.learned_spells.insert(sp.id)
                            {
                                unlocked_spells.push(loc::spell_name(sp, i18n, lang));
                            }
                        }
                    }
                    career.wizard.level = new_level;
                }
            } else {
                summary_note = Some(
                    pick(
                        lang,
                        "可以前往装备库换装、法术书调牌，或在多敌关卡开启队友集结后再次挑战。",
                        "可以前往裝備庫換裝、法術書調牌，或在多敵關卡開啟隊友集結後再次挑戰。",
                        "Swap gear, tune your deck, or enable Team-Up companions before retrying.",
                        "装備・デッキ調整や仲間集結(Team-Up)を活用して再挑戦しましょう。",
                    )
                    .to_owned(),
                );
            }
        }
        BattleMode::Puzzle { puzzle } => {
            summary_note = Some(if *outcome == DuelOutcome::PlayerWin {
                pick(
                    lang,
                    "完美达成战术必胜线！该残局已记录为已破解。",
                    "完美達成戰術必勝線！該殘局已記錄為已破解。",
                    "Winning tactical line solved! Puzzle recorded as cleared.",
                    "戦術パズルを鮮やかに解決しました！クリア記録を保存しました。",
                )
                .to_owned()
            } else {
                format!(
                    "{}: {}",
                    pick(lang, "提示", "提示", "Hint", "ヒント"),
                    tr(i18n, lang, &puzzle.description_key)
                )
            });
        }
        BattleMode::Tutorial { success_msg, .. } => {
            summary_note = Some(if *outcome == DuelOutcome::PlayerWin {
                success_msg.clone()
            } else {
                pick(
                    lang,
                    "别灰心，重新启动演练再试一次！",
                    "別灰心，重新啟動演練再試一次！",
                    "Give this guided drill another try!",
                    "もう一度演習に再挑戦してみましょう！",
                )
                .to_owned()
            });
        }
        BattleMode::FreeDuel(_) => {
            summary_note = Some(
                pick(
                    lang,
                    "本场决斗录像已自动保存，可点击「赛后AI复盘」查看教练诊断。",
                    "本場決鬥錄像已自動保存，可點擊「賽後AI復盤」查看教練診斷。",
                    "Replay saved automatically. Select AI Coach Review for mistake analysis.",
                    "リプレイを自動保存しました。「AIコーチ分析」で戦術を振り返れます。",
                )
                .to_owned(),
            );
        }
    }

    DuelResultState {
        outcome: outcome.clone(),
        mode_title: battle.title.clone(),
        first_clear,
        xp_gained,
        gold_gained,
        old_level,
        new_level: career.wizard.level.max(1),
        tp_gained,
        unlocked_spells,
        summary_note,
        has_next_stage: false,
        next_label: None,
        button_focus: 0,
    }
}

pub fn level_for_xp(xp: u64) -> u8 {
    let mut level = 1u8;
    let mut needed = 0u64;
    while level < ARC1_MAX_LEVEL {
        let step = 30u64 + u64::from(level) * 35;
        needed += step;
        if xp >= needed {
            level += 1;
        } else {
            break;
        }
    }
    level
}

pub fn normalize_career(career: &mut CareerState, spells: &SpellCatalog) {
    if career.wizard.level == 0 {
        career.wizard.level = 1;
    }
    if career.wizard.level > 1 || !career.completed_encounters.is_empty() {
        career.wizard.created = true;
    }
    if career.wizard.name.trim().is_empty() {
        career.wizard.name = "Young Wizard".to_owned();
    }
    if career.wizard.gold == 0 && career.completed_encounters.is_empty() {
        career.wizard.gold = 100;
    }
    if career.wizard.equipped_gear_id.is_empty() {
        career.wizard.equipped_gear_id = format!(
            "gear_wizard_city_{}_lv1",
            crate::theme::school_name(career.wizard.school).to_ascii_lowercase()
        );
    }
    career.unlock_gear(career.wizard.equipped_gear_id.clone());
    for sp in &spells.spells {
        if sp.school == career.wizard.school
            && sp.source_kind == SpellSourceKind::Trained
            && sp.required_level <= career.wizard.level
        {
            career.wizard.learned_spells.insert(sp.id);
        }
    }
}

pub fn build_starter_deck(
    school: School,
    level: u8,
    spells: &SpellCatalog,
    gear: &GearCatalog,
    learned: Option<&BTreeSet<SpellId>>,
) -> DeckList {
    let deck_gear = gear
        .decks
        .iter()
        .min_by_key(|d| d.max_cards)
        .expect("at least one deck gear");
    let mut candidates: Vec<&SpellDef> = spells
        .spells
        .iter()
        .filter(|s| {
            s.school == school
                && s.source_kind == SpellSourceKind::Trained
                && s.max_copies > 0
                && s.required_level <= level.max(1)
                && learned.is_none_or(|set| set.is_empty() || set.contains(&s.id))
        })
        .collect();
    if candidates.is_empty() {
        candidates = spells
            .spells
            .iter()
            .filter(|s| {
                s.school == school && s.source_kind == SpellSourceKind::Trained && s.max_copies > 0
            })
            .collect();
    }
    candidates.sort_by_key(|s| {
        let cost_rank: u8 = match s.pip_cost {
            wdt_model::PipCost::Fixed(c) => c,
            wdt_model::PipCost::AllPips => 9,
        };
        let utility_penalty: u8 = if s.effects.iter().any(|e| {
            matches!(
                e,
                EffectAtom::Damage { .. }
                    | EffectAtom::Drain { .. }
                    | EffectAtom::Dot { .. }
                    | EffectAtom::MultiHit { .. }
            )
        }) {
            0
        } else if s.effects.iter().any(|e| {
            matches!(
                e,
                EffectAtom::AddCharm {
                    kind: wdt_model::CharmKind::DamageMod,
                    value_bp,
                    ..
                } if *value_bp > 0
            ) || matches!(
                e,
                EffectAtom::AddWard {
                    kind: wdt_model::WardKind::Trap | wdt_model::WardKind::Shield,
                    ..
                }
            ) || matches!(e, EffectAtom::Heal { .. } | EffectAtom::Hot { .. })
        }) {
            1
        } else {
            2
        };
        (s.required_level, utility_penalty, cost_rank, s.id)
    });
    let mut main_cards = Vec::new();
    let mut room = deck_gear.max_cards.min(14);
    for sp in candidates.into_iter().take(5) {
        let copies = room
            .min(deck_gear.max_copies_per_spell)
            .min(sp.max_copies)
            .min(3);
        if copies > 0 {
            main_cards.push((sp.id, copies));
            room = room.saturating_sub(copies);
        }
    }
    DeckList {
        school,
        deck_gear_id: deck_gear.id.clone(),
        main_cards,
        sideboard_tc: Vec::new(),
        disabled_item_cards: Vec::new(),
    }
}

fn school_wand_hit(school: School, spells: &SpellCatalog) -> Option<SpellId> {
    let slug = format!(
        "item_wand_hit_{}",
        crate::theme::school_name(school).to_ascii_lowercase()
    );
    spells.spells.iter().find(|s| s.slug == slug).map(|s| s.id)
}

fn default_school_spells(school: School, level: u8, spells: &SpellCatalog) -> Vec<SpellId> {
    let mut list: Vec<&SpellDef> = spells
        .spells
        .iter()
        .filter(|s| {
            s.school == school
                && s.source_kind == SpellSourceKind::Trained
                && s.required_level <= level.max(1)
        })
        .collect();
    if list.is_empty() {
        list = spells
            .spells
            .iter()
            .filter(|s| s.school == school && s.source_kind == SpellSourceKind::Trained)
            .collect();
    }
    list.sort_by_key(|s| (s.required_level, s.id));
    list.into_iter().take(4).map(|s| s.id).collect()
}

fn find_spells_by_slugs(spells: &SpellCatalog, slugs: &[&str]) -> Vec<SpellId> {
    let mut out = Vec::new();
    for slug in slugs {
        if let Some(sp) = spells.spells.iter().find(|s| s.slug == *slug) {
            out.push(sp.id);
        }
    }
    if out.is_empty()
        && let Some(first) = spells.spells.first()
    {
        out.push(first.id);
    }
    out
}

fn best_gear_preset<'a>(
    gear: &'a GearCatalog,
    equipped_id: &str,
    school: School,
    level: u8,
) -> Option<&'a wdt_model::GearPreset> {
    gear.gear_presets
        .iter()
        .find(|g| g.id == equipped_id && g.stats.max_hp > 0)
        .or_else(|| {
            gear.gear_presets
                .iter()
                .filter(|g| g.school == Some(school) && g.stats.max_hp > 0 && g.level <= level)
                .max_by_key(|g| g.level)
        })
        .or_else(|| {
            gear.gear_presets
                .iter()
                .filter(|g| g.school == Some(school) && g.stats.max_hp > 0)
                .min_by_key(|g| g.level)
        })
}

fn fallback_gear_stats(level: u8) -> GearStats {
    GearStats {
        max_hp: 415u16.saturating_add(u16::from(level.saturating_sub(1)) * 45),
        starting_white_pips: 1,
        starting_power_pips: u8::from(level >= 15),
        power_pip_chance: (level * 2).min(80),
        ..GearStats::default()
    }
}

fn free_duel_combatant(
    seat: SeatId,
    school: School,
    spells: &SpellCatalog,
    gear: &GearCatalog,
    rng: &mut Mulberry32,
) -> Result<CombatantState, String> {
    let preset = gear
        .gear_presets
        .iter()
        .filter(|g| g.school == Some(school) && g.stats.max_hp > 0)
        .min_by_key(|g| g.level)
        .ok_or_else(|| format!("Missing duel gear for {school:?}"))?;
    let deck = gear
        .decks
        .iter()
        .min_by_key(|d| d.max_cards)
        .ok_or("Missing starter deck gear")?;
    let mut same_school: Vec<_> = spells
        .spells
        .iter()
        .filter(|s| {
            s.school == school && s.source_kind == SpellSourceKind::Trained && s.max_copies > 0
        })
        .collect();
    same_school.sort_by_key(|s| (s.required_level, s.id));
    let side: Vec<_> = spells
        .spells
        .iter()
        .filter(|s| {
            s.school == school && s.source_kind == SpellSourceKind::TreasureCard && s.max_copies > 0
        })
        .take(usize::from(deck.max_tc.min(4)))
        .map(|s| (s.id, 1))
        .collect();
    let mut main = BTreeMap::new();
    let mut room = deck.max_cards;
    for spell in same_school.into_iter().take(8) {
        let copies = room.min(deck.max_copies_per_spell.min(spell.max_copies).min(3));
        if copies > 0 {
            main.insert(spell.id, copies);
            room -= copies;
        }
    }
    let recipe = DeckList {
        school,
        deck_gear_id: deck.id.clone(),
        main_cards: main.into_iter().collect(),
        sideboard_tc: side,
        disabled_item_cards: Vec::new(),
    };
    DeckValidator::validate(&recipe, spells, gear, None)
        .map_err(|errors| format!("Starter deck: {errors:?}"))?;
    let mut draw_pile: Vec<_> = recipe
        .main_cards
        .iter()
        .flat_map(|&(id, n)| std::iter::repeat_n(id, usize::from(n)))
        .collect();
    draw_pile.extend(deck.item_cards.iter().copied());
    draw_pile.extend(preset.item_cards.iter().copied());
    if let Some(wand_id) = school_wand_hit(school, spells)
        && !draw_pile.contains(&wand_id)
    {
        draw_pile.push(wand_id);
    }
    shuffle_slice(&mut draw_pile, rng);
    let hand: Vec<_> = draw_pile.drain(..draw_pile.len().min(7)).collect();
    let hand_source = hand
        .iter()
        .map(|spell_id| {
            spells
                .get(*spell_id)
                .map_or(SpellSourceKind::Trained, |s| s.source_kind)
        })
        .collect();
    let stats = &preset.stats;
    Ok(CombatantState {
        seat,
        school,
        hp: stats.max_hp,
        max_hp: stats.max_hp,
        gear: stats.clone(),
        white_pips: stats.starting_white_pips.max(1),
        power_pips: stats.starting_power_pips,
        hand,
        hand_source,
        charms: Vec::new(),
        wards: Vec::new(),
        over_time: Vec::new(),
        stun_rounds: 0,
        stun_immune: false,
        draw_pile,
        sideboard: recipe.sideboard_tc.into_iter().map(|(id, _)| id).collect(),
        discard_pile: Vec::new(),
        spent_tc_pile: Vec::new(),
        minion_owner: None,
    })
}

fn shuffle_slice<T>(slice: &mut [T], rng: &mut Mulberry32) {
    for i in (1..slice.len()).rev() {
        slice.swap(i, rng.next_u32() as usize % (i + 1));
    }
}

fn parse_difficulty(raw: &str) -> AiDifficulty {
    match raw.trim().to_ascii_lowercase().as_str() {
        "initiate" => AiDifficulty::Initiate,
        "adept" => AiDifficulty::Adept,
        "grandmaster" => AiDifficulty::Grandmaster,
        _ => AiDifficulty::Apprentice,
    }
}

fn parse_spell_id_list(val: Option<&serde_json::Value>, spells: &SpellCatalog) -> Vec<SpellId> {
    val.and_then(serde_json::Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(serde_json::Value::as_u64)
                .map(|n| SpellId(n as u16))
                .filter(|id| spells.get(*id).is_some())
                .collect()
        })
        .unwrap_or_default()
}

fn parse_hanging_list(val: Option<&serde_json::Value>, is_charm: bool) -> Vec<HangingEffect> {
    let Some(arr) = val.and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (idx, item) in arr.iter().enumerate() {
        let kind_str = item
            .get("kind")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(if is_charm { "charm" } else { "trap" });
        let kind = match kind_str {
            "charm" => HangingEffectKind::Charm,
            "trap" => HangingEffectKind::Trap,
            "shield" => HangingEffectKind::Shield,
            "prism" => HangingEffectKind::Prism,
            "absorb" => HangingEffectKind::Absorb,
            "dispel" => HangingEffectKind::Dispel,
            "accuracy" => HangingEffectKind::Accuracy,
            "heal_modifier" => HangingEffectKind::HealModifier,
            "stun_block" => HangingEffectKind::StunBlock,
            _ => {
                if is_charm {
                    HangingEffectKind::Charm
                } else {
                    HangingEffectKind::Trap
                }
            }
        };
        let school = item
            .get("school")
            .or_else(|| item.get("from"))
            .and_then(serde_json::Value::as_str)
            .and_then(parse_school_slug)
            .unwrap_or(School::Universal);
        let prism_to = item
            .get("to")
            .and_then(serde_json::Value::as_str)
            .and_then(parse_school_slug);
        let value_bp = item
            .get("value_bp")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0) as i32;
        let remaining = item
            .get("amount")
            .or_else(|| item.get("remaining"))
            .and_then(serde_json::Value::as_u64)
            .map(|v| v as u16);
        let charges = item
            .get("charges")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(if kind == HangingEffectKind::StunBlock {
                2
            } else {
                1
            }) as u8;
        out.push(HangingEffect {
            spell_id: SpellId(900 + idx as u16),
            source_kind: SpellSourceKind::Trained,
            school,
            value_bp,
            kind,
            remaining,
            prism_to,
            charges,
        });
    }
    out
}

pub fn pile(
    name: &str,
    cards: &[SpellId],
    spells: &SpellCatalog,
    i18n: &I18nCatalog,
    lang: &str,
    lines: &mut Vec<String>,
) {
    let mut counts = BTreeMap::new();
    for &id in cards {
        let label = spells
            .get(id)
            .map_or_else(|| format!("#{}", id.0), |s| loc::spell_name(s, i18n, lang));
        *counts.entry(label).or_insert(0usize) += 1;
    }
    lines.push(format!("▸ {name} ({})", cards.len()));
    if counts.is_empty() {
        lines.push(format!(
            "    {}",
            pick(lang, "(空)", "(空)", "(empty)", "(空)")
        ));
    } else {
        lines.extend(
            counts
                .into_iter()
                .map(|(label, count)| format!("    {count}× {label}")),
        );
    }
}
