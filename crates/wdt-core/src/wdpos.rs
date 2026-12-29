// SPDX-License-Identifier: GPL-3.0-only

use crate::bot_view::BotView;
use crate::state::DuelState;
use crate::types::CoreError;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "visibility", content = "position", rename_all = "snake_case")]
pub enum WDPos {
    Full(DuelState),
    Masked(BotView),
}

impl WDPos {
    pub fn encode(&self) -> Result<String, CoreError> {
        serde_json::to_string(self)
            .map(|json| format!("v1:{json}"))
            .map_err(|_| CoreError::InvalidWdpos)
    }

    pub fn decode(line: &str) -> Result<Self, CoreError> {
        if line.contains('\n') || line.contains('\r') {
            return Err(CoreError::InvalidWdpos);
        }
        let json = line.strip_prefix("v1:").ok_or(CoreError::InvalidWdpos)?;
        serde_json::from_str(json).map_err(|_| CoreError::InvalidWdpos)
    }

    pub fn parse_masked_strict(line: &str) -> Result<BotView, CoreError> {
        let json = line.strip_prefix("v1:").ok_or(CoreError::InvalidWdpos)?;
        let value: Value = serde_json::from_str(json).map_err(|_| CoreError::InvalidWdpos)?;
        if contains_private_key(&value) {
            return Err(CoreError::LeakedPrivateState);
        }
        match serde_json::from_str::<Self>(json).map_err(|_| CoreError::InvalidWdpos)? {
            Self::Masked(view) => Ok(view),
            Self::Full(_) => Err(CoreError::LeakedPrivateState),
        }
    }
}

fn contains_private_key(value: &Value) -> bool {
    match value {
        Value::Object(map) => map.iter().any(|(key, child)| {
            matches!(
                key.as_str(),
                "hand"
                    | "enemy_hand"
                    | "draw_pile"
                    | "draw_order"
                    | "deck_order"
                    | "sideboard"
                    | "sideboard_tc"
                    | "spent_tc_pile"
                    | "seed"
                    | "prng_seed"
                    | "rng"
                    | "rng_state"
                    | "prng_state"
                    | "random_state"
            ) || contains_private_key(child)
        }),
        Value::Array(items) => items.iter().any(contains_private_key),
        _ => false,
    }
}
