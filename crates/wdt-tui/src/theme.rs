// SPDX-License-Identifier: GPL-3.0-only

use ratatui::style::Color;
use serde::{Deserialize, Serialize};
use wdt_model::School;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeId {
    #[default]
    RavenwoodParchment,
    KrokotopiaGold,
    MarleyboneFog,
    MooshuJade,
    DragonspyreEmber,
    SpiralMidnight,
    MonochromeA11y,
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub background: Color,
    pub panel: Color,
    pub panel_alt: Color,
    pub card_matte: Color,
    pub border: Color,
    pub border_subtle: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub select_bg: Color,
    pub select_fg: Color,
    pub hp_high: Color,
    pub hp_mid: Color,
    pub hp_low: Color,
    pub gold: Color,
    pub item_blue: Color,
    pub danger: Color,
    pub success: Color,
    pub sigil_outer: Color,
    pub sigil_inner: Color,
}

impl ThemeId {
    pub const ALL: [Self; 7] = [
        Self::RavenwoodParchment,
        Self::KrokotopiaGold,
        Self::MarleyboneFog,
        Self::MooshuJade,
        Self::DragonspyreEmber,
        Self::SpiralMidnight,
        Self::MonochromeA11y,
    ];

    pub const fn slug(self) -> &'static str {
        match self {
            Self::RavenwoodParchment => "ravenwood-parchment",
            Self::KrokotopiaGold => "krokotopia-gold",
            Self::MarleyboneFog => "marleybone-fog",
            Self::MooshuJade => "mooshu-jade",
            Self::DragonspyreEmber => "dragonspyre-ember",
            Self::SpiralMidnight => "spiral-midnight",
            Self::MonochromeA11y => "monochrome-a11y",
        }
    }

    pub fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }

    pub fn prev(self) -> Self {
        Self::ALL[(self as usize + Self::ALL.len() - 1) % Self::ALL.len()]
    }

    /// 4-stop vertical gradient palette for the giant title-screen solid-block `WIZARD 101` logo.
    pub fn logo_gradient(self) -> [Color; 4] {
        match self {
            Self::RavenwoodParchment => {
                [rgb(0xffe99a), rgb(0xe8b95c), rgb(0xc88ce8), rgb(0x7cc0ea)]
            }
            Self::KrokotopiaGold => [rgb(0xfff0a8), rgb(0xffcc52), rgb(0xe89238), rgb(0x5ecfd6)],
            Self::MarleyboneFog => [rgb(0xeaf6ff), rgb(0x9bdcff), rgb(0x6ea8e0), rgb(0xe5c470)],
            Self::MooshuJade => [rgb(0xc8ffe0), rgb(0x7be8a8), rgb(0xf2d179), rgb(0xe87a8c)],
            Self::DragonspyreEmber => [rgb(0xffe89c), rgb(0xffa652), rgb(0xee6444), rgb(0xc63242)],
            Self::SpiralMidnight => [rgb(0xf6de8a), rgb(0xb4c2ff), rgb(0x8a9eff), rgb(0x64ccf0)],
            Self::MonochromeA11y => [rgb(0xffffff), rgb(0xe0e0e0), rgb(0xb8b8b8), rgb(0x8e8e8e)],
        }
    }

    pub fn palette(self) -> Palette {
        // Restrained royal dark-accent `select_bg` (QBT aesthetic — zero blinding neon yellow blocks!)
        let (
            bg,
            panel,
            panel_alt,
            card_matte,
            border,
            border_subtle,
            text,
            muted,
            accent,
            select_bg,
            sigil_outer,
            sigil_inner,
        ) = match self {
            Self::RavenwoodParchment => (
                0x130f12, 0x1e181b, 0x171216, 0x2a2126, 0x8d7049, 0x4b3c32, 0xf5ebd6, 0xa89782,
                0xf6c963, 0x492f22, 0xd8a84e, 0x7ecce8,
            ),
            Self::KrokotopiaGold => (
                0x1a1109, 0x291a0e, 0x20140a, 0x382514, 0xa87c3a, 0x5c4322, 0xfdebc0, 0xc2a26b,
                0xffd056, 0x523414, 0xf0b842, 0x65d2d8,
            ),
            Self::MarleyboneFog => (
                0x0d131c, 0x17212e, 0x121a24, 0x212f40, 0x5c7a96, 0x34475a, 0xe4eff8, 0x90a9bf,
                0x89d6f8, 0x243b54, 0x72b6de, 0xe5c470,
            ),
            Self::MooshuJade => (
                0x0a1715, 0x122622, 0x0e1e1b, 0x1b3730, 0x4b8772, 0x294c40, 0xe8f5e3, 0x94ba9f,
                0x83e6a8, 0x1c4638, 0x67cc92, 0xf2d179,
            ),
            Self::DragonspyreEmber => (
                0x180c10, 0x281319, 0x1f0e14, 0x381b23, 0x9c4c52, 0x54282e, 0xffe6e0, 0xcf9490,
                0xff9369, 0x581f28, 0xee6c4d, 0xf6c963,
            ),
            Self::SpiralMidnight => (
                0x0b0e1e, 0x151a33, 0x101428, 0x20274a, 0x6070b4, 0x353f6e, 0xe9ecff, 0x9aa6d1,
                0xb4c2ff, 0x2a3366, 0x75c6f0, 0xf4cd6a,
            ),
            Self::MonochromeA11y => (
                0x080808, 0x161616, 0x101010, 0x242424, 0x8a8a8a, 0x4a4a4a, 0xffffff, 0xb8b8b8,
                0xffffff, 0x383838, 0xd8d8d8, 0xb4b4b4,
            ),
        };
        let mono = self == Self::MonochromeA11y;
        let gold = if mono { rgb(0xffffff) } else { rgb(0xf7c948) };
        Palette {
            background: rgb(bg),
            panel: rgb(panel),
            panel_alt: rgb(panel_alt),
            card_matte: rgb(card_matte),
            border: rgb(border),
            border_subtle: rgb(border_subtle),
            text: rgb(text),
            muted: rgb(muted),
            accent: rgb(accent),
            select_bg: rgb(select_bg),
            select_fg: gold,
            hp_high: if mono { rgb(0xe8e8e8) } else { rgb(0x6bd977) },
            hp_mid: if mono { rgb(0xc4c4c4) } else { rgb(0xf5c84c) },
            hp_low: if mono { rgb(0x9a9a9a) } else { rgb(0xf05c5c) },
            gold,
            item_blue: if mono { rgb(0xd8d8d8) } else { rgb(0x69b2ff) },
            danger: if mono { rgb(0xe0e0e0) } else { rgb(0xf2645a) },
            success: if mono { rgb(0xffffff) } else { rgb(0x74e08a) },
            sigil_outer: rgb(sigil_outer),
            sigil_inner: rgb(sigil_inner),
        }
    }
}

pub const SCHOOLS: [School; 7] = [
    School::Fire,
    School::Ice,
    School::Storm,
    School::Myth,
    School::Life,
    School::Death,
    School::Balance,
];

pub fn school_name(school: School) -> &'static str {
    match school {
        School::Fire => "Fire",
        School::Ice => "Ice",
        School::Storm => "Storm",
        School::Myth => "Myth",
        School::Life => "Life",
        School::Death => "Death",
        School::Balance => "Balance",
        _ => "Universal",
    }
}

pub fn school_badge(school: School) -> &'static str {
    match school {
        School::Fire => "F",
        School::Ice => "I",
        School::Storm => "S",
        School::Myth => "M",
        School::Life => "L",
        School::Death => "D",
        School::Balance => "B",
        _ => "U",
    }
}

pub fn school_color(school: School) -> Color {
    rgb(match school {
        School::Fire => 0xf25f3a,
        School::Ice => 0x7adfff,
        School::Storm => 0xd992ff,
        School::Myth => 0xffd55e,
        School::Life => 0x7ce07c,
        School::Death => 0xc7b8cf,
        School::Balance => 0xe0ae70,
        _ => 0xf0ead8,
    })
}

pub const fn rgb(color: u32) -> Color {
    Color::Rgb((color >> 16) as u8, (color >> 8) as u8, color as u8)
}
