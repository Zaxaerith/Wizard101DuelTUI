// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeSet;

use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
};
use wdt_model::{
    CareerState, I18nCatalog, PipCost, SpellCatalog, SpellDef, SpellId, SpellSourceKind,
    TrainingTree, WorldCatalog,
};

use crate::{
    loc::{pick, pip_cost_short, school_label, spell_description, spell_name, tr},
    renderer::halfblock::{self, BorderStyle},
    sprites::SpriteStore,
    theme::school_color,
    widgets::{
        button_bar::{Button, ButtonBar},
        hitmap::{Command, Target},
        row,
    },
};

#[derive(Clone)]
pub struct TrainerOffer {
    pub trainer_id: String,
    pub trainer_name_key: String,
    pub world_id: String,
    pub spell_id: SpellId,
}

pub fn trainer_offers(
    worlds: &WorldCatalog,
    world_id: &str,
    spells: &SpellCatalog,
) -> Vec<TrainerOffer> {
    let mut offers = Vec::new();
    let mut seen = BTreeSet::new();
    // Show trainers in this world first, then all other Arc 1 trainers.
    for matching_world in [true, false] {
        for trainer in &worlds.trainers {
            if (trainer.world_id == world_id) != matching_world {
                continue;
            }
            for &spell_id in &trainer.spells {
                if spells.get(spell_id).is_some() && seen.insert((trainer.id.clone(), spell_id)) {
                    offers.push(TrainerOffer {
                        trainer_id: trainer.id.clone(),
                        trainer_name_key: trainer.name_key.clone(),
                        world_id: trainer.world_id.clone(),
                        spell_id,
                    });
                }
            }
        }
    }
    offers
}

pub fn learn_trainer_spell(
    career: &mut CareerState,
    spell: &SpellDef,
    spells: &SpellCatalog,
    i18n: &I18nCatalog,
    lang: &str,
) -> (bool, String) {
    let wiz = &mut career.wizard;
    if wiz.learned_spells.contains(&spell.id) {
        return (
            false,
            pick(
                lang,
                "你已经习得了该法术。",
                "你已經習得該法術。",
                "Spell already learned.",
                "既に習得済みです。",
            )
            .to_owned(),
        );
    }
    if wiz.level.max(1) < spell.required_level {
        return (
            false,
            format!(
                "{} Lv {}",
                pick(
                    lang,
                    "需要巫师等级",
                    "需要巫師等級",
                    "Requires Wizard Lv",
                    "必要レベル"
                ),
                spell.required_level
            ),
        );
    }
    let is_primary = spell.school == wiz.school;
    let cost = if is_primary {
        0
    } else {
        spell.training_point_cost.max(1)
    };
    let tree = TrainingTree::from_catalog(spells);
    if !is_primary {
        if let Some(node) = tree.nodes.iter().find(|n| n.spell_id == spell.id) {
            let missing_prereq = node
                .prerequisites
                .iter()
                .filter(|pre| !wiz.learned_spells.contains(pre))
                .count();
            if missing_prereq > 0 {
                return (
                    false,
                    format!(
                        "{} ({missing_prereq})",
                        pick(
                            lang,
                            "需先学习前置学派法术",
                            "需先學習前置學派法術",
                            "Missing prerequisite spells",
                            "前提呪文が未習得"
                        )
                    ),
                );
            }
        }
        if wiz.training_points < cost {
            return (
                false,
                format!(
                    "{} ({}/{})",
                    pick(
                        lang,
                        "训练点不足",
                        "訓練點不足",
                        "Not enough Training Points",
                        "訓練点不足"
                    ),
                    wiz.training_points,
                    cost
                ),
            );
        }
        wiz.training_points -= cost;
    }
    wiz.learned_spells.insert(spell.id);
    (
        true,
        format!(
            "{}: {}!",
            pick(
                lang,
                "成功习得法术",
                "成功習得法術",
                "Learned spell",
                "呪文を習得"
            ),
            spell_name(spell, i18n, lang)
        ),
    )
}

pub fn tc_shop_offers(
    worlds: &WorldCatalog,
    world_id: &str,
    spells: &SpellCatalog,
) -> Vec<SpellId> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for shop in &worlds.tc_shops {
        if shop.world_id == world_id {
            for &id in &shop.spell_ids {
                if spells.get(id).is_some() && seen.insert(id) {
                    out.push(id);
                }
            }
        }
    }
    let max_level = match world_id {
        "wizard_city" => 12,
        "krokotopia" => 22,
        "marleybone" => 32,
        "mooshu" => 42,
        _ => 50,
    };
    let mut extras: Vec<&SpellDef> = spells
        .spells
        .iter()
        .filter(|s| s.source_kind == SpellSourceKind::TreasureCard && s.required_level <= max_level)
        .collect();
    extras.sort_by_key(|s| (s.required_level, s.id));
    for sp in extras.into_iter().take(24) {
        if seen.insert(sp.id) {
            out.push(sp.id);
        }
    }
    out
}

pub fn tc_price(spell: &SpellDef) -> u32 {
    let pip = match spell.pip_cost {
        PipCost::Fixed(n) => u32::from(n),
        PipCost::AllPips => 4,
    };
    20 + u32::from(spell.required_level) * 6 + pip * 12
}

pub fn buy_tc(
    career: &mut CareerState,
    spell: &SpellDef,
    i18n: &I18nCatalog,
    lang: &str,
) -> (bool, String) {
    let price = tc_price(spell);
    if career.wizard.gold < price {
        return (
            false,
            format!(
                "{} ({}/{price})",
                pick(
                    lang,
                    "金币不足",
                    "金幣不足",
                    "Insufficient Gold",
                    "ゴールド不足"
                ),
                career.wizard.gold
            ),
        );
    }
    career.wizard.gold -= price;
    let count = career.wizard.tc_inventory.entry(spell.id).or_insert(0);
    *count = count.saturating_add(1);
    (
        true,
        format!(
            "{}: {} ({}: {count})",
            pick(lang, "购买成功", "購買成功", "Purchased", "購入完了"),
            spell_name(spell, i18n, lang),
            pick(lang, "当前库存", "當前庫存", "Owned", "所持")
        ),
    )
}

pub struct TrainerView<'a> {
    pub worlds: &'a WorldCatalog,
    pub world_id: &'a str,
    pub offers: &'a [TrainerOffer],
    pub career: &'a CareerState,
    pub spells: &'a SpellCatalog,
    pub i18n: &'a I18nCatalog,
    pub lang: &'a str,
    pub sprites: &'a SpriteStore,
    pub selection: usize,
    pub notice: Option<&'a str>,
    pub focus: Target,
}

pub fn render_trainers(bar: &mut ButtonBar<'_>, area: Rect, view: TrainerView<'_>) {
    let header_row = row(area, 0);
    halfblock::fill(bar.buffer, header_row, bar.palette.panel);
    halfblock::centered(
        bar.buffer,
        header_row,
        &format!(
            "▸ {}  │  Lv {} {}  │  {}: {} ◂",
            pick(
                view.lang,
                "乌鸦木与螺旋学派导师",
                "烏鴉木與螺旋學派導師",
                "SCHOOL TRAINERS",
                "流派導師・訓練"
            ),
            view.career.wizard.level.max(1),
            school_label(view.career.wizard.school, view.lang),
            pick(
                view.lang,
                "可用训练点",
                "可用訓練點",
                "Training Points",
                "訓練点"
            ),
            view.career.wizard.training_points
        ),
        Style::new()
            .fg(bar.palette.gold)
            .bg(bar.palette.panel)
            .add_modifier(Modifier::BOLD),
    );

    let body = Rect::new(
        area.x + 1,
        area.y + 1,
        area.width.saturating_sub(2),
        area.height.saturating_sub(2),
    );
    let left_w = body.width / 2;
    let left_box = Rect::new(body.x, body.y, left_w, body.height);
    let right_box = Rect::new(
        body.x + left_w + 1,
        body.y,
        body.width.saturating_sub(left_w + 1),
        body.height,
    );

    let list_inner = halfblock::draw_titled_box(
        bar.buffer,
        left_box,
        pick(
            view.lang,
            "导师传授法术",
            "導師傳授法術",
            "TRAINABLE SPELLS",
            "習得可能呪文",
        ),
        BorderStyle::Rounded,
        bar.palette.border,
        bar.palette.accent,
        bar.palette.panel,
    );
    let vis = usize::from(list_inner.height);
    let offset = view.selection.saturating_sub(vis.saturating_sub(2));
    let wiz = &view.career.wizard;

    for (vi, (idx, offer)) in view
        .offers
        .iter()
        .enumerate()
        .skip(offset)
        .take(vis)
        .enumerate()
    {
        let Some(sp) = view.spells.get(offer.spell_id) else {
            continue;
        };
        let t_name = tr(view.i18n, view.lang, &offer.trainer_name_key);
        let s_name = spell_name(sp, view.i18n, view.lang);
        let learned = wiz.learned_spells.contains(&sp.id);
        let cost = if sp.school == wiz.school {
            0
        } else {
            sp.training_point_cost.max(1)
        };
        let tag = if learned {
            pick(
                view.lang,
                "[● 已习得]",
                "[● 已習得]",
                "[● Learned]",
                "[● 習得済]",
            )
            .to_owned()
        } else if cost == 0 {
            pick(view.lang, "[免费]", "[免費]", "[Free]", "[無料]").to_owned()
        } else {
            format!("[{cost} TP]")
        };
        let label = format!("{s_name} · {t_name} Lv{} {tag}", sp.required_level);
        bar.put_list_row(
            row(list_inner, u16::try_from(vi).unwrap_or(0)),
            Button {
                target: Target::Menu(idx),
                label: &label,
                selected: idx == view.selection || view.focus == Target::Menu(idx),
                enabled: true,
            },
        );
    }

    let preview_idx = match bar.hover {
        Some(Target::Menu(i)) if i < view.offers.len() => i,
        _ => view.selection.min(view.offers.len().saturating_sub(1)),
    };
    let right_inner = halfblock::draw_titled_box(
        bar.buffer,
        right_box,
        pick(
            view.lang,
            "法术研习详情",
            "法術研習詳情",
            "SPELL DETAILS",
            "呪文詳細",
        ),
        BorderStyle::Rounded,
        bar.palette.border,
        bar.palette.gold,
        bar.palette.panel,
    );
    if let Some(offer) = view.offers.get(preview_idx)
        && let Some(sp) = view.spells.get(offer.spell_id)
    {
        let mut y = 0u16;
        if right_inner.height >= 16 && right_inner.width >= 36 {
            let half = right_inner.width / 2;
            if let Some(t_art) = view.sprites.with_fallback(
                &format!("characters/{}.px", offer.trainer_id),
                sp.school,
                (16, 20),
            ) {
                halfblock::draw(
                    bar.buffer,
                    Rect::new(right_inner.x, right_inner.y, half, 10),
                    t_art,
                    bar.palette.panel,
                );
            }
            if let Some(s_art) = view.sprites.with_fallback(
                &format!("spells/{}.px", sp.sprite_slug),
                sp.school,
                (16, 20),
            ) {
                halfblock::draw(
                    bar.buffer,
                    Rect::new(
                        right_inner.x + half,
                        right_inner.y,
                        right_inner.width - half,
                        10,
                    ),
                    s_art,
                    bar.palette.panel,
                );
            }
            y = 10;
        }
        let s_name = spell_name(sp, view.i18n, view.lang);
        halfblock::centered(
            bar.buffer,
            row(right_inner, y),
            &s_name,
            Style::new()
                .fg(school_color(sp.school))
                .bg(bar.palette.panel)
                .add_modifier(Modifier::BOLD),
        );
        y += 1;
        let world_label = view
            .worlds
            .worlds
            .iter()
            .find(|w| w.id == offer.world_id)
            .map(|w| tr(view.i18n, view.lang, &w.name_key))
            .unwrap_or_else(|| view.world_id.to_owned());
        let info = format!(
            "{} · {} · {}% · {} ({world_label})",
            school_label(sp.school, view.lang),
            pip_cost_short(sp.pip_cost, view.lang),
            sp.base_accuracy,
            tr(view.i18n, view.lang, &offer.trainer_name_key)
        );
        halfblock::centered(
            bar.buffer,
            row(right_inner, y),
            &info,
            Style::new().fg(bar.palette.muted).bg(bar.palette.panel),
        );
        y += 1;
        let desc = spell_description(sp, view.i18n, view.lang);
        for line in halfblock::wrap_lines(&desc, usize::from(right_inner.width))
            .into_iter()
            .take(3)
        {
            if y >= right_inner.height.saturating_sub(4) {
                break;
            }
            halfblock::text(
                bar.buffer,
                row(right_inner, y),
                &line,
                Style::new().fg(bar.palette.text).bg(bar.palette.panel),
            );
            y += 1;
        }
        if let Some(note) = view.notice
            && y < right_inner.height.saturating_sub(3)
        {
            halfblock::centered(
                bar.buffer,
                row(right_inner, y),
                note,
                Style::new()
                    .fg(bar.palette.gold)
                    .bg(bar.palette.panel)
                    .add_modifier(Modifier::BOLD),
            );
        }
        let btn_h = if right_inner.height >= 14 { 3 } else { 1 };
        let btn_area = Rect::new(
            right_inner.x,
            right_inner.bottom().saturating_sub(btn_h),
            right_inner.width,
            btn_h,
        );
        let learned = wiz.learned_spells.contains(&sp.id);
        bar.row_equal(
            btn_area,
            &[
                Button {
                    target: Target::Command(Command::Confirm),
                    label: if learned {
                        pick(
                            view.lang,
                            "● 已习得",
                            "● 已習得",
                            "● Already Learned",
                            "● 習得済",
                        )
                    } else {
                        pick(
                            view.lang,
                            "▸ 学习此法术",
                            "▸ 學習此法術",
                            "▸ Learn Spell",
                            "▸ 呪文を学ぶ",
                        )
                    },
                    selected: true,
                    enabled: !learned,
                },
                Button {
                    target: Target::Command(Command::Back),
                    label: pick(
                        view.lang,
                        "[Esc] 返回关卡",
                        "[Esc] 返回關卡",
                        "[Esc] Back",
                        "[Esc] 戻る",
                    ),
                    selected: false,
                    enabled: true,
                },
            ],
        );
    }
}

pub struct TcShopView<'a> {
    pub world_name: &'a str,
    pub offers: &'a [SpellId],
    pub career: &'a CareerState,
    pub spells: &'a SpellCatalog,
    pub i18n: &'a I18nCatalog,
    pub lang: &'a str,
    pub sprites: &'a SpriteStore,
    pub selection: usize,
    pub notice: Option<&'a str>,
    pub focus: Target,
}

pub fn render_tc_shop(bar: &mut ButtonBar<'_>, area: Rect, view: TcShopView<'_>) {
    let header_row = row(area, 0);
    halfblock::fill(bar.buffer, header_row, bar.palette.panel);
    halfblock::centered(
        bar.buffer,
        header_row,
        &format!(
            "▸ {} · {}  │  {}: {} {} ◂",
            view.world_name,
            pick(
                view.lang,
                "世界宝藏卡商店",
                "世界寶藏卡商店",
                "TREASURE CARD SHOP",
                "宝カード商店"
            ),
            pick(view.lang, "持有金币", "持有金幣", "Gold", "所持ゴールド"),
            view.career.wizard.gold,
            pick(view.lang, "金币", "金幣", "G", "G")
        ),
        Style::new()
            .fg(bar.palette.gold)
            .bg(bar.palette.panel)
            .add_modifier(Modifier::BOLD),
    );

    let body = Rect::new(
        area.x + 1,
        area.y + 1,
        area.width.saturating_sub(2),
        area.height.saturating_sub(2),
    );
    let left_w = body.width / 2;
    let left_box = Rect::new(body.x, body.y, left_w, body.height);
    let right_box = Rect::new(
        body.x + left_w + 1,
        body.y,
        body.width.saturating_sub(left_w + 1),
        body.height,
    );

    let list_inner = halfblock::draw_titled_box(
        bar.buffer,
        left_box,
        pick(
            view.lang,
            "在售宝藏卡 (TC)",
            "在售寶藏卡 (TC)",
            "TREASURE CARDS FOR SALE",
            "販売中の宝カード",
        ),
        BorderStyle::Rounded,
        bar.palette.gold,
        bar.palette.gold,
        bar.palette.panel,
    );
    let vis = usize::from(list_inner.height);
    let offset = view.selection.saturating_sub(vis.saturating_sub(2));
    for (vi, (idx, &spell_id)) in view
        .offers
        .iter()
        .enumerate()
        .skip(offset)
        .take(vis)
        .enumerate()
    {
        let Some(sp) = view.spells.get(spell_id) else {
            continue;
        };
        let owned = view
            .career
            .wizard
            .tc_inventory
            .get(&spell_id)
            .copied()
            .unwrap_or(0);
        let price = tc_price(sp);
        let label = format!(
            "{}  {}  [{price}G]  ({}: {owned})",
            spell_name(sp, view.i18n, view.lang),
            pip_cost_short(sp.pip_cost, view.lang),
            pick(view.lang, "库存", "庫存", "Own", "所持")
        );
        bar.put_list_row(
            row(list_inner, u16::try_from(vi).unwrap_or(0)),
            Button {
                target: Target::Menu(idx),
                label: &label,
                selected: idx == view.selection || view.focus == Target::Menu(idx),
                enabled: true,
            },
        );
    }

    let preview_idx = match bar.hover {
        Some(Target::Menu(i)) if i < view.offers.len() => i,
        _ => view.selection.min(view.offers.len().saturating_sub(1)),
    };
    let right_inner = halfblock::draw_titled_box(
        bar.buffer,
        right_box,
        pick(
            view.lang,
            "宝藏卡预览",
            "寶藏卡預覽",
            "TC PREVIEW",
            "宝カード詳細",
        ),
        BorderStyle::Rounded,
        bar.palette.gold,
        bar.palette.accent,
        bar.palette.panel,
    );
    if let Some(&spell_id) = view.offers.get(preview_idx)
        && let Some(sp) = view.spells.get(spell_id)
    {
        let mut y = 0u16;
        let sz = if right_inner.width >= 34 && right_inner.height >= 26 {
            Some((32u16, 40u16))
        } else if right_inner.width >= 18 && right_inner.height >= 16 {
            Some((16u16, 20u16))
        } else {
            None
        };
        if let Some(sz) = sz
            && let Some(art) =
                view.sprites
                    .with_fallback(&format!("spells/{}.px", sp.sprite_slug), sp.school, sz)
        {
            let h = sz.1.div_ceil(2);
            halfblock::draw(
                bar.buffer,
                Rect::new(right_inner.x, right_inner.y, right_inner.width, h),
                art,
                bar.palette.panel,
            );
            y = h;
        }
        let price = tc_price(sp);
        let owned = view
            .career
            .wizard
            .tc_inventory
            .get(&spell_id)
            .copied()
            .unwrap_or(0);
        halfblock::centered(
            bar.buffer,
            row(right_inner, y),
            &spell_name(sp, view.i18n, view.lang),
            Style::new()
                .fg(bar.palette.gold)
                .bg(bar.palette.panel)
                .add_modifier(Modifier::BOLD),
        );
        y += 1;
        halfblock::centered(
            bar.buffer,
            row(right_inner, y),
            &format!(
                "{} · {} · {}% · {}: {price}G · {}: {owned}",
                school_label(sp.school, view.lang),
                pip_cost_short(sp.pip_cost, view.lang),
                sp.base_accuracy,
                pick(view.lang, "价格", "價格", "Price", "価格"),
                pick(view.lang, "库存", "庫存", "Owned", "所持")
            ),
            Style::new().fg(bar.palette.muted).bg(bar.palette.panel),
        );
        y += 1;
        let desc = spell_description(sp, view.i18n, view.lang);
        for line in halfblock::wrap_lines(&desc, usize::from(right_inner.width))
            .into_iter()
            .take(3)
        {
            if y >= right_inner.height.saturating_sub(4) {
                break;
            }
            halfblock::text(
                bar.buffer,
                row(right_inner, y),
                &line,
                Style::new().fg(bar.palette.text).bg(bar.palette.panel),
            );
            y += 1;
        }
        if let Some(note) = view.notice
            && y < right_inner.height.saturating_sub(3)
        {
            halfblock::centered(
                bar.buffer,
                row(right_inner, y),
                note,
                Style::new()
                    .fg(bar.palette.success)
                    .bg(bar.palette.panel)
                    .add_modifier(Modifier::BOLD),
            );
        }
        let btn_h = if right_inner.height >= 14 { 3 } else { 1 };
        let btn_area = Rect::new(
            right_inner.x,
            right_inner.bottom().saturating_sub(btn_h),
            right_inner.width,
            btn_h,
        );
        let can_buy = view.career.wizard.gold >= price;
        bar.row_equal(
            btn_area,
            &[
                Button {
                    target: Target::Command(Command::Confirm),
                    label: &format!(
                        "{} ({price}G)",
                        pick(
                            view.lang,
                            "▸ 购买 1 张",
                            "▸ 購買 1 張",
                            "▸ Buy 1 TC",
                            "▸ 1枚購入"
                        )
                    ),
                    selected: true,
                    enabled: can_buy,
                },
                Button {
                    target: Target::Command(Command::Back),
                    label: pick(
                        view.lang,
                        "[Esc] 返回关卡",
                        "[Esc] 返回關卡",
                        "[Esc] Back",
                        "[Esc] 戻る",
                    ),
                    selected: false,
                    enabled: true,
                },
            ],
        );
    }
}
