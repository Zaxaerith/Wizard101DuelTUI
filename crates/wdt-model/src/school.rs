// SPDX-License-Identifier: GPL-3.0-only
use serde::{Deserialize, Serialize};
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum School {
    #[default]
    Fire,
    Ice,
    Storm,
    Myth,
    Life,
    Death,
    Balance,
    Universal,
}
