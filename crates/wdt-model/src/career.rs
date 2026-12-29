// SPDX-License-Identifier: GPL-3.0-only
use crate::{GearCatalog, School, SpellCatalog, SpellId, SpellSourceKind};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const ARC1_TRAINING_LEVELS: [u8; 11] = [4, 8, 12, 16, 20, 25, 30, 35, 40, 45, 50];
pub const ARC1_ZEEK_TRAINING_POINTS: u8 = 5;
pub const ARC1_ACADEMY_TRAINING_POINTS: u8 = 2;
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WizardProfile {
    pub name: String,
    pub school: School,
    pub level: u8,
    pub experience: u64,
    pub gold: u32,
    pub training_points: u8,
    pub learned_spells: BTreeSet<SpellId>,
    pub equipped_gear_id: String,
    pub tc_inventory: BTreeMap<SpellId, u16>,
    #[serde(default)]
    pub created: bool,
    #[serde(default)]
    pub unlocked_gear_ids: BTreeSet<String>,
    #[serde(default)]
    pub companion_count: u8,
}

impl Default for WizardProfile {
    fn default() -> Self {
        Self {
            name: "Young Wizard".into(),
            school: School::Fire,
            level: 1,
            experience: 0,
            gold: 100,
            training_points: 0,
            learned_spells: BTreeSet::new(),
            equipped_gear_id: "gear_wizard_city_fire_lv1".into(),
            tc_inventory: BTreeMap::new(),
            created: false,
            unlocked_gear_ids: BTreeSet::new(),
            companion_count: 0,
        }
    }
}

impl WizardProfile {
    pub fn initialize_for_school(
        name: String,
        school: School,
        spells: &SpellCatalog,
        gear: &GearCatalog,
    ) -> Self {
        let trimmed = name.trim();
        let resolved_name = if trimmed.is_empty() {
            "Young Wizard".to_owned()
        } else {
            trimmed.to_owned()
        };

        let starter_gear_id = gear
            .gear_presets
            .iter()
            .filter(|preset| preset.school == Some(school) && preset.level <= 1)
            .min_by_key(|preset| preset.level)
            .or_else(|| {
                gear.gear_presets
                    .iter()
                    .filter(|preset| preset.school == Some(school))
                    .min_by_key(|preset| preset.level)
            })
            .map(|preset| preset.id.clone())
            .unwrap_or_else(|| "gear_wizard_city_fire_lv1".to_owned());

        let mut unlocked_gear_ids = BTreeSet::new();
        unlocked_gear_ids.insert(starter_gear_id.clone());

        let learned_spells = spells
            .spells
            .iter()
            .filter(|spell| {
                spell.school == school
                    && spell.source_kind == SpellSourceKind::Trained
                    && spell.required_level <= 1
            })
            .map(|spell| spell.id)
            .collect();

        Self {
            name: resolved_name,
            school,
            level: 1,
            experience: 0,
            gold: 100,
            training_points: 0,
            learned_spells,
            equipped_gear_id: starter_gear_id,
            tc_inventory: BTreeMap::new(),
            created: true,
            unlocked_gear_ids,
            companion_count: 0,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CareerState {
    pub wizard: WizardProfile,
    pub completed_encounters: BTreeSet<String>,
}

impl CareerState {
    pub fn unlock_gear(&mut self, gear_id: impl Into<String>) {
        let id = gear_id.into();
        if !id.is_empty() {
            self.wizard.unlocked_gear_ids.insert(id);
        }
    }

    pub fn equip_gear(&mut self, gear_id: &str, gear: &GearCatalog) -> bool {
        let Some(preset) = gear.preset(gear_id) else {
            return false;
        };
        let eligible =
            self.wizard.unlocked_gear_ids.contains(gear_id) || preset.level <= self.wizard.level;
        if !eligible {
            return false;
        }
        self.wizard.equipped_gear_id = preset.id.clone();
        self.wizard.unlocked_gear_ids.insert(preset.id.clone());
        true
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrainingNode {
    pub spell_id: SpellId,
    pub school: School,
    pub required_level: u8,
    pub training_point_cost: u8,
    pub prerequisites: Vec<SpellId>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrainingTree {
    pub nodes: Vec<TrainingNode>,
}

impl TrainingTree {
    pub fn earned_points(level: u8, completed_zeke_quests: u8, academy_awards: u8) -> u8 {
        let level_points = ARC1_TRAINING_LEVELS
            .iter()
            .filter(|&&threshold| level >= threshold)
            .count() as u8;
        level_points
            + completed_zeke_quests.min(ARC1_ZEEK_TRAINING_POINTS)
            + academy_awards.min(ARC1_ACADEMY_TRAINING_POINTS)
    }

    pub fn from_catalog(catalog: &crate::SpellCatalog) -> Self {
        let mut by_school: BTreeMap<School, Vec<&crate::SpellDef>> = BTreeMap::new();
        for spell in &catalog.spells {
            if spell.training_point_cost > 0 {
                by_school.entry(spell.school).or_default().push(spell);
            }
        }
        let mut nodes = Vec::new();
        for (school, spells) in by_school {
            let mut ordered = spells;
            ordered.sort_by_key(|spell| (spell.required_level, spell.id));
            let feint_prerequisites: Vec<SpellId> = if school == School::Death {
                ordered
                    .iter()
                    .filter(|spell| spell.slug != "feint")
                    .take(6)
                    .map(|spell| spell.id)
                    .collect()
            } else {
                Vec::new()
            };
            let tower_prerequisites: Vec<SpellId> = if school == School::Ice {
                ordered
                    .iter()
                    .filter(|spell| spell.slug != "tower_shield")
                    .take(4)
                    .map(|spell| spell.id)
                    .collect()
            } else {
                Vec::new()
            };
            for spell in ordered {
                let prerequisites = match spell.slug.as_str() {
                    "feint" => feint_prerequisites.clone(),
                    "tower_shield" => tower_prerequisites.clone(),
                    _ => Vec::new(),
                };
                nodes.push(TrainingNode {
                    spell_id: spell.id,
                    school,
                    required_level: spell.required_level,
                    training_point_cost: spell.training_point_cost,
                    prerequisites,
                });
            }
        }
        Self { nodes }
    }

    pub fn can_learn(&self, profile: &WizardProfile, spell_id: SpellId) -> bool {
        if profile.learned_spells.contains(&spell_id) {
            return true;
        }
        let Some(node) = self.nodes.iter().find(|node| node.spell_id == spell_id) else {
            return false;
        };
        profile.level >= node.required_level
            && (node.school == profile.school
                || (node.training_point_cost <= profile.training_points
                    && node
                        .prerequisites
                        .iter()
                        .all(|prerequisite| profile.learned_spells.contains(prerequisite))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arc1_training_point_total_is_eighteen() {
        assert_eq!(TrainingTree::earned_points(50, 5, 2), 18);
        assert_eq!(TrainingTree::earned_points(3, 0, 0), 0);
    }

    #[test]
    fn career_profile_deserializes_missing_fields_with_defaults() {
        let profile: WizardProfile = serde_json::from_str("{}").unwrap();
        assert_eq!(profile.level, 1);
        assert_eq!(profile.gold, 100);
        assert_eq!(profile.name, "Young Wizard");
        assert_eq!(profile.school, School::Fire);
        assert_eq!(profile.equipped_gear_id, "gear_wizard_city_fire_lv1");
        assert!(profile.learned_spells.is_empty());
        assert!(!profile.created);
        assert!(profile.unlocked_gear_ids.is_empty());
        assert_eq!(profile.companion_count, 0);
    }

    #[test]
    fn legacy_career_json_without_v2_fields_deserializes_losslessly() {
        let raw = r#"{
            "wizard": {
                "name": "Veteran",
                "school": "death",
                "level": 18,
                "experience": 4200,
                "gold": 640,
                "training_points": 4,
                "learned_spells": [39, 118],
                "equipped_gear_id": "gear_krokotopia_death_lv12",
                "tc_inventory": {"189": 3}
            },
            "completed_encounters": ["unicorn_way", "rattlebones"]
        }"#;
        let state: CareerState = serde_json::from_str(raw).unwrap();
        assert_eq!(state.wizard.name, "Veteran");
        assert_eq!(state.wizard.school, School::Death);
        assert_eq!(state.wizard.level, 18);
        assert_eq!(state.wizard.gold, 640);
        assert!(!state.wizard.created);
        assert!(state.wizard.unlocked_gear_ids.is_empty());
        assert_eq!(state.wizard.companion_count, 0);
        assert!(state.completed_encounters.contains("rattlebones"));
    }

    #[test]
    fn initialize_for_school_supports_all_seven_schools() {
        let spells = crate::SpellCatalog::embedded();
        let gear = crate::GearCatalog::embedded();
        let schools = [
            School::Fire,
            School::Ice,
            School::Storm,
            School::Myth,
            School::Life,
            School::Death,
            School::Balance,
        ];
        for school in schools {
            let profile =
                WizardProfile::initialize_for_school("   ".to_owned(), school, &spells, &gear);
            assert_eq!(profile.name, "Young Wizard");
            assert_eq!(profile.school, school);
            assert!(profile.created);
            assert_eq!(profile.level, 1);
            assert_eq!(profile.gold, 100);
            assert_eq!(profile.training_points, 0);
            assert_eq!(profile.experience, 0);
            assert_eq!(profile.companion_count, 0);

            let preset = gear
                .preset(&profile.equipped_gear_id)
                .expect("starter gear preset must exist");
            assert_eq!(preset.school, Some(school));
            assert!(preset.level <= 1);
            assert!(
                profile
                    .unlocked_gear_ids
                    .contains(&profile.equipped_gear_id)
            );
            assert!(!profile.learned_spells.is_empty());
            for spell_id in &profile.learned_spells {
                let spell = spells.get(*spell_id).expect("learned spell must exist");
                assert_eq!(spell.school, school);
                assert_eq!(spell.source_kind, SpellSourceKind::Trained);
                assert!(spell.required_level <= 1);
            }
        }

        let named = WizardProfile::initialize_for_school(
            "  Ambrose Apprentice  ".to_owned(),
            School::Life,
            &spells,
            &gear,
        );
        assert_eq!(named.name, "Ambrose Apprentice");
    }

    #[test]
    fn career_state_unlock_and_equip_gear_respects_rules() {
        let spells = crate::SpellCatalog::embedded();
        let gear = crate::GearCatalog::embedded();
        let mut career = CareerState {
            wizard: WizardProfile::initialize_for_school(
                "Pyro".to_owned(),
                School::Fire,
                &spells,
                &gear,
            ),
            completed_encounters: BTreeSet::new(),
        };

        assert!(!career.equip_gear("gear_does_not_exist", &gear));
        assert!(!career.equip_gear("gear_krokotopia_fire_lv12", &gear));
        assert_eq!(career.wizard.equipped_gear_id, "gear_wizard_city_fire_lv1");

        career.unlock_gear("gear_krokotopia_fire_lv12");
        assert!(career.equip_gear("gear_krokotopia_fire_lv12", &gear));
        assert_eq!(career.wizard.equipped_gear_id, "gear_krokotopia_fire_lv12");

        career.wizard.level = 30;
        assert!(career.equip_gear("gear_olympus_zeus_fire_lv30", &gear));
        assert_eq!(
            career.wizard.equipped_gear_id,
            "gear_olympus_zeus_fire_lv30"
        );
        assert!(
            career
                .wizard
                .unlocked_gear_ids
                .contains("gear_olympus_zeus_fire_lv30")
        );
    }

    #[test]
    fn feint_training_requires_six_prerequisites_and_one_point() {
        let catalog = crate::SpellCatalog::embedded();
        let tree = TrainingTree::from_catalog(&catalog);
        let feint_id = catalog
            .spells
            .iter()
            .find(|spell| spell.slug == "feint")
            .unwrap()
            .id;
        let feint = tree
            .nodes
            .iter()
            .find(|node| node.spell_id == feint_id)
            .unwrap();
        assert_eq!(feint.prerequisites.len(), 6);

        let mut profile = WizardProfile {
            level: 50,
            training_points: 1,
            ..WizardProfile::default()
        };
        assert!(!tree.can_learn(&profile, feint_id));
        profile
            .learned_spells
            .extend(feint.prerequisites.iter().copied());
        assert!(tree.can_learn(&profile, feint_id));
    }
}
