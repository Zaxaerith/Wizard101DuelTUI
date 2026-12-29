// SPDX-License-Identifier: GPL-3.0-only
use crate::{School, SpellId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GearStats {
    pub max_hp: u16,
    pub starting_white_pips: u8,
    pub starting_power_pips: u8,
    pub power_pip_chance: u8,
    pub accuracy_bonus: BTreeMap<School, i16>,
    pub damage_pct: BTreeMap<School, i16>,
    pub flat_damage: BTreeMap<School, i16>,
    pub resist_pct: BTreeMap<School, i16>,
    pub flat_resist: BTreeMap<School, i16>,
    pub outgoing_heal_pct: i16,
    pub incoming_heal_pct: i16,
    pub pierce_pct: i16,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckGearDef {
    pub id: String,
    pub max_cards: u8,
    pub max_copies_per_spell: u8,
    pub max_tc: u8,
    pub item_cards: Vec<SpellId>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GearPreset {
    pub id: String,
    pub name_key: String,
    #[serde(default)]
    pub school: Option<School>,
    #[serde(default)]
    pub level: u8,
    pub stats: GearStats,
    #[serde(default)]
    pub item_cards: Vec<SpellId>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MinionDef {
    pub id: String,
    pub school: School,
    pub max_hp: u16,
    pub spells: Vec<SpellId>,
    #[serde(default)]
    pub starting_white_pips: u8,
    #[serde(default)]
    pub starting_power_pips: u8,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompanionDef {
    pub id: String,
    pub name_key: String,
    pub school: School,
    pub role: String, // "buffer" | "healer" | "hitter" | "flex"
    pub min_level: u8,
    pub base_hp: u16,
    pub hp_per_level: u16,
    pub spell_ids: Vec<SpellId>,
    #[serde(default)]
    pub sprite_slug: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GearCatalogData {
    pub schema_version: u8,
    pub decks: Vec<DeckGearDef>,
    pub gear_presets: Vec<GearPreset>,
    pub minions: Vec<MinionDef>,
    #[serde(default)]
    pub companions: Vec<CompanionDef>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GearCatalog {
    pub decks: Vec<DeckGearDef>,
    pub gear_presets: Vec<GearPreset>,
    pub minions: Vec<MinionDef>,
    #[serde(default)]
    pub companions: Vec<CompanionDef>,
}
impl GearCatalog {
    pub fn embedded() -> Self {
        let d: GearCatalogData =
            serde_json::from_str(include_str!("../../../assets/data/gear.v1.json"))
                .expect("valid embedded gear data");
        Self {
            decks: d.decks,
            gear_presets: d.gear_presets,
            minions: d.minions,
            companions: d.companions,
        }
    }
    pub fn deck(&self, id: &str) -> Option<&DeckGearDef> {
        self.decks.iter().find(|x| x.id == id)
    }
    pub fn preset(&self, id: &str) -> Option<&GearPreset> {
        self.gear_presets.iter().find(|x| x.id == id)
    }
    pub fn companions_for_level(&self, level: u8) -> Vec<&CompanionDef> {
        self.companions
            .iter()
            .filter(|c| c.min_level <= level)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn embedded_gear_companions_cover_seven_schools_with_valid_spells() {
        let gear = GearCatalog::embedded();
        let spells = crate::SpellCatalog::embedded();
        assert_eq!(gear.companions.len(), 7);
        let mut schools = BTreeSet::new();
        for comp in &gear.companions {
            schools.insert(comp.school);
            assert!(!comp.id.is_empty());
            assert!(!comp.name_key.is_empty());
            assert!(matches!(
                comp.role.as_str(),
                "buffer" | "healer" | "hitter" | "flex"
            ));
            assert!(comp.base_hp > 0);
            assert!(!comp.spell_ids.is_empty());
            assert!(!comp.sprite_slug.is_empty());
            for spell_id in &comp.spell_ids {
                assert!(
                    spells.get(*spell_id).is_some(),
                    "companion {} references unknown spell {:?}",
                    comp.id,
                    spell_id
                );
            }
        }
        assert_eq!(schools.len(), 7);
        assert!(gear.preset("gear_wizard_city_fire_lv1").is_some());
        assert!(gear.preset("nonexistent_gear").is_none());
        assert!(!gear.companions_for_level(1).is_empty());
        assert_eq!(gear.companions_for_level(50).len(), 7);
    }

    #[test]
    fn gear_catalog_deserializes_legacy_json_without_companions() {
        let raw = r#"{"schema_version":1,"decks":[],"gear_presets":[],"minions":[]}"#;
        let data: GearCatalogData = serde_json::from_str(raw).unwrap();
        assert!(data.companions.is_empty());
    }
}
