// SPDX-License-Identifier: GPL-3.0-only

use std::io::{self, BufRead, Write};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::thread::{self, JoinHandle};

use wdt_core::{BotView, CastOrPass, TargetChoice, TeamSide, WDPos};

use crate::{
    AiDifficulty, SearchConfig, TeamRole, choose_plan_cancellable, mcts::generate_legal_plans,
};

pub const ENGINE_NAME: &str = "wdt-engine";
pub const WDI_PROTOCOL_VERSION: &str = "WDI v1";

struct SearchJob {
    id: u64,
    cancel: Arc<AtomicBool>,
    handle: JoinHandle<Option<crate::PlanSearchResult>>,
}

enum EngineEvent {
    Line(String),
    Eof,
    SearchDone(u64, Option<crate::PlanSearchResult>),
}

pub fn run_wdi_stdio(
    reader: &mut (impl BufRead + Send),
    writer: &mut impl Write,
) -> io::Result<()> {
    thread::scope(|scope| {
        let (events_tx, events_rx) = mpsc::channel();
        let reader_tx = events_tx.clone();
        scope.spawn(move || {
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => {
                        let _ = reader_tx.send(EngineEvent::Eof);
                        break;
                    }
                    Ok(_) => {
                        let quit = line.trim() == "quit";
                        if reader_tx.send(EngineEvent::Line(line.clone())).is_err() || quit {
                            break;
                        }
                    }
                }
            }
        });

        let mut position: Option<BotView> = None;
        let mut config = SearchConfig::default();
        let spells = Arc::new(wdt_model::SpellCatalog::embedded());
        let mut search: Option<SearchJob> = None;
        let mut next_job_id = 1u64;

        while let Ok(event) = events_rx.recv() {
            let command = match event {
                EngineEvent::Line(line) => line.trim().to_owned(),
                EngineEvent::Eof => {
                    stop_search(&mut search);
                    return Ok(());
                }
                EngineEvent::SearchDone(id, result) => {
                    if search.as_ref().is_some_and(|job| job.id == id) {
                        if let Some(job) = search.take() {
                            let _ = job.handle.join();
                        }
                        write_result(writer, result.as_ref())?;
                        writer.flush()?;
                    }
                    continue;
                }
            };

            match command.as_str() {
                "wdi" => writer.write_all(b"id name wdt-engine\nid author WDT\noption name Difficulty type combo default apprentice var apprentice var initiate var adept var grandmaster\noption name Samples type spin default 4 min 1 max 32\noption name Seed type spin default 0 min 0 max 18446744073709551615\noption name TeamRole type combo default flex var hitter var buffer var healer var disruptor var flex\nprotocol WDI v1\nwdiok\n")?,
                "isready" => writer.write_all(b"readyok\n")?,
                "wdinewgame" => {
                    stop_search(&mut search);
                    writer.write_all(b"ok\n")?;
                }
                "legal" => {
                    let response = if let Some(view) = &position {
                        let tokens: Vec<String> = generate_legal_plans(view, &spells)
                            .iter()
                            .map(|p| format_move(&p.action))
                            .collect();
                        format!("legal {}\n", tokens.join(" "))
                    } else {
                        "error position_required\n".into()
                    };
                    writer.write_all(response.as_bytes())?;
                }
                "eval" => {
                    let response = if let Some(view) = &position {
                        format!("eval round {} seats {}\n", view.round, view.combatants.len())
                    } else {
                        "error position_required\n".into()
                    };
                    writer.write_all(response.as_bytes())?;
                }
                "stop" => {
                    stop_search(&mut search);
                    writer.write_all(b"bestmove pass\n")?;
                }
                "quit" => {
                    if let Some(job) = search.take() {
                        let result = job.handle.join().expect("search worker does not panic");
                        write_result(writer, result.as_ref())?;
                    }
                    return Ok(());
                }
                command if command.starts_with("setoption name ") => {
                    let response = if set_option(command, &mut config) {
                        "ok\n"
                    } else {
                        "error invalid_option\n"
                    };
                    writer.write_all(response.as_bytes())?;
                }
                command if command.starts_with("position wdpos ") => {
                    let encoded = command
                        .strip_prefix("position wdpos ")
                        .expect("prefix checked");
                    match WDPos::parse_masked_strict(encoded) {
                        Ok(view) => {
                            position = Some(view);
                            writer.write_all(b"ok\n")?;
                        }
                        Err(_) => {
                            position = None;
                            writer.write_all(b"error invalid_position\n")?;
                        }
                    }
                }
                command if command == "go" || command.starts_with("go ") => {
                    let Some(view) = position.clone() else {
                        writer.write_all(b"error position_required\n")?;
                        writer.flush()?;
                        continue;
                    };
                    apply_go_options(command, &mut config);
                    stop_search(&mut search);
                    let cancel = Arc::new(AtomicBool::new(false));
                    let worker_cancel = Arc::clone(&cancel);
                    let worker_spells = Arc::clone(&spells);
                    let worker_config = config;
                    let worker_tx = events_tx.clone();
                    let job_id = next_job_id;
                    next_job_id = next_job_id.wrapping_add(1);
                    let handle = thread::spawn(move || {
                        let result = choose_plan_cancellable(
                            &view,
                            &worker_spells,
                            worker_config,
                            &worker_cancel,
                        );
                        let _ = worker_tx.send(EngineEvent::SearchDone(job_id, result.clone()));
                        result
                    });
                    search = Some(SearchJob {
                        id: job_id,
                        cancel,
                        handle,
                    });
                }
                "" => {}
                _ => writer.write_all(b"error unknown_command\n")?,
            }
            writer.flush()?;
        }
        Ok(())
    })
}

fn stop_search(search: &mut Option<SearchJob>) {
    if let Some(job) = search.take() {
        job.cancel.store(true, Ordering::Relaxed);
        let _ = job.handle.join();
    }
}

fn format_move(action: &CastOrPass) -> String {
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

fn write_result(
    writer: &mut impl Write,
    result: Option<&crate::PlanSearchResult>,
) -> io::Result<()> {
    if let Some(result) = result {
        writeln!(
            writer,
            "info samples {} wp {} stk {} pv {}",
            result.samples,
            result.win_probability_bp,
            result.turns_to_lethal.unwrap_or(0),
            result.principal_variation.join(" ")
        )?;
        let token = format_move(&result.plan.action);
        return writeln!(writer, "bestmove {token}");
    }
    writer.write_all(b"bestmove pass\n")
}

fn set_option(command: &str, config: &mut SearchConfig) -> bool {
    let Some((name, value)) = command
        .strip_prefix("setoption name ")
        .and_then(|value| value.split_once(" value "))
    else {
        return false;
    };
    match (
        name.trim().to_ascii_lowercase().as_str(),
        value.trim().to_ascii_lowercase().as_str(),
    ) {
        ("difficulty", "apprentice") => config.difficulty = AiDifficulty::Apprentice,
        ("difficulty", "initiate") => config.difficulty = AiDifficulty::Initiate,
        ("difficulty", "adept") => config.difficulty = AiDifficulty::Adept,
        ("difficulty", "grandmaster") => config.difficulty = AiDifficulty::Grandmaster,
        ("samples", value) => {
            config.samples = match value.parse::<u32>() {
                Ok(samples @ 1..=32) => samples,
                _ => return false,
            }
        }
        ("seed", value) => {
            config.seed = match value.parse() {
                Ok(seed) => seed,
                Err(_) => return false,
            }
        }
        ("teamrole", "hitter") => config.team_role = TeamRole::Hitter,
        ("teamrole", "buffer") => config.team_role = TeamRole::Buffer,
        ("teamrole", "healer") => config.team_role = TeamRole::Healer,
        ("teamrole", "disruptor") => config.team_role = TeamRole::Disruptor,
        ("teamrole", "flex") => config.team_role = TeamRole::Flex,
        _ => return false,
    }
    true
}

fn apply_go_options(command: &str, config: &mut SearchConfig) {
    let tokens = command.split_whitespace().collect::<Vec<_>>();
    for pair in tokens.windows(2) {
        match pair[0] {
            "movetime" => config.time_budget_ms = pair[1].parse().unwrap_or(config.time_budget_ms),
            "samples" => config.samples = pair[1].parse().unwrap_or(config.samples),
            "seed" => config.seed = pair[1].parse().unwrap_or(config.seed),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use wdt_core::{SeatId, TeamSide, bot_view::PublicCombatant};

    #[test]
    fn protocol_round_trip_accepts_masked_position_and_rejects_leak() {
        let view = BotView {
            observer: SeatId {
                team: TeamSide::Player,
                slot: 0,
            },
            round: 1,
            first_team: TeamSide::Player,
            globals: Vec::new(),
            combatants: vec![PublicCombatant {
                seat: SeatId {
                    team: TeamSide::Player,
                    slot: 0,
                },
                school: wdt_model::School::Fire,
                gear: Default::default(),
                hp: 100,
                max_hp: 100,
                white_pips: 1,
                power_pips: 0,
                hand_count: 0,
                stun_rounds: 0,
                charms: Vec::new(),
                wards: Vec::new(),
            }],
            observer_hand: Vec::new(),
            observer_hand_source: Vec::new(),
            observer_sideboard: Vec::new(),
            observer_draw_counts: BTreeMap::new(),
        };
        let encoded = WDPos::Masked(view).encode().unwrap();
        let input = format!("wdi\nisready\nposition wdpos {encoded}\ngo samples 1\nstop\nquit\n");
        let mut output = Vec::new();
        run_wdi_stdio(&mut input.as_bytes(), &mut output).unwrap();
        let output = String::from_utf8(output).unwrap();
        assert!(output.contains("wdiok"));
        assert!(output.contains("readyok"));
        assert!(output.contains("bestmove pass"));
        assert!(
            WDPos::parse_masked_strict("v1:{\"visibility\":\"masked\",\"position\":{\"hand\":[]}}")
                .is_err()
        );
    }

    #[test]
    fn protocol_emits_real_cast_bestmove_when_holding_attack() {
        let view = BotView {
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
                    school: wdt_model::School::Fire,
                    gear: Default::default(),
                    hp: 400,
                    max_hp: 400,
                    white_pips: 2,
                    power_pips: 0,
                    hand_count: 1,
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
                    hp: 100,
                    max_hp: 100,
                    white_pips: 1,
                    power_pips: 0,
                    hand_count: 0,
                    stun_rounds: 0,
                    charms: Vec::new(),
                    wards: Vec::new(),
                },
            ],
            observer_hand: vec![wdt_model::SpellId(34)],
            observer_hand_source: vec![wdt_model::SpellSourceKind::Trained],
            observer_sideboard: Vec::new(),
            observer_draw_counts: BTreeMap::new(),
        };
        let encoded = WDPos::Masked(view).encode().unwrap();
        let input = format!("wdi\nposition wdpos {encoded}\nlegal\ngo samples 2\nquit\n");
        let mut output = Vec::new();
        run_wdi_stdio(&mut input.as_bytes(), &mut output).unwrap();
        let output = String::from_utf8(output).unwrap();
        assert!(output.contains("legal cast:0:B0"));
        assert!(output.contains("bestmove cast:0:B0"));
    }
}
