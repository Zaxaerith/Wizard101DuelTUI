// SPDX-License-Identifier: GPL-3.0-only
use crate::School;
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpellSourceKind {
    Trained,
    TreasureCard,
    ItemCard,
    PetCard,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SpellId(pub u16);
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct DedupKey {
    pub spell_id: SpellId,
    pub source_kind: SpellSourceKind,
    pub value_bp: i32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PipCost {
    Fixed(u8),
    AllPips,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetKind {
    SingleEnemy,
    AllEnemies,
    SingleAlly,
    AllAllies,
    SelfOnly,
    OwnMinion,
    GlobalField,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EffectAtom {
    Damage {
        school: School,
        min: u16,
        max: u16,
        per_pip: Option<u16>,
    },
    Dot {
        school: School,
        initial_min: u16,
        initial_max: u16,
        tick_total: u16,
        rounds: u8,
        per_pip_tick_total: Option<u16>,
    },
    Drain {
        school: School,
        min: u16,
        max: u16,
        drain_pct: u8,
    },
    MultiHit {
        hits: Vec<(School, u16, u16)>,
    },
    RandomSchoolDamage {
        schools: Vec<School>,
        min: u16,
        max: u16,
    },
    Heal {
        min: u16,
        max: u16,
    },
    Hot {
        initial: u16,
        tick_total: u16,
        rounds: u8,
    },
    SelfDamage {
        school: School,
        amount: u16,
    },
    AddCharm {
        school: School,
        value_bp: i32,
        #[serde(rename = "charm_kind")]
        kind: CharmKind,
        target_self: bool,
    },
    AddWard {
        school: School,
        value_bp: i32,
        #[serde(rename = "ward_kind")]
        kind: WardKind,
        target_self: bool,
    },
    AddPrism {
        from: School,
        to: School,
    },
    AddAbsorb {
        amount: u16,
    },
    AddDispel {
        school: School,
    },
    AddStunBlock {
        charges: u8,
    },
    ApplyStun {
        rounds: u8,
    },
    SetGlobal {
        school: School,
        #[serde(rename = "global_kind")]
        kind: GlobalKind,
        value_bp: i32,
    },
    CleanseCharms {
        positive: bool,
        count: u8,
    },
    RemoveWards {
        positive: bool,
        count: u8,
    },
    SummonMinion {
        minion_template_id: String,
    },
    DismissOwnMinion,
    Reshuffle,
    TransferPips {
        white_pips: u8,
    },
    GainPipsSelf {
        white_pips: u8,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CharmKind {
    DamageMod,
    AccuracyMod,
    OutgoingHealMod,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WardKind {
    Trap,
    Shield,
    IncomingHealMod,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GlobalKind {
    DamageMod,
    HealMod,
    PowerPipChanceMod,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpellDef {
    pub id: SpellId,
    pub slug: String,
    pub school: School,
    pub source_kind: SpellSourceKind,
    pub pip_cost: PipCost,
    pub base_accuracy: u8,
    pub target_kind: TargetKind,
    pub max_copies: u8,
    pub required_level: u8,
    pub training_point_cost: u8,
    pub effects: Vec<EffectAtom>,
    pub sprite_slug: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpellCatalogData {
    pub schema_version: u8,
    pub era: String,
    pub spells: Vec<SpellDef>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpellCatalog {
    pub spells: Vec<SpellDef>,
}
impl SpellCatalog {
    pub fn embedded() -> Self {
        let d: SpellCatalogData =
            serde_json::from_str(include_str!("../../../assets/data/spells.v1.json"))
                .expect("valid embedded spell data");
        Self { spells: d.spells }
    }
    pub fn get(&self, id: SpellId) -> Option<&SpellDef> {
        self.spells.iter().find(|s| s.id == id)
    }
}
