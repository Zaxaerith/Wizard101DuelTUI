// SPDX-License-Identifier: GPL-3.0-only
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PuzzleDef {
    pub id: String,
    #[serde(default)]
    pub difficulty: String,
    #[serde(default)]
    pub seed: u64,
    #[serde(default)]
    pub max_rounds: u8,
    pub title_key: String,
    pub description_key: String,
    pub solution_spell_ids: Vec<crate::SpellId>,
    #[serde(default)]
    pub scenario: serde_json::Value,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PuzzleCatalogData {
    pub schema_version: u8,
    pub puzzles: Vec<PuzzleDef>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PuzzleCatalog {
    pub puzzles: Vec<PuzzleDef>,
}
impl PuzzleCatalog {
    pub fn embedded() -> Self {
        let d: PuzzleCatalogData =
            serde_json::from_str(include_str!("../../../assets/data/puzzles.v1.json"))
                .expect("valid embedded puzzle data");
        Self { puzzles: d.puzzles }
    }
}
