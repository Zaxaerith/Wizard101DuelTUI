// SPDX-License-Identifier: GPL-3.0-only
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LessonDef {
    pub id: String,
    pub title_key: String,
    #[serde(default)]
    pub description_key: String,
    pub drill_ids: Vec<String>,
    #[serde(default)]
    pub drills: Vec<TutorialDrillDef>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TutorialDrillDef {
    pub id: String,
    pub instruction_key: String,
    pub success_key: String,
    pub objective: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TutorialCatalogData {
    pub schema_version: u8,
    pub lessons: Vec<LessonDef>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TutorialCatalog {
    pub lessons: Vec<LessonDef>,
}
impl TutorialCatalog {
    pub fn embedded() -> Self {
        let d: TutorialCatalogData =
            serde_json::from_str(include_str!("../../../assets/data/tutorials.v1.json"))
                .expect("valid embedded tutorial data");
        Self { lessons: d.lessons }
    }
}
