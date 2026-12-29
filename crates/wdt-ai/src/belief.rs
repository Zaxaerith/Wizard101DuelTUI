// SPDX-License-Identifier: GPL-3.0-only

use wdt_core::{BotView, SeatId};
use wdt_model::{MAX_HAND_SIZE, School, SpellCatalog, SpellId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SampledCombatant {
    pub seat: SeatId,
    pub school: School,
    pub hp: u16,
    pub white_pips: u8,
    pub power_pips: u8,
    pub hidden_hand: Vec<SpellId>,
}

impl SampledCombatant {
    /// Returns true when the opponent's public hand count is 0 (empty hand / about to redraw),
    /// indicating minimal immediate burst threat this round.
    pub fn is_low_threat_empty_hand(&self) -> bool {
        self.hidden_hand.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HiddenWorld {
    pub sample_index: u32,
    pub opponents: Vec<SampledCombatant>,
}

/// Samples only unknown opponent hands from the catalog and masked public view.
/// The local PRNG seed is derived from public data and never reads duel state.
pub fn sample_hidden_worlds(view: &BotView, spells: &SpellCatalog, count: u32) -> Vec<HiddenWorld> {
    let mut state = public_view_seed(view);
    (0..count)
        .map(|sample_index| {
            let opponents = view
                .combatants
                .iter()
                .filter(|combatant| combatant.seat.team != view.observer.team)
                .map(|combatant| {
                    let capped_hand_count = combatant.hand_count.min(MAX_HAND_SIZE);
                    let hidden_hand = if combatant.hp == 0 || capped_hand_count == 0 {
                        Vec::new()
                    } else {
                        let mut pool = spells
                            .spells
                            .iter()
                            .filter(|spell| {
                                spell.school == combatant.school
                                    && spell.source_kind != wdt_model::SpellSourceKind::ItemCard
                            })
                            .map(|spell| spell.id)
                            .collect::<Vec<_>>();
                        let draw_len = capped_hand_count.min(pool.len());
                        let mut sampled = Vec::with_capacity(draw_len);
                        for _ in 0..draw_len {
                            let index = next_index(&mut state, pool.len());
                            sampled.push(pool.swap_remove(index));
                        }
                        sampled
                    };
                    SampledCombatant {
                        seat: combatant.seat,
                        school: combatant.school,
                        hp: combatant.hp,
                        white_pips: combatant.white_pips,
                        power_pips: combatant.power_pips,
                        hidden_hand,
                    }
                })
                .collect();
            HiddenWorld {
                sample_index,
                opponents,
            }
        })
        .collect()
}

fn public_view_seed(view: &BotView) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in serde_json::to_vec(view)
        .expect("BotView serialization is infallible")
        .iter()
    {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash.max(1)
}

fn next_index(state: &mut u64, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    (*state as usize) % len
}

#[cfg(test)]
mod tests {
    use super::*;
    use wdt_core::TeamSide;

    #[test]
    fn samples_are_repeatable_and_respect_public_hand_count() {
        let spells = SpellCatalog::embedded();
        let view = BotView {
            observer: SeatId {
                team: TeamSide::Player,
                slot: 0,
            },
            round: 3,
            first_team: TeamSide::Player,
            globals: Vec::new(),
            combatants: vec![wdt_core::bot_view::PublicCombatant {
                seat: SeatId {
                    team: TeamSide::Enemy,
                    slot: 0,
                },
                school: School::Fire,
                gear: Default::default(),
                hp: 100,
                max_hp: 100,
                white_pips: 1,
                power_pips: 2,
                hand_count: 3,
                stun_rounds: 0,
                charms: Vec::new(),
                wards: Vec::new(),
            }],
            observer_hand: Vec::new(),
            observer_hand_source: Vec::new(),
            observer_sideboard: Vec::new(),
            observer_draw_counts: std::collections::BTreeMap::new(),
        };
        let first = sample_hidden_worlds(&view, &spells, 4);
        assert_eq!(first, sample_hidden_worlds(&view, &spells, 4));
        assert!(
            first
                .iter()
                .all(|world| world.opponents[0].hidden_hand.len() == 3)
        );
    }

    #[test]
    fn samples_cap_hand_count_at_max_hand_size_and_flag_empty_hand() {
        let spells = SpellCatalog::embedded();
        let view = BotView {
            observer: SeatId {
                team: TeamSide::Player,
                slot: 0,
            },
            round: 4,
            first_team: TeamSide::Player,
            globals: Vec::new(),
            combatants: vec![
                wdt_core::bot_view::PublicCombatant {
                    seat: SeatId {
                        team: TeamSide::Enemy,
                        slot: 0,
                    },
                    school: School::Fire,
                    gear: Default::default(),
                    hp: 400,
                    max_hp: 400,
                    white_pips: 2,
                    power_pips: 2,
                    hand_count: 12,
                    stun_rounds: 0,
                    charms: Vec::new(),
                    wards: Vec::new(),
                },
                wdt_core::bot_view::PublicCombatant {
                    seat: SeatId {
                        team: TeamSide::Enemy,
                        slot: 1,
                    },
                    school: School::Ice,
                    gear: Default::default(),
                    hp: 400,
                    max_hp: 400,
                    white_pips: 3,
                    power_pips: 1,
                    hand_count: 0,
                    stun_rounds: 0,
                    charms: Vec::new(),
                    wards: Vec::new(),
                },
            ],
            observer_hand: Vec::new(),
            observer_hand_source: Vec::new(),
            observer_sideboard: Vec::new(),
            observer_draw_counts: std::collections::BTreeMap::new(),
        };
        let worlds = sample_hidden_worlds(&view, &spells, 3);
        for world in &worlds {
            assert_eq!(world.opponents[0].hidden_hand.len(), MAX_HAND_SIZE);
            assert!(!world.opponents[0].is_low_threat_empty_hand());
            assert!(world.opponents[1].hidden_hand.is_empty());
            assert!(world.opponents[1].is_low_threat_empty_hand());
        }
    }
}
