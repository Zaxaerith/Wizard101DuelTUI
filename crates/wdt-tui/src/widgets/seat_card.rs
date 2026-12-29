// SPDX-License-Identifier: GPL-3.0-only

use std::collections::HashSet;

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
};
use wdt_core::{CombatantState, DedupKey, HangingEffect, HangingEffectKind as Kind};
use wdt_model::School;

use crate::{
    loc::{self, pick, school_short, seat_code},
    renderer::halfblock::{self, BorderStyle},
    theme::{Palette, school_color},
    widgets::row,
};

pub fn percent(bp: i32) -> String {
    let magnitude = bp.unsigned_abs();
    let sign = if bp < 0 { '-' } else { '+' };
    if magnitude.is_multiple_of(100) {
        format!("{sign}{}%", magnitude / 100)
    } else {
        format!("{sign}{}.{:02}%", magnitude / 100, magnitude % 100)
    }
}

pub fn stack(prefix: &str, effects: &[HangingEffect], lang: &str) -> String {
    let mut seen = HashSet::new();
    let mut out = format!("{prefix}:");
    let mut index = 0usize;
    for effect in effects.iter().rev() {
        let key = DedupKey {
            spell_id: effect.spell_id,
            source_kind: effect.source_kind,
            value_bp: effect.value_bp,
        };
        if matches!(effect.kind, Kind::Charm | Kind::Trap | Kind::Shield) && !seen.insert(key) {
            continue;
        }
        index += 1;
        let tag = match effect.kind {
            Kind::Prism => format!(
                "{}{}→{}",
                pick(lang, "棱", "稜", "P:", "稜"),
                school_short(effect.school, lang),
                school_short(effect.prism_to.unwrap_or(School::Universal), lang)
            ),
            Kind::Absorb => format!(
                "{}{}",
                pick(lang, "吸", "吸", "A", "吸"),
                effect.remaining.unwrap_or_default()
            ),
            Kind::Dispel => format!(
                "{}{}",
                pick(lang, "驱", "驅", "D:", "消"),
                school_short(effect.school, lang)
            ),
            Kind::StunBlock => format!(
                "{}{}",
                pick(lang, "防晕", "防暈", "SB", "耐"),
                effect.charges
            ),
            Kind::Trap if effect.value_bp >= 7000 => {
                format!(
                    "{}{}",
                    pick(lang, "佯", "佯", "F", "偽"),
                    percent(effect.value_bp)
                )
            }
            _ => format!(
                "{}{}",
                school_short(effect.school, lang),
                percent(effect.value_bp)
            ),
        };
        out.push_str(&format!("[{index}]{tag}"));
    }
    if index == 0 {
        out.push_str(pick(lang, "无", "無", "-", "無"));
    }
    out
}

pub fn statuses(seat: &CombatantState, lang: &str) -> String {
    let dot = seat.over_time.iter().filter(|e| !e.is_heal).count();
    let hot = seat.over_time.iter().filter(|e| e.is_heal).count();
    let absorb: u32 = seat
        .wards
        .iter()
        .filter(|e| e.kind == Kind::Absorb)
        .filter_map(|e| e.remaining)
        .map(u32::from)
        .sum();
    let mut parts = Vec::new();
    if seat.stun_rounds > 0 {
        parts.push(format!(
            "{}{}",
            pick(lang, "晕", "暈", "STN", "暈"),
            seat.stun_rounds
        ));
    }
    if dot > 0 {
        parts.push(format!("{}{dot}", pick(lang, "毒", "毒", "DoT", "毒")));
    }
    if hot > 0 {
        parts.push(format!("{}{hot}", pick(lang, "愈", "癒", "HoT", "癒")));
    }
    if absorb > 0 {
        parts.push(format!("{}{absorb}", pick(lang, "吸", "吸", "ABS", "吸")));
    }
    parts.join(" ")
}

pub struct SeatCardView<'a> {
    pub seat: &'a CombatantState,
    pub display_name: &'a str,
    pub palette: Palette,
    pub lang: &'a str,
    pub focused: bool,
    pub active: bool,
}

pub fn draw(buffer: &mut Buffer, area: Rect, view: SeatCardView<'_>) {
    if area.is_empty() {
        return;
    }
    let seat = view.seat;
    let palette = view.palette;
    let alive = seat.is_alive();
    let sc_color = school_color(seat.school);
    let (border_style, border_fg, bg) = if !alive {
        (BorderStyle::Rounded, palette.muted, palette.panel_alt)
    } else if view.active {
        (BorderStyle::Double, palette.gold, palette.panel)
    } else if view.focused {
        (BorderStyle::Double, palette.danger, palette.panel)
    } else {
        (BorderStyle::Rounded, sc_color, palette.panel)
    };

    let header = format!(
        "{}[{}] {} {}",
        if view.active {
            "▸"
        } else if view.focused {
            ">"
        } else {
            ""
        },
        seat_code(seat.seat),
        school_short(seat.school, view.lang),
        view.display_name
    );

    if area.height < 4 || area.width < 10 {
        halfblock::fill(buffer, area, bg);
        halfblock::text(
            buffer,
            row(area, 0),
            &header,
            Style::new()
                .fg(if alive { sc_color } else { palette.muted })
                .bg(bg)
                .add_modifier(Modifier::BOLD),
        );
        if area.height >= 2 {
            let hp_line = format!("HP {}/{}", seat.hp, seat.max_hp);
            halfblock::text(
                buffer,
                row(area, 1),
                &hp_line,
                Style::new().fg(palette.text).bg(bg),
            );
        }
        if area.height >= 3 {
            draw_pip_line(buffer, row(area, 2), seat, palette, view.lang, bg);
        }
        return;
    }

    let inner = halfblock::draw_titled_box(
        buffer,
        area,
        &header,
        border_style,
        border_fg,
        if !alive {
            palette.muted
        } else if view.active {
            palette.gold
        } else if view.focused {
            palette.danger
        } else {
            sc_color
        },
        bg,
    );

    if inner.is_empty() {
        return;
    }

    // Row 0: Solid HP gauge + exact HP numbers
    let hp_row = row(inner, 0);
    let hp_text = if alive {
        format!(" {}/{}", seat.hp, seat.max_hp)
    } else {
        format!(" {}", pick(view.lang, "阵亡", "陣亡", "KO", "戦闘不能"))
    };
    let text_w = u16::try_from(hp_text.len()).unwrap_or(8).min(hp_row.width);
    let bar_w = hp_row.width.saturating_sub(text_w);
    let hp_ratio = u32::from(seat.hp) * 100 / u32::from(seat.max_hp.max(1));
    let hp_color = if !alive {
        palette.muted
    } else if hp_ratio > 50 {
        palette.hp_high
    } else if hp_ratio > 25 {
        palette.hp_mid
    } else {
        palette.hp_low
    };
    if bar_w >= 2 {
        halfblock::draw_bar(
            buffer,
            Rect::new(hp_row.x, hp_row.y, bar_w, 1),
            u32::from(seat.hp),
            u32::from(seat.max_hp),
            hp_color,
            palette.border,
            bg,
        );
    }
    halfblock::right_aligned(
        buffer,
        hp_row,
        &hp_text,
        Style::new()
            .fg(hp_color)
            .bg(bg)
            .add_modifier(Modifier::BOLD),
    );

    // Row 1: Gold/White 7-Pip bar + Status tags
    if inner.height >= 2 {
        draw_pip_line(buffer, row(inner, 1), seat, palette, view.lang, bg);
    }

    // Row 2+: Compact LIFO Charms & Wards
    let charm_prefix = pick(view.lang, "刀", "刀", "C", "刃");
    let ward_prefix = pick(view.lang, "盾", "盾", "W", "盾");
    if inner.height >= 4 {
        let charm_color = charm_strip_color(&seat.charms, palette);
        let ward_color = ward_strip_color(&seat.wards, palette);
        halfblock::text(
            buffer,
            row(inner, 2),
            &stack(charm_prefix, &seat.charms, view.lang),
            Style::new().fg(charm_color).bg(bg),
        );
        halfblock::text(
            buffer,
            row(inner, 3),
            &stack(ward_prefix, &seat.wards, view.lang),
            Style::new().fg(ward_color).bg(bg),
        );
    } else if inner.height >= 3 {
        let combined = format!(
            "{}  {}",
            stack(charm_prefix, &seat.charms, view.lang),
            stack(ward_prefix, &seat.wards, view.lang)
        );
        let color = if !seat.wards.is_empty() {
            ward_strip_color(&seat.wards, palette)
        } else {
            charm_strip_color(&seat.charms, palette)
        };
        halfblock::text(
            buffer,
            row(inner, 2),
            &combined,
            Style::new().fg(color).bg(bg),
        );
    }
}

fn draw_pip_line(
    buffer: &mut Buffer,
    area: Rect,
    seat: &CombatantState,
    palette: Palette,
    lang: &str,
    bg: Color,
) {
    if area.is_empty() {
        return;
    }
    let pips_to_draw = area.width.min(7);
    for x in 0..pips_to_draw {
        let (symbol, color) = if x < u16::from(seat.power_pips) {
            ('●', palette.gold)
        } else if x < u16::from(seat.power_pips) + u16::from(seat.white_pips) {
            ('○', Color::White)
        } else {
            ('·', palette.muted)
        };
        halfblock::set_cell(buffer, area.x + x, area.y, symbol, color, bg);
    }
    let after = pips_to_draw.saturating_add(1);
    if after < area.width {
        let st = statuses(seat, lang);
        let has_status = !st.is_empty();
        let label = if !has_status {
            let eff = u16::from(seat.white_pips) + u16::from(seat.power_pips) * 2;
            format!("{eff}{}", pick(lang, "豆", "豆", "p", "豆"))
        } else {
            st
        };
        let fg = if seat.stun_rounds > 0 {
            palette.danger
        } else if has_status {
            palette.accent
        } else {
            palette.muted
        };
        halfblock::text(
            buffer,
            Rect::new(area.x + after, area.y, area.width - after, 1),
            &label,
            Style::new().fg(fg).bg(bg),
        );
    }
}

fn charm_strip_color(effects: &[HangingEffect], palette: Palette) -> Color {
    if effects.is_empty() {
        return palette.muted;
    }
    if effects
        .iter()
        .any(|e| e.kind == Kind::Dispel || e.value_bp < 0)
    {
        palette.danger
    } else {
        palette.success
    }
}

fn ward_strip_color(effects: &[HangingEffect], palette: Palette) -> Color {
    if effects.is_empty() {
        return palette.muted;
    }
    if effects
        .iter()
        .any(|e| e.kind == Kind::Trap && e.value_bp >= 7000)
    {
        palette.gold
    } else if effects.iter().any(|e| e.kind == Kind::Prism) {
        loc::parse_school_slug("storm").map_or(palette.accent, school_color)
    } else if effects.iter().any(|e| e.kind == Kind::Trap) {
        palette.danger
    } else {
        palette.item_blue
    }
}
