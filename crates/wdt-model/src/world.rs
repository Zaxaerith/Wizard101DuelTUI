// SPDX-License-Identifier: GPL-3.0-only
use crate::{School, SpellId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldDef {
    pub id: String,
    pub order: u8,
    pub name_key: String,
    pub level_min: u8,
    pub level_max: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EncounterEnemyDef {
    pub seat: u8,
    pub name: String,
    pub school: School,
    pub hp: u16,
    pub starting_white_pips: u8,
    pub starting_power_pips: u8,
    pub resist_pct: BTreeMap<School, i16>,
    pub weakness_pct: BTreeMap<School, i16>,
    pub spell_ids: Vec<SpellId>,
    pub ai_difficulty: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EncounterRewards {
    pub xp: u64,
    pub gold: u32,
    pub gear_ids: Vec<String>,
    pub spell_ids: Vec<SpellId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncounterDef {
    pub id: String,
    pub world_id: String,
    pub order: u8,
    pub name_key: String,
    pub boss_hp: Option<u16>,
    pub boss_school: Option<School>,
    #[serde(default)]
    pub enemies: Vec<EncounterEnemyDef>,
    #[serde(default)]
    pub first_clear_rewards: EncounterRewards,
    #[serde(default)]
    pub party_format: String,
    #[serde(default)]
    pub recommended_level: u8,
    #[serde(default)]
    pub optional_ally_seats: u8,
    #[serde(default)]
    pub summary_key: String,
    #[serde(default)]
    pub region_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrainerDef {
    pub id: String,
    pub world_id: String,
    pub name_key: String,
    pub spells: Vec<SpellId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TcShopDef {
    pub id: String,
    pub world_id: String,
    pub spell_ids: Vec<SpellId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldCatalogData {
    pub schema_version: u8,
    pub worlds: Vec<WorldDef>,
    pub encounters: Vec<EncounterDef>,
    pub trainers: Vec<TrainerDef>,
    pub tc_shops: Vec<TcShopDef>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldCatalog {
    pub worlds: Vec<WorldDef>,
    pub encounters: Vec<EncounterDef>,
    pub trainers: Vec<TrainerDef>,
    pub tc_shops: Vec<TcShopDef>,
}

impl WorldCatalog {
    pub fn embedded() -> Self {
        let d: WorldCatalogData =
            serde_json::from_str(include_str!("../../../assets/data/world.v1.json"))
                .expect("valid embedded world data");
        Self {
            worlds: d.worlds,
            encounters: d.encounters,
            trainers: d.trainers,
            tc_shops: d.tc_shops,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_world_deserializes_enemies_and_rewards() {
        let world = WorldCatalog::embedded();
        assert_eq!(world.worlds.len(), 5);
        assert_eq!(world.encounters.len(), 68);
        let unicorn = world
            .encounters
            .iter()
            .find(|e| e.id == "unicorn_way")
            .unwrap();
        assert_eq!(unicorn.enemies.len(), 1);
        assert_eq!(unicorn.enemies[0].name, "Lost Soul");
        assert_eq!(unicorn.party_format, "1v1");
        assert_eq!(unicorn.recommended_level, 1);

        let rattlebones = world
            .encounters
            .iter()
            .find(|e| e.id == "rattlebones")
            .unwrap();
        assert_eq!(rattlebones.enemies.len(), 2);
        assert!(rattlebones.enemies[1].hp < rattlebones.enemies[0].hp);
    }
}
