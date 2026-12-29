// SPDX-License-Identifier: GPL-3.0-only

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
};
use wdt_core::{CombatantState, HangingEffectKind, SeatId, TeamSide, estimate_damage_range};
use wdt_model::{EffectAtom, I18nCatalog, SpellCatalog, SpellDef};

use super::{hitmap::Target, seat_card};
use crate::{
    app::battle::Battle,
    loc::{
        pick, pip_cost_short, school_label, seat_code, source_label, spell_description, spell_name,
        target_label,
    },
    renderer::halfblock::{self, BorderStyle},
    sprites::SpriteStore,
    theme::{Palette, school_color},
    widgets::row,
};

pub struct Preview<'a> {
    pub battle: &'a Battle,
    pub spells: &'a SpellCatalog,
    pub i18n: &'a I18nCatalog,
    pub lang: &'a str,
    pub sprites: &'a SpriteStore,
    pub hover: Option<Target>,
}

/// Compact context-sensitive floating spell & numeric LIFO calculator card (max 32 cols).
/// Written directly into `Buffer` over the 3D Duel Circle only when hovering/selecting a card
/// or inspecting a combatant—zero permanent side wall!
pub fn draw_floating_card(buffer: &mut Buffer, area: Rect, palette: Palette, preview: Preview<'_>) {
    if area.width < 18 || area.height < 8 {
        return;
    }
    draw_inspector_pane(buffer, area, palette, &preview);
}

/// Compact floating toggleable `[L]` combat log drawer written directly into `Buffer`.
pub fn draw_floating_log(buffer: &mut Buffer, area: Rect, palette: Palette, preview: Preview<'_>) {
    if area.width < 18 || area.height < 4 {
        return;
    }
    draw_combat_log_pane(buffer, area, palette, &preview);
}

pub fn draw(
    buffer: &mut Buffer,
    area: Rect,
    palette: Palette,
    _size: (u16, u16),
    preview: Preview<'_>,
) {
    if area.is_empty() {
        return;
    }
    let log_h: u16 = if area.height >= 36 {
        11
    } else if area.height >= 26 {
        8
    } else {
        0
    };
    let insp_area = Rect::new(
        area.x,
        area.y,
        area.width,
        area.height.saturating_sub(log_h),
    );
    let log_area = Rect::new(area.x, insp_area.bottom(), area.width, log_h);
    draw_inspector_pane(buffer, insp_area, palette, &preview);
    if log_area.height >= 4 {
        draw_combat_log_pane(buffer, log_area, palette, &preview);
    }
}

fn draw_inspector_pane(buffer: &mut Buffer, area: Rect, palette: Palette, preview: &Preview<'_>) {
    if area.is_empty() {
        return;
    }
    let title = pick(
        preview.lang,
        "法术精算 · LIFO",
        "法術精算 · LIFO",
        "SPELL · LIFO",
        "呪文詳細 · LIFO",
    );
    let inner = halfblock::draw_titled_box(
        buffer,
        area,
        title,
        BorderStyle::Rounded,
        palette.gold,
        palette.accent,
        palette.panel,
    );
    if inner.is_empty() {
        return;
    }

    let text = Style::new().fg(palette.text).bg(palette.panel);
    let muted = Style::new().fg(palette.muted).bg(palette.panel);
    let accent = Style::new()
        .fg(palette.accent)
        .bg(palette.panel)
        .add_modifier(Modifier::BOLD);

    let caster = preview.battle.player();
    let hover_target = match preview.hover {
        Some(Target::Seat(player, slot)) => Some(SeatId {
            team: if player {
                TeamSide::Player
            } else {
                TeamSide::Enemy
            },
            slot,
        }),
        _ => None,
    };
    let target = hover_target.or(preview.battle.target).or_else(|| {
        preview
            .battle
            .state
            .combatants
            .iter()
            .find(|c| c.seat.team == TeamSide::Enemy && c.is_alive())
            .map(|c| c.seat)
    });
    let hovered_card_index = match preview.hover {
        Some(Target::Card(index)) => Some(index),
        _ => None,
    };
    let card_index = hovered_card_index.or(preview.battle.selected);
    let card = caster
        .zip(card_index)
        .and_then(|(c, i)| c.hand.get(i))
        .and_then(|id| preview.spells.get(*id));

    let mut y = 0u16;
    if let Some(spell) = card {
        let art_box_w: u16 = if inner.width >= 26 && inner.height >= 12 {
            12
        } else {
            0
        };
        let art_box_h: u16 = if art_box_w > 0 { 8 } else { 0 };
        if art_box_w > 0
            && let Some(raster) = preview.sprites.with_fallback(
                &format!("spells/{}.px", spell.sprite_slug),
                spell.school,
                (16, 20),
            )
        {
            halfblock::draw_fit(
                buffer,
                Rect::new(inner.x, inner.y, art_box_w, art_box_h),
                raster,
                palette.panel,
            );
            let meta_x = inner.x + art_box_w + 1;
            let meta_w = inner.width.saturating_sub(art_box_w + 1);
            let sc_color = school_color(spell.school);
            let name = spell_name(spell, preview.i18n, preview.lang);
            let mut my = 0u16;
            for line in halfblock::wrap_lines(&name, usize::from(meta_w))
                .into_iter()
                .take(2)
            {
                halfblock::text(
                    buffer,
                    Rect::new(meta_x, inner.y + my, meta_w, 1),
                    &line,
                    Style::new()
                        .fg(sc_color)
                        .bg(palette.panel)
                        .add_modifier(Modifier::BOLD),
                );
                my += 1;
            }
            let meta_lines = [
                format!(
                    "{} · {}",
                    school_label(spell.school, preview.lang),
                    pip_cost_short(spell.pip_cost, preview.lang)
                ),
                format!(
                    "{}: {}%",
                    pick(preview.lang, "命中", "命中", "Acc", "命中"),
                    spell.base_accuracy
                ),
                source_label(spell.source_kind, preview.lang).to_owned(),
                target_label(spell.target_kind, preview.lang).to_owned(),
            ];
            for line in meta_lines {
                if my >= art_box_h {
                    break;
                }
                halfblock::text(
                    buffer,
                    Rect::new(meta_x, inner.y + my, meta_w, 1),
                    &line,
                    muted,
                );
                my += 1;
            }
            y = art_box_h;
        } else {
            let sc_color = school_color(spell.school);
            let name = spell_name(spell, preview.i18n, preview.lang);
            halfblock::centered(
                buffer,
                row(inner, y),
                &name,
                Style::new()
                    .fg(sc_color)
                    .bg(palette.panel)
                    .add_modifier(Modifier::BOLD),
            );
            y += 1;
            let meta = format!(
                "{} · {} · {}%",
                school_label(spell.school, preview.lang),
                pip_cost_short(spell.pip_cost, preview.lang),
                spell.base_accuracy
            );
            halfblock::centered(buffer, row(inner, y), &meta, muted);
            y += 1;
        }

        let desc = spell_description(spell, preview.i18n, preview.lang);
        for line in halfblock::wrap_lines(&desc, usize::from(inner.width))
            .into_iter()
            .take(2)
        {
            if y >= inner.height {
                break;
            }
            halfblock::text(buffer, row(inner, y), &line, text);
            y += 1;
        }

        if y < inner.height {
            halfblock::draw_hline(
                buffer,
                inner,
                inner.y + y,
                '─',
                palette.border,
                palette.panel,
            );
            y += 1;
        }

        // Real Numeric LIFO Damage Pipeline Breakdown
        if let Some((caster_state, target_seat)) = caster.zip(target)
            && y < inner.height
        {
            let target_state = preview
                .battle
                .shown()
                .combatants
                .iter()
                .find(|c| c.seat == target_seat);
            let target_hp = target_state.map_or(0, |c| c.hp);
            let target_name = preview.battle.seat_name(target_seat);
            let header = format!("▸ {} [{}]", target_name, seat_code(target_seat));
            halfblock::text(buffer, row(inner, y), &header, accent);
            y += 1;

            let estimate = estimate_damage_range(
                &preview.battle.state.bot_view(caster_state.seat),
                caster_state.seat,
                spell.id,
                target_seat,
                preview.spells,
            );

            if y < inner.height {
                let lethal = if estimate.min_dmg >= target_hp && target_hp > 0 {
                    pick(
                        preview.lang,
                        " [必杀!]",
                        " [必殺!]",
                        " [LETHAL!]",
                        " [確殺!]",
                    )
                } else if estimate.max_dmg >= target_hp && target_hp > 0 {
                    pick(
                        preview.lang,
                        " [可斩杀]",
                        " [可斬殺]",
                        " [Can KO]",
                        " [撃破圏]",
                    )
                } else {
                    ""
                };
                let range_line = if estimate.max_dmg > 0 {
                    format!(
                        "{}: {}-{} ({}){lethal}",
                        pick(preview.lang, "预计伤害", "預計傷害", "Est. DMG", "予測"),
                        estimate.min_dmg,
                        estimate.max_dmg,
                        school_label(estimate.final_school, preview.lang)
                    )
                } else {
                    pick(
                        preview.lang,
                        "辅助 / 增益 / 治疗法术",
                        "輔助 / 增益 / 治療法術",
                        "Utility / Buff / Heal spell",
                        "補助・回復スペル",
                    )
                    .to_owned()
                };
                let dmg_style = if !lethal.is_empty() {
                    Style::new()
                        .fg(palette.gold)
                        .bg(palette.panel)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::new().fg(palette.text).bg(palette.panel)
                };
                halfblock::text(buffer, row(inner, y), &range_line, dmg_style);
                y += 1;
            }

            if estimate.max_dmg > 0
                && let Some(t_state) = target_state
            {
                let global_note = preview.battle.shown().globals.last().map(|g| {
                    format!(
                        "{} {:+}%",
                        school_label(g.school, preview.lang),
                        g.value_bp / 100
                    )
                });
                for line in numeric_lifo_lines(
                    spell,
                    caster_state,
                    t_state,
                    estimate.final_school,
                    global_note.as_deref(),
                    preview.lang,
                ) {
                    if y >= inner.height {
                        break;
                    }
                    halfblock::text(buffer, row(inner, y), &line, muted);
                    y += 1;
                }
            }
        }
    } else if let Some(seat_state) = target.and_then(|t| {
        preview
            .battle
            .shown()
            .combatants
            .iter()
            .find(|c| c.seat == t)
    }) {
        let sc_color = school_color(seat_state.school);
        let title_line = format!(
            "[{}] {}",
            seat_code(seat_state.seat),
            preview.battle.seat_name(seat_state.seat)
        );
        halfblock::centered(
            buffer,
            row(inner, y),
            &title_line,
            Style::new()
                .fg(sc_color)
                .bg(palette.panel)
                .add_modifier(Modifier::BOLD),
        );
        y += 1;
        let info_lines = [
            format!(
                "{}: {}  │  HP {}/{}",
                pick(preview.lang, "学派", "學派", "School", "流派"),
                school_label(seat_state.school, preview.lang),
                seat_state.hp,
                seat_state.max_hp
            ),
            format!(
                "{}: {}● {}○  ({}% {})",
                pick(preview.lang, "魔豆", "魔豆", "Pips", "豆"),
                seat_state.power_pips,
                seat_state.white_pips,
                seat_state.gear.power_pip_chance,
                pick(preview.lang, "金豆", "金豆", "PP", "金豆")
            ),
            seat_card::stack(
                pick(preview.lang, "刀/弱", "刀/弱", "Charms", "刃"),
                &seat_state.charms,
                preview.lang,
            ),
            seat_card::stack(
                pick(preview.lang, "盾/陷", "盾/陷", "Wards", "盾"),
                &seat_state.wards,
                preview.lang,
            ),
        ];
        for line in info_lines {
            for wrapped in halfblock::wrap_lines(&line, usize::from(inner.width)) {
                if y >= inner.height {
                    break;
                }
                halfblock::text(buffer, row(inner, y), &wrapped, text);
                y += 1;
            }
        }
    }
}

fn numeric_lifo_lines(
    spell: &SpellDef,
    caster: &CombatantState,
    target: &CombatantState,
    final_school: wdt_model::School,
    global_note: Option<&str>,
    lang: &str,
) -> Vec<String> {
    let mut out = Vec::new();
    let gear_pct = caster
        .gear
        .damage_pct
        .get(&spell.school)
        .copied()
        .unwrap_or(0);
    let gear_flat = caster
        .gear
        .flat_damage
        .get(&spell.school)
        .copied()
        .unwrap_or(0);
    let resist = target
        .gear
        .resist_pct
        .get(&final_school)
        .copied()
        .unwrap_or(0);
    let is_drain = spell
        .effects
        .iter()
        .any(|e| matches!(e, EffectAtom::Drain { .. }));

    out.push(format!(
        "  {}: {:+}%/{:+}  {}: {:+}%",
        pick(lang, "装备", "裝備", "Gear", "装備"),
        gear_pct,
        gear_flat,
        pick(lang, "抗性", "抗性", "Res", "耐性"),
        resist
    ));

    let active_charms: Vec<String> = caster
        .charms
        .iter()
        .rev()
        .filter(|c| {
            c.kind == HangingEffectKind::Charm
                && (c.school == spell.school || c.school == wdt_model::School::Universal)
        })
        .take(3)
        .map(|c| seat_card::percent(c.value_bp))
        .collect();
    let charm_summary = if active_charms.is_empty() {
        pick(lang, "无", "無", "none", "無").to_owned()
    } else {
        active_charms.join("×")
    };
    out.push(format!(
        "  {}: {charm_summary}",
        pick(lang, "攻刀(LIFO)", "攻刀(LIFO)", "Blades", "刃(LIFO)")
    ));

    if let Some(gn) = global_note {
        out.push(format!(
            "  {}: {gn}",
            pick(lang, "全场光环", "全場光環", "Global", "全体場")
        ));
    }

    let active_wards: Vec<String> = target
        .wards
        .iter()
        .rev()
        .filter(|w| {
            matches!(
                w.kind,
                HangingEffectKind::Trap | HangingEffectKind::Shield | HangingEffectKind::Prism
            )
        })
        .take(3)
        .map(|w| {
            if w.kind == HangingEffectKind::Prism {
                pick(lang, "棱镜", "稜鏡", "Prism", "稜鏡").to_owned()
            } else {
                seat_card::percent(w.value_bp)
            }
        })
        .collect();
    let ward_summary = if active_wards.is_empty() {
        pick(lang, "无", "無", "none", "無").to_owned()
    } else {
        active_wards.join("→")
    };
    out.push(format!(
        "  {}: {ward_summary}",
        pick(lang, "盾/陷(LIFO)", "盾/陷(LIFO)", "Wards", "盾罠")
    ));

    if is_drain {
        out.push(format!(
            "  ▸ {}",
            pick(
                lang,
                "吸血穿透吸收盾，按50%回血",
                "吸血穿透吸收盾，按50%回血",
                "Drain pierces Absorb, heals 50%",
                "吸収盾貫通・50%回復"
            )
        ));
    }
    out
}

fn draw_combat_log_pane(buffer: &mut Buffer, area: Rect, palette: Palette, preview: &Preview<'_>) {
    let title = pick(
        preview.lang,
        "战斗记录 [L 关闭]",
        "戰鬥記錄 [L 關閉]",
        "COMBAT LOG [L]",
        "戦闘ログ [L]",
    );
    let inner = halfblock::draw_titled_box(
        buffer,
        area,
        title,
        BorderStyle::Rounded,
        palette.accent,
        palette.gold,
        palette.panel_alt,
    );
    if inner.is_empty() {
        return;
    }
    let lines: Vec<&str> = preview.battle.presenter.lines(usize::from(inner.height));
    for (idx, line) in lines.into_iter().enumerate() {
        let y = u16::try_from(idx).unwrap_or(u16::MAX);
        if y >= inner.height {
            break;
        }
        let color = if line.contains("伤害")
            || line.contains("damage")
            || line.contains("哑火")
            || line.contains("fizzle")
            || line.contains("驱散")
            || line.contains("dispel")
        {
            palette.danger
        } else if line.contains("回复")
            || line.contains('+')
            || line.contains("胜利")
            || line.contains("Victory")
        {
            palette.success
        } else if line.contains("施放") || line.contains("casts") {
            palette.gold
        } else {
            palette.text
        };
        halfblock::text(
            buffer,
            row(inner, y),
            &format!("· {line}"),
            Style::new().fg(color).bg(palette.panel_alt),
        );
    }
}
