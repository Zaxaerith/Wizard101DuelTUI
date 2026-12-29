// SPDX-License-Identifier: GPL-3.0-only

use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use wdt_core::{CoreError, ReplayRecord, ResolutionEvent};
use wdt_model::{GearCatalog, SpellCatalog};

use crate::SearchConfig;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoachTag {
    WastedHighMultiplierTrap,
    WrongLifoPrismOrder,
    MissedPowerPipTempo,
    NoReshuffleDeckOut,
    OverkillResourceWaste,
    BadFizzleRisk,
    TeammateTrapCollision,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoachRating {
    Excellent,
    #[default]
    Good,
    Mixed,
    NeedsWork,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoachReport {
    pub rating: CoachRating,
    pub tags: Vec<CoachTag>,
    pub summary: String,
    pub plans_reviewed: u32,
    pub plan_accuracy_bp: u16,
    pub delta_wp_bp: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CoachEvidence {
    pub wasted_high_multiplier_trap: bool,
    pub wrong_lifo_prism_order: bool,
    pub missed_power_pip_tempo: bool,
    pub no_reshuffle_deck_out: bool,
    pub overkill_resource_waste: bool,
    pub bad_fizzle_risk: bool,
    pub teammate_trap_collision: bool,
}

pub fn scan_duel_coach(
    record: &ReplayRecord,
    spells: &SpellCatalog,
    gear: &GearCatalog,
    config: SearchConfig,
    cancel: &AtomicBool,
) -> Result<CoachReport, CoreError> {
    scan_duel_coach_with_progress(record, spells, gear, config, cancel, |_, _| {})
}

pub fn scan_duel_coach_with_progress<F>(
    record: &ReplayRecord,
    _spells: &SpellCatalog,
    _gear: &GearCatalog,
    _config: SearchConfig,
    cancel: &AtomicBool,
    mut progress: F,
) -> Result<CoachReport, CoreError>
where
    F: FnMut(u32, u32),
{
    let total = record.plans.len() as u32;
    let mut matched = 0u32;
    for (index, plan) in record.plans.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err(CoreError::NotImplemented);
        }
        let action_matches = match &plan.action {
            wdt_core::CastOrPass::Pass => record.events.iter().any(
                |event| matches!(event, ResolutionEvent::Passed { seat } if *seat == plan.seat),
            ),
            wdt_core::CastOrPass::Cast { .. } => record.events.iter().any(|event| {
                matches!(event,
                    ResolutionEvent::SpellCast { seat, .. }
                    | ResolutionEvent::SpellFizzled { seat }
                    | ResolutionEvent::SpellDispelled { seat }
                    if *seat == plan.seat
                )
            }),
        };
        matched += if action_matches { 1 } else { 0 };
        progress(index as u32 + 1, total);
    }
    if total == 0 {
        progress(0, 0);
    }
    let evidence = CoachEvidence {
        bad_fizzle_risk: record
            .events
            .iter()
            .any(|event| matches!(event, ResolutionEvent::SpellFizzled { .. })),
        ..CoachEvidence::default()
    };
    let tags = tags_from_evidence(evidence);
    let plan_accuracy_bp = if total == 0 {
        10_000
    } else {
        ((u64::from(matched) * 10_000) / u64::from(total)) as u16
    };
    let rating = match (plan_accuracy_bp, tags.len()) {
        (9_000..=10_000, 0) => CoachRating::Excellent,
        (7_000.., 0..=1) => CoachRating::Good,
        (4_000.., 0..=3) => CoachRating::Mixed,
        _ => CoachRating::NeedsWork,
    };
    Ok(CoachReport {
        rating,
        tags,
        summary: "Replay actions checked against recorded resolution events; unavailable BotView evidence was not inferred.".into(),
        plans_reviewed: total,
        plan_accuracy_bp,
        delta_wp_bp: 0,
    })
}

pub fn tags_from_evidence(evidence: CoachEvidence) -> Vec<CoachTag> {
    [
        (
            evidence.wasted_high_multiplier_trap,
            CoachTag::WastedHighMultiplierTrap,
        ),
        (
            evidence.wrong_lifo_prism_order,
            CoachTag::WrongLifoPrismOrder,
        ),
        (
            evidence.missed_power_pip_tempo,
            CoachTag::MissedPowerPipTempo,
        ),
        (evidence.no_reshuffle_deck_out, CoachTag::NoReshuffleDeckOut),
        (
            evidence.overkill_resource_waste,
            CoachTag::OverkillResourceWaste,
        ),
        (evidence.bad_fizzle_risk, CoachTag::BadFizzleRisk),
        (
            evidence.teammate_trap_collision,
            CoachTag::TeammateTrapCollision,
        ),
    ]
    .into_iter()
    .filter_map(|(present, tag)| present.then_some(tag))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_wasted_high_multiplier_trap() {
        assert!(
            tags_from_evidence(CoachEvidence {
                wasted_high_multiplier_trap: true,
                ..CoachEvidence::default()
            })
            .contains(&CoachTag::WastedHighMultiplierTrap)
        );
    }

    #[test]
    fn detects_wrong_lifo_prism_order() {
        assert!(
            tags_from_evidence(CoachEvidence {
                wrong_lifo_prism_order: true,
                ..CoachEvidence::default()
            })
            .contains(&CoachTag::WrongLifoPrismOrder)
        );
    }

    #[test]
    fn detects_missed_power_pip_tempo() {
        assert!(
            tags_from_evidence(CoachEvidence {
                missed_power_pip_tempo: true,
                ..CoachEvidence::default()
            })
            .contains(&CoachTag::MissedPowerPipTempo)
        );
    }

    #[test]
    fn detects_no_reshuffle_deck_out() {
        assert!(
            tags_from_evidence(CoachEvidence {
                no_reshuffle_deck_out: true,
                ..CoachEvidence::default()
            })
            .contains(&CoachTag::NoReshuffleDeckOut)
        );
    }

    #[test]
    fn detects_overkill_resource_waste() {
        assert!(
            tags_from_evidence(CoachEvidence {
                overkill_resource_waste: true,
                ..CoachEvidence::default()
            })
            .contains(&CoachTag::OverkillResourceWaste)
        );
    }

    #[test]
    fn detects_bad_fizzle_risk() {
        assert!(
            tags_from_evidence(CoachEvidence {
                bad_fizzle_risk: true,
                ..CoachEvidence::default()
            })
            .contains(&CoachTag::BadFizzleRisk)
        );
    }

    #[test]
    fn detects_teammate_trap_collision() {
        assert!(
            tags_from_evidence(CoachEvidence {
                teammate_trap_collision: true,
                ..CoachEvidence::default()
            })
            .contains(&CoachTag::TeammateTrapCollision)
        );
    }
}
