// SPDX-License-Identifier: GPL-3.0-only
use crate::{
    GearCatalog, School, SpellCatalog, SpellId, SpellSourceKind, TrainingTree, WizardProfile,
};
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckList {
    pub school: School,
    pub deck_gear_id: String,
    pub main_cards: Vec<(SpellId, u8)>,
    pub sideboard_tc: Vec<(SpellId, u8)>,
    pub disabled_item_cards: Vec<SpellId>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeckValidationError {
    UnknownDeckGear(String),
    EmptyMainDeck,
    MainDeckTooLarge {
        actual: usize,
        max: u8,
    },
    TooManyCopies {
        spell_id: SpellId,
        actual: u8,
        max: u8,
    },
    UnknownSpell(SpellId),
    WrongMainSource(SpellId),
    WrongSideboardSource(SpellId),
    SpellNotLearned(SpellId),
    SideboardTooLarge {
        actual: usize,
        max: u8,
    },
    ItemCardNotInDeckGear(SpellId),
    InsufficientTcInventory {
        spell_id: SpellId,
        needed: u8,
        available: u16,
    },
}
pub struct DeckValidator;
impl DeckValidator {
    pub fn validate(
        deck: &DeckList,
        spells: &SpellCatalog,
        gear: &GearCatalog,
        profile: Option<&WizardProfile>,
    ) -> Result<(), Vec<DeckValidationError>> {
        let Some(r) = gear.deck(&deck.deck_gear_id) else {
            return Err(vec![DeckValidationError::UnknownDeckGear(
                deck.deck_gear_id.clone(),
            )]);
        };
        let mut e = vec![];
        let training_tree = TrainingTree::from_catalog(spells);
        let n: usize = deck.main_cards.iter().map(|x| x.1 as usize).sum();
        let t: usize = deck.sideboard_tc.iter().map(|x| x.1 as usize).sum();
        if n == 0 {
            e.push(DeckValidationError::EmptyMainDeck)
        }
        if n > r.max_cards as usize {
            e.push(DeckValidationError::MainDeckTooLarge {
                actual: n,
                max: r.max_cards,
            })
        }
        if t > r.max_tc as usize {
            e.push(DeckValidationError::SideboardTooLarge {
                actual: t,
                max: r.max_tc,
            })
        }
        for (index, (id, _)) in deck.main_cards.iter().enumerate() {
            match spells.get(*id) {
                None => e.push(DeckValidationError::UnknownSpell(*id)),
                Some(s) => {
                    let copies: u16 = deck
                        .main_cards
                        .iter()
                        .filter(|(other_id, _)| other_id == id)
                        .map(|(_, count)| u16::from(*count))
                        .sum();
                    let m = r.max_copies_per_spell.min(s.max_copies);
                    if copies > u16::from(m) && !deck.main_cards[..index].iter().any(|x| x.0 == *id)
                    {
                        e.push(DeckValidationError::TooManyCopies {
                            spell_id: *id,
                            actual: copies.min(u16::from(u8::MAX)) as u8,
                            max: m,
                        })
                    }
                    match s.source_kind {
                        SpellSourceKind::TreasureCard => {
                            e.push(DeckValidationError::WrongMainSource(*id))
                        }
                        SpellSourceKind::ItemCard if !r.item_cards.contains(id) => {
                            e.push(DeckValidationError::ItemCardNotInDeckGear(*id))
                        }
                        SpellSourceKind::ItemCard => {}
                        SpellSourceKind::Trained | SpellSourceKind::PetCard => {}
                    }
                    if let Some(p) = profile {
                        if s.source_kind == SpellSourceKind::Trained
                            && !p.learned_spells.contains(id)
                        {
                            e.push(DeckValidationError::SpellNotLearned(*id));
                        }
                        if s.training_point_cost > 0 && !training_tree.can_learn(p, *id) {
                            e.push(DeckValidationError::SpellNotLearned(*id));
                        }
                    }
                }
            }
        }
        for (index, (id, _)) in deck.sideboard_tc.iter().enumerate() {
            match spells.get(*id) {
                None => e.push(DeckValidationError::UnknownSpell(*id)),
                Some(s) => {
                    if s.source_kind != SpellSourceKind::TreasureCard {
                        e.push(DeckValidationError::WrongSideboardSource(*id))
                    }
                    let copies: u16 = deck
                        .sideboard_tc
                        .iter()
                        .filter(|(other_id, _)| other_id == id)
                        .map(|(_, count)| u16::from(*count))
                        .sum();
                    let m = r.max_copies_per_spell.min(s.max_copies);
                    if copies > u16::from(m)
                        && !deck.sideboard_tc[..index].iter().any(|x| x.0 == *id)
                    {
                        e.push(DeckValidationError::TooManyCopies {
                            spell_id: *id,
                            actual: copies.min(u16::from(u8::MAX)) as u8,
                            max: m,
                        })
                    }
                    if let Some(p) = profile {
                        let available = p.tc_inventory.get(id).copied().unwrap_or_default();
                        if available < copies
                            && !deck.sideboard_tc[..index].iter().any(|x| x.0 == *id)
                        {
                            e.push(DeckValidationError::InsufficientTcInventory {
                                spell_id: *id,
                                needed: copies.min(u16::from(u8::MAX)) as u8,
                                available,
                            });
                        }
                    }
                }
            }
        }
        for id in &deck.disabled_item_cards {
            if !r.item_cards.contains(id) {
                e.push(DeckValidationError::ItemCardNotInDeckGear(*id))
            }
        }
        if e.is_empty() { Ok(()) } else { Err(e) }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn valid_seed_deck() {
        let s = SpellCatalog::embedded();
        let g = GearCatalog::embedded();
        let d = DeckList {
            school: School::Fire,
            deck_gear_id: "wizard_city_deck".into(),
            main_cards: vec![(SpellId(1), 1)],
            sideboard_tc: vec![],
            disabled_item_cards: vec![],
        };
        assert!(DeckValidator::validate(&d, &s, &g, None).is_ok())
    }
    #[test]
    fn empty_deck_rejected() {
        let s = SpellCatalog::embedded();
        let g = GearCatalog::embedded();
        let d = DeckList {
            school: School::Fire,
            deck_gear_id: "wizard_city_deck".into(),
            main_cards: vec![],
            sideboard_tc: vec![],
            disabled_item_cards: vec![],
        };
        assert_eq!(
            DeckValidator::validate(&d, &s, &g, None),
            Err(vec![DeckValidationError::EmptyMainDeck])
        )
    }

    #[test]
    fn seven_card_deck_is_valid() {
        let spells = SpellCatalog::embedded();
        let gear = GearCatalog::embedded();
        let deck = DeckList {
            school: School::Fire,
            deck_gear_id: "wizard_city_deck".into(),
            main_cards: (1..=7).map(|id| (SpellId(id), 1)).collect(),
            sideboard_tc: vec![],
            disabled_item_cards: vec![],
        };
        assert!(DeckValidator::validate(&deck, &spells, &gear, None).is_ok());
    }

    #[test]
    fn duplicate_entries_share_the_spell_copy_limit() {
        let spells = SpellCatalog::embedded();
        let gear = GearCatalog::embedded();
        let deck = DeckList {
            school: School::Fire,
            deck_gear_id: "wizard_city_deck".into(),
            main_cards: vec![(SpellId(1), 3), (SpellId(1), 2)],
            sideboard_tc: vec![],
            disabled_item_cards: vec![],
        };
        assert!(DeckValidator::validate(&deck, &spells, &gear, None).is_err());
    }

    #[test]
    fn sideboard_requires_owned_treasure_cards() {
        let spells = SpellCatalog::embedded();
        let gear = GearCatalog::embedded();
        let tc = spells
            .spells
            .iter()
            .find(|spell| spell.source_kind == SpellSourceKind::TreasureCard)
            .unwrap();
        let deck = DeckList {
            school: School::Fire,
            deck_gear_id: "wizard_city_deck".into(),
            main_cards: vec![(SpellId(1), 1)],
            sideboard_tc: vec![(tc.id, 1)],
            disabled_item_cards: vec![],
        };
        assert!(
            DeckValidator::validate(&deck, &spells, &gear, Some(&WizardProfile::default()))
                .is_err()
        );
    }
}
