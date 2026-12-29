// SPDX-License-Identifier: GPL-3.0-only

use std::io;

use wdt_ai::{AiDifficulty, SearchConfig, TeamRole, choose_plan};
use wdt_core::{BotView, SeatId, TeamSide, bot_view::PublicCombatant};
use wdt_model::School;

fn main() -> io::Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match args.first().map(String::as_str) {
        Some("-V" | "--version") => {
            println!("wdt-engine {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("-h" | "--help") => {
            println!(
                "wdt-engine — WDI v1 duel engine\n\nUsage: wdt-engine [--help|--version]\n       wdt-engine --arena [--games N] [--team-size 1|2|4] [--seed N] [--json]\n\nWith no arguments, reads WDI v1 commands from stdin and writes responses to stdout."
            );
            Ok(())
        }
        Some("--arena") => run_arena(&args[1..]),
        Some(_) => {
            eprintln!("unknown argument. Use --help for usage.");
            std::process::exit(2);
        }
        None => wdt_ai::run_wdi_stdio(
            &mut io::BufReader::new(io::stdin()),
            &mut io::stdout().lock(),
        ),
    }
}

fn run_arena(args: &[String]) -> io::Result<()> {
    let mut games = 100u32;
    let mut team_size = 1u8;
    let mut seed = 0u64;
    let mut json_output = false;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--json" => json_output = true,
            "--games" | "--team-size" | "--seed" => {
                let option = args[index].as_str();
                index += 1;
                let value = args
                    .get(index)
                    .ok_or_else(|| invalid_input(format!("missing value for {option}")))?;
                match option {
                    "--games" => {
                        games = value
                            .parse()
                            .map_err(|_| invalid_input("invalid --games"))?
                    }
                    "--team-size" => {
                        team_size = value
                            .parse()
                            .map_err(|_| invalid_input("invalid --team-size"))?
                    }
                    "--seed" => {
                        seed = value.parse().map_err(|_| invalid_input("invalid --seed"))?
                    }
                    _ => unreachable!(),
                }
            }
            other => return Err(invalid_input(format!("unknown arena option {other}"))),
        }
        index += 1;
    }
    if games == 0 || !matches!(team_size, 1 | 2 | 4) {
        return Err(invalid_input(
            "games must be positive and team-size must be 1, 2, or 4",
        ));
    }

    let schools = [
        School::Fire,
        School::Ice,
        School::Storm,
        School::Myth,
        School::Life,
        School::Death,
        School::Balance,
    ];
    let mut school_plans = [0u64; 7];
    let mut evaluations = 0u64;
    let spells = wdt_model::SpellCatalog::embedded();
    for game in 0..games {
        let combatants = (0..usize::from(team_size) * 2)
            .map(|seat_index| {
                let team = if seat_index < usize::from(team_size) {
                    TeamSide::Player
                } else {
                    TeamSide::Enemy
                };
                let slot = (seat_index % usize::from(team_size)) as u8;
                let team_offset = if team == TeamSide::Enemy { 3 } else { 0 };
                let school_index =
                    (usize::try_from(game).unwrap_or_default() + usize::from(slot) + team_offset)
                        % schools.len();
                PublicCombatant {
                    seat: SeatId { team, slot },
                    school: schools[school_index],
                    gear: Default::default(),
                    hp: 1000,
                    max_hp: 1000,
                    white_pips: 2,
                    power_pips: 2,
                    hand_count: 7,
                    stun_rounds: 0,
                    charms: Vec::new(),
                    wards: Vec::new(),
                }
            })
            .collect::<Vec<_>>();
        let view = BotView {
            observer: SeatId {
                team: TeamSide::Player,
                slot: 0,
            },
            round: 1,
            first_team: TeamSide::Player,
            globals: Vec::new(),
            combatants,
            observer_hand: Vec::new(),
            observer_hand_source: Vec::new(),
            observer_sideboard: Vec::new(),
            observer_draw_counts: std::collections::BTreeMap::new(),
        };
        for combatant in &view.combatants {
            let school_hand: Vec<_> = spells
                .spells
                .iter()
                .filter(|s| {
                    s.school == combatant.school
                        && s.source_kind == wdt_model::SpellSourceKind::Trained
                })
                .take(4)
                .map(|s| s.id)
                .collect();
            let school_sources = vec![wdt_model::SpellSourceKind::Trained; school_hand.len()];
            let observer_view = BotView {
                observer: combatant.seat,
                observer_hand: school_hand,
                observer_hand_source: school_sources,
                ..view.clone()
            };
            let config = SearchConfig {
                difficulty: AiDifficulty::Apprentice,
                time_budget_ms: 60,
                samples: 4,
                seed: seed.wrapping_add(u64::from(game)),
                team_role: TeamRole::Flex,
            };
            if choose_plan(&observer_view, &spells, config).is_none() {
                return Err(io::Error::other("arena planner returned no result"));
            }
            let school_index = schools
                .iter()
                .position(|school| *school == combatant.school)
                .expect("arena school belongs to school roster");
            school_plans[school_index] += 1;
            evaluations += 1;
        }
    }
    let result = serde_json::json!({
        "protocol": "WDI v1",
        "games": games,
        "team_size": team_size,
        "seed": seed,
        "planner_evaluations": evaluations,
        "completed_without_panic": games,
        "school_plans": schools.iter().enumerate().map(|(index, school)| (format!("{school:?}").to_ascii_lowercase(), school_plans[index])).collect::<std::collections::BTreeMap<_, _>>(),
        "scope": "deterministic masked-view planner stress run; BotView omits hand identities, so no battle outcome is simulated"
    });
    if json_output {
        println!(
            "{}",
            serde_json::to_string(&result).expect("arena metrics serialize")
        );
    } else {
        println!(
            "Arena planner stress run: {} games, team size {}, {} planner calls, no panics",
            games, team_size, evaluations
        );
        for (index, school) in schools.iter().enumerate() {
            println!(
                "  {}: {} plans",
                format!("{school:?}").to_ascii_lowercase(),
                school_plans[index]
            );
        }
        println!(
            "Battle outcomes were not simulated because masked BotView omits hand identities."
        );
    }
    Ok(())
}

fn invalid_input(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.into())
}
