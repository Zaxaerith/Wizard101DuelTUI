// SPDX-License-Identifier: GPL-3.0-only
mod career;
mod deck;
mod gear;
mod i18n;
mod puzzle;
mod school;
mod spell;
mod tutorial;
mod world;
pub use career::*;
pub use deck::*;
pub use gear::*;
pub use i18n::*;
pub use puzzle::*;
pub use school::*;
pub use spell::*;
pub use tutorial::*;
pub use world::*;

/// Maximum number of seats on either team.
pub const MAX_TEAM_SIZE: usize = 4;
/// Maximum number of cards in a hand.
pub const MAX_HAND_SIZE: usize = 7;
/// Maximum number of pips held by one wizard.
pub const MAX_PIPS: u8 = 7;
/// Highest level included in classic Arc 1.
pub const ARC1_MAX_LEVEL: u8 = 50;
