// SPDX-License-Identifier: GPL-3.0-only

use std::{
    io::{self, BufRead, BufReader, Write},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

use wdt_ai::AiDifficulty;
use wdt_core::{BotView, CastOrPass, RoundPlan, SeatId, TargetChoice, TeamSide, WDPos};

struct Engine {
    child: Child,
    input: ChildStdin,
    output: Receiver<io::Result<String>>,
}

impl Engine {
    fn spawn(command: &str) -> io::Result<Self> {
        let mut command = Command::new(command);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let input = child.stdin.take().expect("piped engine stdin");
        let stdout = child.stdout.take().expect("piped engine stdout");
        let (tx, output) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            input,
            output,
        })
    }

    fn send(&mut self, command: &str) -> Result<(), String> {
        writeln!(self.input, "{command}")
            .and_then(|()| self.input.flush())
            .map_err(|e| e.to_string())
    }

    fn expect(&self, predicate: impl Fn(&str) -> bool) -> Result<String, String> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let line = self
                .output
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .map_err(|error| format!("WDI response: {error}"))?
                .map_err(|error| error.to_string())?;
            let trimmed = line.trim();
            if trimmed.starts_with("error ") {
                return Err(format!("WDI: {trimmed}"));
            }
            if predicate(trimmed) {
                return Ok(trimmed.to_owned());
            }
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn plans(
    command: &str,
    views: &[BotView],
    difficulty: AiDifficulty,
    budget: u64,
) -> Result<Vec<RoundPlan>, String> {
    let mut engine = Engine::spawn(command).map_err(|error| format!("{command}: {error}"))?;
    engine.send("wdi")?;
    engine.expect(|s| s == "wdiok")?;
    engine.send(&format!(
        "setoption name Difficulty value {}",
        format!("{difficulty:?}").to_ascii_lowercase()
    ))?;
    engine.send("wdinewgame")?;
    engine.send("isready")?;
    engine.expect(|s| s == "readyok")?;
    let mut plans = Vec::new();
    for view in views {
        let masked = WDPos::Masked(view.clone())
            .encode()
            .map_err(|error| error.to_string())?;
        engine.send(&format!("position wdpos {masked}"))?;
        engine.send(&format!("go movetime {budget}"))?;
        let response = engine.expect(|s| s.starts_with("bestmove "))?;
        plans.push(RoundPlan {
            seat: view.observer,
            discards: Vec::new(),
            draw_tc_count: 0,
            action: parse_move(response.trim_start_matches("bestmove "))?,
        });
    }
    engine.send("quit")?;
    Ok(plans)
}

fn parse_move(token: &str) -> Result<CastOrPass, String> {
    if token == "pass" {
        return Ok(CastOrPass::Pass);
    }
    let invalid = || format!("Unsupported WDI bestmove: {token}");
    let mut parts = token.split(':');
    let first = parts.next().ok_or_else(invalid)?;
    let index = if first == "cast" {
        parts.next().ok_or_else(invalid)?
    } else {
        first
    };
    let hand_index = index.parse().map_err(|_| invalid())?;
    let target = match parts.next().ok_or_else(invalid)? {
        "all_enemies" => TargetChoice::AllEnemies,
        "all_allies" => TargetChoice::AllAllies,
        "self" => TargetChoice::SelfSeat,
        "global" => TargetChoice::Global,
        "own_minion" => TargetChoice::OwnMinion,
        seat => {
            let team = match seat.as_bytes().first() {
                Some(b'A') => TeamSide::Player,
                Some(b'B') => TeamSide::Enemy,
                _ => return Err(invalid()),
            };
            let slot: u8 = seat[1..].parse().map_err(|_| invalid())?;
            if slot >= 4 {
                return Err(invalid());
            }
            TargetChoice::Seat(SeatId { team, slot })
        }
    };
    if parts.next().is_some() {
        return Err(invalid());
    }
    Ok(CastOrPass::Cast { hand_index, target })
}
