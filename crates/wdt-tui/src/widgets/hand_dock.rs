// SPDX-License-Identifier: GPL-3.0-only

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
};
use wdt_core::CombatantState;
use wdt_model::{I18nCatalog, PipCost, SpellCatalog, SpellDef, SpellSourceKind};

use super::{
    hitmap::{Command, Target, UiHitMap},
    seat_card,
};
use crate::{
    loc::{pick, pip_cost_short, school_short, seat_code, spell_compact_effect, spell_name},
    renderer::{
        halfblock::{self, BorderStyle},
        subpixel::{blend_rgb, color_to_rgb},
    },
    sprites::SpriteStore,
    theme::{Palette, school_color},
    widgets::{equal_slots, row},
};

pub struct HandDockView<'a> {
    pub seat: Option<&'a CombatantState>,
    pub globe_seat: Option<&'a CombatantState>,
    pub selected: Option<usize>,
    pub spells: &'a SpellCatalog,
    pub sprites: &'a SpriteStore,
    pub i18n: &'a I18nCatalog,
    pub lang: &'a str,
    pub time: f32,
}

/// Wizard101's iconic bottom planning bar:
/// - LEFT: Authentic Halfblock Red Crystal Health Globe + `[A1]` School Crest + 7-Pip Bar + full `HP/MaxHP`
/// - CENTER: 7 portrait-framed spell cards WITH live mini Halfblock spell pixel art (even when unselected!)
/// - RIGHT: Stacked `[DRAW TC (n)]` + `[PASS P]` + `[PILES V]` controls!
pub fn draw(bar: &mut super::button_bar::ButtonBar<'_>, area: Rect, view: HandDockView<'_>) {
    if area.is_empty() {
        return;
    }
    let left_w: u16 = if area.width >= 104 && area.height >= 6 {
        18
    } else if area.width >= 84 && area.height >= 6 {
        15
    } else {
        0
    };
    let right_w: u16 = if area.width >= 96 && area.height >= 4 {
        13
    } else if area.width >= 76 && area.height >= 4 {
        11
    } else {
        0
    };

    let left_area = Rect::new(area.x, area.y, left_w, area.height);
    let hand_area = Rect::new(
        area.x + left_w,
        area.y,
        area.width.saturating_sub(left_w + right_w),
        area.height,
    );
    let right_area = Rect::new(hand_area.right(), area.y, right_w, area.height);

    // 1. Left Wizard101 Iconic Red Health Globe + Pips + School Crest Cluster (stays lit on Victory/Defeat!)
    if left_area.width > 0 {
        draw_health_globe_cluster(
            bar,
            left_area,
            view.globe_seat.or(view.seat),
            view.lang,
            view.time,
        );
    }

    // 2. Center 7 Portrait Spell Cards with live mini pixel art!
    for (i, slot) in equal_slots(hand_area, 7).into_iter().enumerate() {
        let Some((seat, id)) = view
            .seat
            .and_then(|seat| seat.hand.get(i).map(|id| (seat, id)))
        else {
            draw_empty_slot(bar.buffer, slot, i, bar.palette, view.lang);
            continue;
        };
        let Some(spell) = view.spells.get(*id) else {
            continue;
        };
        let source = seat
            .hand_source
            .get(i)
            .copied()
            .unwrap_or(spell.source_kind);
        let affordable = can_afford(seat, spell);
        let target = Target::Card(i);
        let selected = view.selected == Some(i);
        let hovered = bar.hover == Some(target);
        let lifted = selected || hovered;
        let top = if area.height >= 7 && !lifted { 1 } else { 0 };
        let rect = Rect::new(
            slot.x,
            slot.y + top,
            slot.width,
            slot.height.saturating_sub(top),
        );
        let frame_color = if !affordable {
            bar.palette.muted
        } else {
            match source {
                SpellSourceKind::Trained => school_color(spell.school),
                SpellSourceKind::TreasureCard => bar.palette.gold,
                SpellSourceKind::ItemCard | SpellSourceKind::PetCard => bar.palette.item_blue,
            }
        };
        let name = spell_name(spell, view.i18n, view.lang);
        let cost = pip_cost_short(spell.pip_cost, view.lang);
        let summary = spell_compact_effect(spell, view.lang);
        let mini_art = view.sprites.with_fallback(
            &format!("spells/{}.px", spell.sprite_slug),
            spell.school,
            (16, 20),
        );
        draw_card(
            bar.buffer,
            bar.hits,
            rect,
            CardRender {
                slot_index: i,
                target,
                name: &name,
                cost: &cost,
                accuracy: spell.base_accuracy,
                summary: &summary,
                source,
                frame_color,
                school_rgb: color_to_rgb(school_color(spell.school)),
                affordable,
                selected,
                hovered,
                mini_art,
                lang: view.lang,
            },
            bar.palette,
        );
    }

    // 3. Right Wizard101 Draw TC + Pass + Piles Cluster
    if right_area.width > 0 {
        draw_right_controls(bar, right_area, view.seat, view.lang);
    }
}

pub fn can_afford(seat: &CombatantState, spell: &SpellDef) -> bool {
    let total = seat.white_pips + seat.power_pips;
    let effective = if spell.school == seat.school {
        seat.white_pips + seat.power_pips * 2
    } else {
        total
    };
    match spell.pip_cost {
        PipCost::Fixed(0) => true,
        PipCost::Fixed(cost) => effective >= cost,
        PipCost::AllPips => total >= 1,
    }
}

/// Authentic Wizard101 bottom-left Red Crystal Health Globe + `[A1]` School Crest + Pips!
fn draw_health_globe_cluster(
    bar: &mut super::button_bar::ButtonBar<'_>,
    area: Rect,
    seat: Option<&CombatantState>,
    lang: &str,
    time: f32,
) {
    let box_rect = Rect::new(area.x, area.y, area.width.saturating_sub(1), area.height);
    if box_rect.width < 12 || box_rect.height < 5 {
        return;
    }
    let Some(seat) = seat else {
        let _ = halfblock::draw_box(
            bar.buffer,
            box_rect,
            BorderStyle::Rounded,
            bar.palette.border,
            bar.palette.panel_alt,
        );
        return;
    };

    let target = Target::Seat(true, seat.seat.slot);
    bar.hits.add(target, box_rect);
    let hovered = bar.hover == Some(target);
    let sc_color = school_color(seat.school);
    let border_style = if hovered {
        BorderStyle::Double
    } else {
        BorderStyle::Rounded
    };
    let border_fg = if hovered { bar.palette.gold } else { sc_color };
    let title = format!(
        "[{}] {}",
        seat_code(seat.seat),
        school_short(seat.school, lang)
    );
    let inner = halfblock::draw_titled_box(
        bar.buffer,
        box_rect,
        &title,
        border_style,
        border_fg,
        sc_color,
        bar.palette.panel,
    );
    if inner.width < 10 || inner.height < 3 {
        return;
    }

    // Reserve bottom row of inner box for full un-truncated `HP/MaxHP` readout!
    let globe_rows = inner.height.saturating_sub(1).clamp(3, 5);
    let globe_w = if inner.width >= 15 { 7 } else { 6 };
    let globe_rect = Rect::new(inner.x, inner.y, globe_w, globe_rows);
    let fill_ratio = f32::from(seat.hp) / f32::from(seat.max_hp.max(1));
    draw_red_health_globe(bar.buffer, globe_rect, fill_ratio, bar.palette.panel, time);

    // Right column beside globe: 7-pip bar + effective pips + compact active charms/wards
    let meta_x = inner.x + globe_w + 1;
    let meta_w = inner.width.saturating_sub(globe_w + 1);
    if meta_w >= 4 {
        // Row 0: 7 pip dots (● gold / ○ white / · empty)
        let pip_count = meta_w.min(7);
        for i in 0..pip_count {
            let (sym, fg) = if i < u16::from(seat.power_pips) {
                ('●', bar.palette.gold)
            } else if i < u16::from(seat.power_pips) + u16::from(seat.white_pips) {
                ('○', Color::White)
            } else {
                ('·', bar.palette.muted)
            };
            halfblock::set_cell(bar.buffer, meta_x + i, inner.y, sym, fg, bar.palette.panel);
        }

        // Row 1: Effective school pips + power pip chance
        if globe_rows >= 2 {
            let eff = u16::from(seat.white_pips) + u16::from(seat.power_pips) * 2;
            let pip_label = format!(
                "{eff}{} {}%",
                pick(lang, "豆", "豆", "P", "豆"),
                seat.gear.power_pip_chance
            );
            halfblock::text(
                bar.buffer,
                Rect::new(meta_x, inner.y + 1, meta_w, 1),
                &pip_label,
                Style::new()
                    .fg(bar.palette.gold)
                    .bg(bar.palette.panel)
                    .add_modifier(Modifier::BOLD),
            );
        }

        // Row 2: Active Charms (Blades) summary
        if globe_rows >= 3 {
            let c_str = if seat.charms.is_empty() {
                format!("{}:-", pick(lang, "刀", "刀", "C", "刃"))
            } else {
                seat_card::stack(pick(lang, "刀", "刀", "C", "刃"), &seat.charms, lang)
            };
            let c_fg = if seat.charms.is_empty() {
                bar.palette.muted
            } else {
                bar.palette.success
            };
            halfblock::text(
                bar.buffer,
                Rect::new(meta_x, inner.y + 2, meta_w, 1),
                &c_str,
                Style::new().fg(c_fg).bg(bar.palette.panel),
            );
        }

        // Row 3: Active Wards (Shields/Traps) or statuses
        if globe_rows >= 4 {
            let w_str = if !seat.wards.is_empty() {
                seat_card::stack(pick(lang, "盾", "盾", "W", "盾"), &seat.wards, lang)
            } else {
                let st = seat_card::statuses(seat, lang);
                if st.is_empty() {
                    format!("{}:-", pick(lang, "盾", "盾", "W", "盾"))
                } else {
                    st
                }
            };
            let w_fg = if seat.wards.is_empty() {
                bar.palette.muted
            } else {
                bar.palette.item_blue
            };
            halfblock::text(
                bar.buffer,
                Rect::new(meta_x, inner.y + 3, meta_w, 1),
                &w_str,
                Style::new().fg(w_fg).bg(bar.palette.panel),
            );
        }
    }

    // Bottom full-width HP line — NEVER truncated!
    let hp_row = row(inner, inner.height.saturating_sub(1));
    let hp_pct = u32::from(seat.hp) * 100 / u32::from(seat.max_hp.max(1));
    let hp_fg = if hp_pct > 50 {
        bar.palette.hp_high
    } else if hp_pct > 25 {
        bar.palette.hp_mid
    } else {
        bar.palette.hp_low
    };
    let hp_line = format!("{}/{} HP", seat.hp, seat.max_hp);
    halfblock::centered(
        bar.buffer,
        hp_row,
        &hp_line,
        Style::new()
            .fg(hp_fg)
            .bg(bar.palette.panel)
            .add_modifier(Modifier::BOLD),
    );
}

/// Procedurally draw Wizard101's iconic crystal Red Health Globe via Halfblock (`'▀'`) pixels.
fn draw_red_health_globe(
    buffer: &mut Buffer,
    area: Rect,
    fill_ratio: f32,
    panel_bg: Color,
    time: f32,
) {
    let pw = usize::from(area.width);
    let ph = usize::from(area.height) * 2;
    if pw < 3 || ph < 4 {
        return;
    }
    let bg_rgb = color_to_rgb(panel_bg);
    let cx = (pw as f32 - 1.0) * 0.5;
    let cy = (ph as f32 - 1.0) * 0.5;
    let rx = (pw as f32 * 0.48).max(1.5);
    let ry = (ph as f32 * 0.48).max(1.5);
    let fill = fill_ratio.clamp(0.0, 1.0);

    let sample = |px: usize, py: usize| -> Color {
        let dx = (px as f32 - cx) / rx;
        let dy = (py as f32 - cy) / ry;
        let r = (dx * dx + dy * dy).sqrt();
        if r > 1.02 {
            return panel_bg;
        }
        // Ornate metallic gold-bronze glass bezel
        if r > 0.84 {
            let rim_hi = (-dx * 0.6 - dy * 0.6 + 0.5).clamp(0.0, 1.0);
            let rim = blend_rgb([132, 98, 52], [248, 214, 118], rim_hi);
            return Color::Rgb(rim[0], rim[1], rim[2]);
        }
        // Normalized vertical level from bottom (0.0) to top (1.0)
        let v = 1.0 - (py as f32 / (ph as f32 - 1.0));
        let wave = 0.045 * (dx * 4.5 + time * 3.4).sin();
        let mut col = if fill > 0.001 && v <= fill + wave {
            // Luminous crimson potion liquid with depth shading & bright meniscus highlight
            let depth = (1.0 - v).clamp(0.0, 1.0);
            let mut liq = blend_rgb([238, 48, 52], [134, 14, 24], depth * 0.72 + r * 0.25);
            if (v - (fill + wave)).abs() < 0.09 {
                liq = blend_rgb(liq, [255, 148, 132], 0.55);
            }
            liq
        } else {
            // Smoked empty crystal interior
            blend_rgb(bg_rgb, [54, 34, 46], 0.65)
        };
        // Upper-left glossy specular crescent on the glass orb
        let spec_dx = dx + 0.34;
        let spec_dy = dy + 0.36;
        let sd = (spec_dx * spec_dx + spec_dy * spec_dy).sqrt();
        if sd < 0.28 {
            let k = (1.0 - sd / 0.28).powi(2);
            col = blend_rgb(col, [255, 244, 244], k * 0.78);
        }
        Color::Rgb(col[0], col[1], col[2])
    };

    for cell_y in 0..area.height {
        let py_top = usize::from(cell_y) * 2;
        let py_bot = py_top + 1;
        for cell_x in 0..area.width {
            let px = usize::from(cell_x);
            let top = sample(px, py_top);
            let bot = sample(px, py_bot);
            let x = area.x + cell_x;
            let y = area.y + cell_y;
            if x < buffer.area().right() && y < buffer.area().bottom() {
                buffer[(x, y)].set_char('▀').set_fg(top).set_bg(bot);
            }
        }
    }
}

fn draw_empty_slot(buffer: &mut Buffer, area: Rect, index: usize, palette: Palette, lang: &str) {
    if area.width < 4 || area.height < 3 {
        return;
    }
    let rect = if area.height >= 7 {
        Rect::new(area.x, area.y + 1, area.width, area.height - 1)
    } else {
        area
    };
    let inner = halfblock::draw_box(
        buffer,
        rect,
        BorderStyle::Rounded,
        palette.panel,
        palette.panel_alt,
    );
    if !inner.is_empty() {
        let mid = row(inner, inner.height / 2);
        halfblock::centered(
            buffer,
            mid,
            &format!("[{}] {}", index + 1, pick(lang, "空槽", "空槽", "-", "空")),
            Style::new().fg(palette.muted).bg(palette.panel_alt),
        );
    }
}

struct CardRender<'a> {
    slot_index: usize,
    target: Target,
    name: &'a str,
    cost: &'a str,
    accuracy: u8,
    summary: &'a str,
    source: SpellSourceKind,
    frame_color: Color,
    school_rgb: [u8; 3],
    affordable: bool,
    selected: bool,
    hovered: bool,
    mini_art: Option<&'a crate::sprites::Raster>,
    lang: &'a str,
}

fn draw_card(
    buffer: &mut Buffer,
    hits: &mut UiHitMap,
    area: Rect,
    card: CardRender<'_>,
    palette: Palette,
) {
    if area.is_empty() {
        return;
    }
    hits.add(card.target, area);

    let (border_style, border_fg, bg) = if card.selected {
        (BorderStyle::Double, palette.gold, palette.panel_alt)
    } else if card.hovered {
        (BorderStyle::Double, card.frame_color, palette.panel_alt)
    } else {
        (BorderStyle::Rounded, card.frame_color, palette.panel)
    };

    if area.height < 4 || area.width < 8 {
        halfblock::fill(buffer, area, bg);
        let style = Style::new()
            .fg(if card.selected {
                palette.gold
            } else {
                palette.text
            })
            .bg(bg);
        halfblock::text(
            buffer,
            row(area, 0),
            &format!("[{}]{}", card.slot_index + 1, card.cost),
            style,
        );
        if area.height >= 2 {
            halfblock::text(buffer, row(area, 1), card.name, style);
        }
        return;
    }

    let inner = halfblock::draw_box(buffer, area, border_style, border_fg, bg);
    if inner.is_empty() {
        return;
    }

    let src_tag = match card.source {
        SpellSourceKind::TreasureCard => pick(card.lang, "宝", "寶", "TC", "宝"),
        SpellSourceKind::ItemCard | SpellSourceKind::PetCard => {
            pick(card.lang, "装", "裝", "IT", "装")
        }
        SpellSourceKind::Trained => "",
    };

    // Row 0 inside card: [1] 1豆 75%
    let top_line = if src_tag.is_empty() {
        format!("[{}] {} {}%", card.slot_index + 1, card.cost, card.accuracy)
    } else {
        format!("[{}]{} {}", card.slot_index + 1, src_tag, card.cost)
    };
    let top_fg = if !card.affordable {
        palette.danger
    } else if card.selected {
        palette.gold
    } else {
        card.frame_color
    };
    halfblock::centered(
        buffer,
        row(inner, 0),
        &top_line,
        Style::new().fg(top_fg).bg(bg).add_modifier(Modifier::BOLD),
    );

    // Portrait card (`inner.height >= 5`): embed vivid Halfblock mini spell pixel art on EVERY card!
    let mut text_y = 1u16;
    if inner.height >= 5
        && let Some(art) = card.mini_art
    {
        let art_h = inner.height.saturating_sub(3).clamp(2, 4);
        let bg_rgb = color_to_rgb(bg);
        let art_bg_rgb = blend_rgb(bg_rgb, card.school_rgb, 0.14);
        let art_bg = Color::Rgb(art_bg_rgb[0], art_bg_rgb[1], art_bg_rgb[2]);
        let art_rect = Rect::new(inner.x, inner.y + 1, inner.width, art_h);
        halfblock::fill(buffer, art_rect, art_bg);
        halfblock::draw_fit_cropped(buffer, art_rect, art, art_bg);
        text_y = 1 + art_h;
    }

    // Localized Spell Name
    if text_y < inner.height {
        let name_fg = if !card.affordable {
            palette.muted
        } else if card.selected {
            palette.gold
        } else {
            palette.text
        };
        halfblock::centered(
            buffer,
            row(inner, text_y),
            card.name,
            Style::new().fg(name_fg).bg(bg).add_modifier(Modifier::BOLD),
        );
        text_y += 1;
    }

    // Compact Effect Badge (or low-pip warning)
    if text_y < inner.height {
        let info = if !card.affordable {
            pick(card.lang, "魔豆不足", "魔豆不足", "Low pips", "豆不足")
        } else {
            card.summary
        };
        let info_fg = if !card.affordable {
            palette.danger
        } else if card.selected {
            palette.accent
        } else {
            palette.muted
        };
        halfblock::centered(
            buffer,
            row(inner, text_y),
            info,
            Style::new().fg(info_fg).bg(bg),
        );
    }
}

/// Right Wizard101 planning flank: Gold `[DRAW TC]` drawer on top + `[PASS P]` & `[PILES V]` below!
fn draw_right_controls(
    bar: &mut super::button_bar::ButtonBar<'_>,
    area: Rect,
    seat: Option<&CombatantState>,
    lang: &str,
) {
    if area.width < 8 || area.height < 4 {
        return;
    }
    let col = Rect::new(
        area.x + 1,
        area.y,
        area.width.saturating_sub(1),
        area.height,
    );
    let enabled = seat.is_some();
    let show_bottom_pair = col.height >= 6;
    let tc_h = if show_bottom_pair {
        col.height.saturating_sub(2)
    } else {
        col.height
    };
    let tc_rect = Rect::new(col.x, col.y, col.width, tc_h);
    draw_tc_drawer(bar, tc_rect, seat, lang);

    if show_bottom_pair {
        let pass_rect = Rect::new(col.x, tc_rect.bottom(), col.width, 1);
        let piles_rect = Rect::new(col.x, tc_rect.bottom() + 1, col.width, 1);
        draw_mini_flank_btn(
            bar,
            pass_rect,
            Target::Command(Command::Pass),
            pick(lang, "跳过 [P]", "跳過 [P]", "PASS [P]", "パス [P]"),
            enabled,
            bar.palette.danger,
        );
        draw_mini_flank_btn(
            bar,
            piles_rect,
            Target::Command(Command::Piles),
            pick(lang, "牌堆 [V]", "牌堆 [V]", "PILES [V]", "山札 [V]"),
            enabled,
            bar.palette.accent,
        );
    }
}

fn draw_mini_flank_btn(
    bar: &mut super::button_bar::ButtonBar<'_>,
    area: Rect,
    target: Target,
    label: &str,
    enabled: bool,
    accent: Color,
) {
    if area.is_empty() {
        return;
    }
    if enabled {
        bar.hits.add(target, area);
    }
    let hovered = bar.hover == Some(target) && enabled;
    let (fg, bg) = if hovered {
        (bar.palette.select_fg, bar.palette.gold)
    } else if enabled {
        (accent, bar.palette.panel)
    } else {
        (bar.palette.muted, bar.palette.panel_alt)
    };
    halfblock::fill(bar.buffer, area, bg);
    halfblock::centered(
        bar.buffer,
        area,
        label,
        Style::new().fg(fg).bg(bg).add_modifier(Modifier::BOLD),
    );
}

fn draw_tc_drawer(
    bar: &mut super::button_bar::ButtonBar<'_>,
    rect: Rect,
    seat: Option<&CombatantState>,
    lang: &str,
) {
    if rect.width < 6 || rect.height < 3 {
        return;
    }
    let tc_left = seat.map_or(0, |s| s.sideboard.len());
    let hand_len = seat.map_or(7, |s| s.hand.len());
    let ready = seat.is_some() && tc_left > 0 && hand_len < 7;
    if ready {
        bar.hits.add(Target::TcDrawer, rect);
    }
    let hovered = bar.hover == Some(Target::TcDrawer) && ready;
    let (border_style, border_fg, bg) = if hovered {
        (BorderStyle::Double, bar.palette.gold, bar.palette.select_bg)
    } else if ready {
        (BorderStyle::Double, bar.palette.gold, bar.palette.panel)
    } else {
        (
            BorderStyle::Rounded,
            bar.palette.muted,
            bar.palette.panel_alt,
        )
    };
    let fg = if hovered {
        bar.palette.select_fg
    } else if ready {
        bar.palette.gold
    } else {
        bar.palette.muted
    };
    let title = pick(lang, "宝藏卡", "寶藏卡", "TC", "宝札");
    let inner =
        halfblock::draw_titled_box(bar.buffer, rect, title, border_style, border_fg, fg, bg);
    if inner.is_empty() {
        return;
    }
    let mid = inner.height / 2;
    let top_y = mid.saturating_sub(1);
    halfblock::centered(
        bar.buffer,
        row(inner, top_y),
        &format!("{} ({tc_left})", pick(lang, "抽TC", "抽TC", "DRAW", "引く")),
        Style::new().fg(fg).bg(bg).add_modifier(Modifier::BOLD),
    );
    if top_y + 1 < inner.height {
        let sub = if ready {
            pick(lang, "[T] 点击抽", "[T] 點擊抽", "[T] Click", "[T] 引く")
        } else if tc_left == 0 {
            pick(lang, "已抽空", "已抽空", "Empty", "空")
        } else {
            pick(lang, "右键弃牌", "右鍵棄牌", "Hand 7/7", "手札満")
        };
        halfblock::centered(
            bar.buffer,
            row(inner, top_y + 1),
            sub,
            Style::new().fg(fg).bg(bg),
        );
    }
}
