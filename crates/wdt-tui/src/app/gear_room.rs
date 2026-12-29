// SPDX-License-Identifier: GPL-3.0-only

use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
};
use wdt_model::{
    CareerState, DeckList, GearCatalog, GearPreset, I18nCatalog, SpellCatalog, SpellId,
};

use crate::{
    loc::{pick, pip_cost_short, school_label, spell_description, spell_name, tr},
    renderer::halfblock::{self, BorderStyle},
    sprites::SpriteStore,
    theme::school_color,
    widgets::{
        button_bar::{Button, ButtonBar},
        equal_slots,
        hitmap::{Command, Target},
        row,
    },
};

/// Ordered gear presets relevant to the wizard (own school first, then others by level).
pub fn ordered_gear<'a>(gear: &'a GearCatalog, career: &CareerState) -> Vec<&'a GearPreset> {
    let wiz_school = career.wizard.school;
    let mut list: Vec<&GearPreset> = gear
        .gear_presets
        .iter()
        .filter(|g| g.stats.max_hp > 0)
        .collect();
    list.sort_by_key(|g| {
        let same_school = u8::from(g.school != Some(wiz_school));
        let unlocked = u8::from(
            !(career.wizard.unlocked_gear_ids.contains(&g.id)
                || g.level <= career.wizard.level.max(1)),
        );
        (same_school, unlocked, g.level, g.id.as_str())
    });
    list
}

/// Ordered list of TC spell IDs owned in `career.wizard.tc_inventory` or slotted in `deck.sideboard_tc`.
pub fn owned_tc_list(career: &CareerState, deck: &DeckList) -> Vec<SpellId> {
    let mut ids: Vec<SpellId> = career
        .wizard
        .tc_inventory
        .iter()
        .filter(|(_, count)| **count > 0)
        .map(|(&id, _)| id)
        .collect();
    for &(id, cnt) in &deck.sideboard_tc {
        if cnt > 0 && !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids.sort();
    ids
}

pub struct GearRoomView<'a> {
    pub career: &'a CareerState,
    pub deck: &'a DeckList,
    pub gear: &'a GearCatalog,
    pub spells: &'a SpellCatalog,
    pub i18n: &'a I18nCatalog,
    pub lang: &'a str,
    pub sprites: &'a SpriteStore,
    pub sub_tab: usize, // 0 = Gear Sets, 1 = TC Sideboard
    pub selection: usize,
    pub notice: Option<&'a str>,
    pub focus: Target,
}

pub fn render(bar: &mut ButtonBar<'_>, area: Rect, view: GearRoomView<'_>) {
    let header_row = row(area, 0);
    halfblock::fill(bar.buffer, header_row, bar.palette.panel);
    halfblock::centered(
        bar.buffer,
        header_row,
        &format!(
            "▸ {}  │  Lv {} {} · {} {} ◂",
            pick(
                view.lang,
                "巫师装备库与宝藏卡备牌",
                "巫師裝備庫與寶藏卡備牌",
                "WIZARD GEAR & TC VAULT",
                "装備庫＆宝カード編成"
            ),
            view.career.wizard.level.max(1),
            school_label(view.career.wizard.school, view.lang),
            view.career.wizard.gold,
            pick(view.lang, "金币", "金幣", "Gold", "G")
        ),
        Style::new()
            .fg(bar.palette.gold)
            .bg(bar.palette.panel)
            .add_modifier(Modifier::BOLD),
    );

    // Sub-tabs: [装备套装] | [宝藏卡备牌装填]
    let tab_labels = [
        pick(
            view.lang,
            "[1] 装备套装对比与穿戴",
            "[1] 裝備套裝對比與穿戴",
            "[1] Gear Sets & Stat Diff",
            "[1] 装備セット比較・装着",
        ),
        pick(
            view.lang,
            "[2] 宝藏卡(TC)备牌装填",
            "[2] 寶藏卡(TC)備牌裝填",
            "[2] Treasure Card Sideboard",
            "[2] 宝カード(TC)編成",
        ),
    ];
    let tab_bar = Rect::new(area.x + 1, area.y + 1, area.width.saturating_sub(2), 1);
    for (i, rect) in equal_slots(tab_bar, 2).into_iter().enumerate() {
        bar.put(
            Rect::new(rect.x, rect.y, rect.width.saturating_sub(1).max(1), 1),
            Button {
                target: Target::Tab(i),
                label: tab_labels[i],
                selected: i == view.sub_tab % 2,
                enabled: true,
            },
        );
    }

    let body = Rect::new(
        area.x + 1,
        area.y + 2,
        area.width.saturating_sub(2),
        area.height.saturating_sub(3),
    );
    if body.is_empty() {
        return;
    }

    if view.sub_tab % 2 == 0 {
        render_gear_tab(bar, body, &view);
    } else {
        render_tc_tab(bar, body, &view);
    }

    halfblock::centered(
        bar.buffer,
        row(area, area.height.saturating_sub(1)),
        pick(
            view.lang,
            "上下选择 · Tab 切换装备/TC备牌 · Enter 穿戴或装入 · Esc 返回",
            "上下選擇 · Tab 切換裝備/TC備牌 · Enter 穿戴或裝入 · Esc 返回",
            "Up/Down: browse · Tab: Gear/TC · Enter: equip/slot · Esc: back",
            "上下選択 · Tab切替 · Enter装着 · Esc戻る",
        ),
        Style::new()
            .fg(bar.palette.muted)
            .bg(bar.palette.background),
    );
}

fn render_gear_tab(bar: &mut ButtonBar<'_>, body: Rect, view: &GearRoomView<'_>) {
    let presets = ordered_gear(view.gear, view.career);
    let left_w = body.width.saturating_mul(46) / 100;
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
        &format!(
            "{} ({})",
            pick(
                view.lang,
                "装备套装列表",
                "裝備套裝列表",
                "GEAR SETS",
                "装備一覧"
            ),
            presets.len()
        ),
        BorderStyle::Rounded,
        bar.palette.border,
        bar.palette.gold,
        bar.palette.panel,
    );
    let sel = view.selection.min(presets.len().saturating_sub(1));
    let vis = usize::from(list_inner.height);
    let offset = sel.saturating_sub(vis.saturating_sub(2));
    for (vi, (idx, preset)) in presets
        .iter()
        .enumerate()
        .skip(offset)
        .take(vis)
        .enumerate()
    {
        let equipped = view.career.wizard.equipped_gear_id == preset.id;
        let unlocked = view.career.wizard.unlocked_gear_ids.contains(&preset.id)
            || preset.level <= view.career.wizard.level.max(1);
        let tag = if equipped {
            pick(
                view.lang,
                "[● 已穿戴]",
                "[● 已穿戴]",
                "[● Equipped]",
                "[● 装備中]",
            )
        } else if unlocked {
            pick(
                view.lang,
                "[▸ 可穿戴]",
                "[▸ 可穿戴]",
                "[▸ Ready]",
                "[▸ 装備可]",
            )
        } else {
            pick(
                view.lang,
                "[× 未解锁]",
                "[× 未解鎖]",
                "[× Locked]",
                "[× 未解放]",
            )
        };
        let label = format!(
            "Lv{:02} {} {tag}",
            preset.level,
            tr(view.i18n, view.lang, &preset.name_key)
        );
        let list_focused = !matches!(view.focus, Target::Command(_));
        bar.put_list_row(
            row(list_inner, u16::try_from(vi).unwrap_or(0)),
            Button {
                target: Target::Menu(idx),
                label: &label,
                selected: list_focused && (idx == sel || view.focus == Target::Menu(idx)),
                enabled: true,
            },
        );
    }

    let preview_idx = match bar.hover {
        Some(Target::Menu(i)) if i < presets.len() => i,
        _ => sel,
    };
    let right_inner = halfblock::draw_titled_box(
        bar.buffer,
        right_box,
        pick(
            view.lang,
            "属性对比 (当前 vs 选中)",
            "屬性對比 (當前 vs 選中)",
            "STAT COMPARISON (CURRENT vs SELECTED)",
            "ステータス比較 (現在 vs 選択)",
        ),
        BorderStyle::Rounded,
        bar.palette.accent,
        bar.palette.gold,
        bar.palette.panel,
    );
    let Some(&chosen) = presets.get(preview_idx) else {
        return;
    };
    let current = view.gear.preset(&view.career.wizard.equipped_gear_id);
    let school = view.career.wizard.school;
    let cur_s = current.map(|g| &g.stats);
    let new_s = &chosen.stats;

    let mut y = 0u16;
    let chosen_name = tr(view.i18n, view.lang, &chosen.name_key);
    halfblock::centered(
        bar.buffer,
        row(right_inner, y),
        &format!("{chosen_name} (Lv {})", chosen.level),
        Style::new()
            .fg(school_color(chosen.school.unwrap_or(school)))
            .bg(bar.palette.panel)
            .add_modifier(Modifier::BOLD),
    );
    y += 1;

    if let Some(cur) = current
        && y < right_inner.height
    {
        halfblock::centered(
            bar.buffer,
            row(right_inner, y),
            &format!(
                "{}: {}",
                pick(view.lang, "当前穿戴", "當前穿戴", "Equipped", "現在装備"),
                tr(view.i18n, view.lang, &cur.name_key)
            ),
            Style::new().fg(bar.palette.muted).bg(bar.palette.panel),
        );
        y += 1;
    }

    if y < right_inner.height {
        halfblock::draw_hline(
            bar.buffer,
            right_inner,
            right_inner.y + y,
            '─',
            bar.palette.border,
            bar.palette.panel,
        );
        y += 1;
    }

    let cur_hp = cur_s.map_or(0, |s| i32::from(s.max_hp));
    let new_hp = i32::from(new_s.max_hp);
    let cur_pp = cur_s.map_or(0, |s| i32::from(s.power_pip_chance));
    let new_pp = i32::from(new_s.power_pip_chance);
    let cur_dmg = cur_s.map_or(0, |s| i32::from(*s.damage_pct.get(&school).unwrap_or(&0)));
    let new_dmg = i32::from(*new_s.damage_pct.get(&school).unwrap_or(&0));
    let cur_acc = cur_s.map_or(0, |s| {
        i32::from(*s.accuracy_bonus.get(&school).unwrap_or(&0))
    });
    let new_acc = i32::from(*new_s.accuracy_bonus.get(&school).unwrap_or(&0));
    let cur_res = cur_s.map_or(0, |s| {
        i32::from(
            s.resist_pct
                .get(&wdt_model::School::Universal)
                .copied()
                .unwrap_or(0),
        )
    });
    let new_res = i32::from(
        new_s
            .resist_pct
            .get(&wdt_model::School::Universal)
            .copied()
            .unwrap_or(0),
    );

    let stat_rows = [
        (
            pick(view.lang, "最大生命值", "最大生命值", "Max HP", "最大HP"),
            cur_hp,
            new_hp,
            "",
        ),
        (
            pick(view.lang, "金豆概率", "金豆機率", "Power Pip", "金豆率"),
            cur_pp,
            new_pp,
            "%",
        ),
        (
            pick(
                view.lang,
                "本系伤害加成",
                "本系傷害加成",
                "School Damage",
                "流派ダメージ",
            ),
            cur_dmg,
            new_dmg,
            "%",
        ),
        (
            pick(
                view.lang,
                "本系命中加成",
                "本系命中加成",
                "School Accuracy",
                "流派命中",
            ),
            cur_acc,
            new_acc,
            "%",
        ),
        (
            pick(
                view.lang,
                "通用抗性",
                "通用抗性",
                "Universal Resist",
                "汎用耐性",
            ),
            cur_res,
            new_res,
            "%",
        ),
    ];

    for (label, old_v, new_v, unit) in stat_rows {
        if y + 4 >= right_inner.height {
            break;
        }
        let delta = new_v - old_v;
        let (delta_str, fg) = if delta > 0 {
            (format!("(+{delta}{unit})"), bar.palette.success)
        } else if delta < 0 {
            (format!("({delta}{unit})"), bar.palette.danger)
        } else {
            ("(=)".to_owned(), bar.palette.muted)
        };
        let line = format!("  {label}:  {old_v}{unit}  →  {new_v}{unit}  {delta_str}");
        halfblock::text(
            bar.buffer,
            row(right_inner, y),
            &line,
            Style::new().fg(fg).bg(bar.palette.panel),
        );
        y += 1;
    }

    if y + 3 < right_inner.height {
        let pips_line = format!(
            "  {}: {}○ {}●",
            pick(
                view.lang,
                "开局魔豆",
                "開局魔豆",
                "Starting Pips",
                "初期魔豆"
            ),
            new_s.starting_white_pips,
            new_s.starting_power_pips
        );
        halfblock::text(
            bar.buffer,
            row(right_inner, y),
            &pips_line,
            Style::new().fg(bar.palette.gold).bg(bar.palette.panel),
        );
        y += 1;
    }

    if !chosen.item_cards.is_empty() && y + 3 < right_inner.height {
        let names: Vec<String> = chosen
            .item_cards
            .iter()
            .filter_map(|id| view.spells.get(*id))
            .map(|sp| spell_name(sp, view.i18n, view.lang))
            .collect();
        halfblock::text(
            bar.buffer,
            row(right_inner, y),
            &format!(
                "  {}: {}",
                pick(
                    view.lang,
                    "附带装备卡",
                    "附帶裝備卡",
                    "Item Cards",
                    "装備カード"
                ),
                names.join(" · ")
            ),
            Style::new().fg(bar.palette.item_blue).bg(bar.palette.panel),
        );
        y += 1;
    }

    if let Some(note) = view.notice
        && y + 2 < right_inner.height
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

    let equipped = view.career.wizard.equipped_gear_id == chosen.id;
    let unlocked = view.career.wizard.unlocked_gear_ids.contains(&chosen.id)
        || chosen.level <= view.career.wizard.level.max(1);
    let btn_h = if right_inner.height >= 14 { 3 } else { 1 };
    let btn_area = Rect::new(
        right_inner.x,
        right_inner.bottom().saturating_sub(btn_h),
        right_inner.width,
        btn_h,
    );
    bar.row_equal(
        btn_area,
        &[
            Button {
                target: Target::Command(Command::EquipGear),
                label: if equipped {
                    pick(
                        view.lang,
                        "● 当前已穿戴",
                        "● 當前已穿戴",
                        "● Equipped",
                        "● 装備中",
                    )
                } else if unlocked {
                    pick(
                        view.lang,
                        "▸ 穿戴此套装",
                        "▸ 穿戴此套裝",
                        "▸ Equip Gear Set",
                        "▸ この装備を着ける",
                    )
                } else {
                    pick(
                        view.lang,
                        "× 需升级或击败首领解锁",
                        "× 需升級或擊敗首領解鎖",
                        "× Locked (Level/Boss)",
                        "× 未解放",
                    )
                },
                selected: view.focus == Target::Command(Command::EquipGear)
                    && unlocked
                    && !equipped,
                enabled: unlocked && !equipped,
            },
            Button {
                target: Target::Command(Command::Back),
                label: pick(
                    view.lang,
                    "[Esc] 返回",
                    "[Esc] 返回",
                    "[Esc] Back",
                    "[Esc] 戻る",
                ),
                selected: view.focus == Target::Command(Command::Back),
                enabled: true,
            },
        ],
    );
}

fn render_tc_tab(bar: &mut ButtonBar<'_>, body: Rect, view: &GearRoomView<'_>) {
    let tc_ids = owned_tc_list(view.career, view.deck);
    let left_w = body.width.saturating_mul(48) / 100;
    let left_box = Rect::new(body.x, body.y, left_w, body.height);
    let right_box = Rect::new(
        body.x + left_w + 1,
        body.y,
        body.width.saturating_sub(left_w + 1),
        body.height,
    );

    let max_tc = view
        .gear
        .deck(&view.deck.deck_gear_id)
        .map_or(8, |d| d.max_tc);
    let used_tc: u8 = view
        .deck
        .sideboard_tc
        .iter()
        .map(|(_, c)| *c)
        .fold(0u8, u8::saturating_add);

    let list_inner = halfblock::draw_titled_box(
        bar.buffer,
        left_box,
        &format!(
            "{} ({used_tc}/{max_tc})",
            pick(
                view.lang,
                "持有宝藏卡与备牌",
                "持有寶藏卡與備牌",
                "OWNED TC SIDEBOARD",
                "所持宝カード編成"
            )
        ),
        BorderStyle::Rounded,
        bar.palette.gold,
        bar.palette.gold,
        bar.palette.panel,
    );

    if tc_ids.is_empty() {
        halfblock::centered(
            bar.buffer,
            row(list_inner, list_inner.height / 2),
            pick(
                view.lang,
                "暂无宝藏卡，前往世界TC商店购买或通关首领获取！",
                "暫無寶藏卡，前往世界TC商店購買或通關首領獲取！",
                "No Treasure Cards owned yet. Visit a world TC Shop!",
                "宝カード未所持です。各世界のTCショップで購入できます！",
            ),
            Style::new().fg(bar.palette.muted).bg(bar.palette.panel),
        );
        return;
    }

    let sel = view.selection.min(tc_ids.len().saturating_sub(1));
    let vis = usize::from(list_inner.height);
    let offset = sel.saturating_sub(vis.saturating_sub(2));
    for (vi, (idx, &sid)) in tc_ids.iter().enumerate().skip(offset).take(vis).enumerate() {
        let Some(sp) = view.spells.get(sid) else {
            continue;
        };
        let inv = view
            .career
            .wizard
            .tc_inventory
            .get(&sid)
            .copied()
            .unwrap_or(0);
        let in_deck = view
            .deck
            .sideboard_tc
            .iter()
            .find(|(id, _)| *id == sid)
            .map_or(0, |(_, c)| *c);
        let label = format!(
            "{}  ({}:{in_deck} / {}:{inv})",
            spell_name(sp, view.i18n, view.lang),
            pick(view.lang, "备牌", "備牌", "Deck", "編成"),
            pick(view.lang, "库存", "庫存", "Own", "所持")
        );
        let list_focused = !matches!(view.focus, Target::Command(_));
        bar.put_list_row(
            row(list_inner, u16::try_from(vi).unwrap_or(0)),
            Button {
                target: Target::Menu(idx),
                label: &label,
                selected: list_focused && (idx == sel || view.focus == Target::Menu(idx)),
                enabled: true,
            },
        );
    }

    let preview_idx = match bar.hover {
        Some(Target::Menu(i)) if i < tc_ids.len() => i,
        _ => sel,
    };
    let right_inner = halfblock::draw_titled_box(
        bar.buffer,
        right_box,
        pick(
            view.lang,
            "宝藏卡详情与装填",
            "寶藏卡詳情與裝填",
            "TREASURE CARD DETAILS",
            "宝カード詳細",
        ),
        BorderStyle::Rounded,
        bar.palette.gold,
        bar.palette.accent,
        bar.palette.panel,
    );
    if let Some(&sid) = tc_ids.get(preview_idx)
        && let Some(sp) = view.spells.get(sid)
    {
        let mut y = 0u16;
        if right_inner.height >= 16
            && let Some(art) = view.sprites.with_fallback(
                &format!("spells/{}.px", sp.sprite_slug),
                sp.school,
                (16, 20),
            )
        {
            halfblock::draw(
                bar.buffer,
                Rect::new(right_inner.x, right_inner.y, right_inner.width, 10),
                art,
                bar.palette.panel,
            );
            y = 10;
        }
        halfblock::centered(
            bar.buffer,
            row(right_inner, y),
            &format!(
                "{} · {}",
                spell_name(sp, view.i18n, view.lang),
                pip_cost_short(sp.pip_cost, view.lang)
            ),
            Style::new()
                .fg(bar.palette.gold)
                .bg(bar.palette.panel)
                .add_modifier(Modifier::BOLD),
        );
        y += 1;
        let desc = spell_description(sp, view.i18n, view.lang);
        for line in halfblock::wrap_lines(&desc, usize::from(right_inner.width))
            .into_iter()
            .take(3)
        {
            if y + 3 >= right_inner.height {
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
            && y + 2 < right_inner.height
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
        bar.row_equal(
            btn_area,
            &[
                Button {
                    target: Target::Command(Command::AddTcToDeck),
                    label: pick(
                        view.lang,
                        "[+] 装入备牌",
                        "[+] 裝入備牌",
                        "[+] Slot TC",
                        "[+] 編成へ",
                    ),
                    selected: view.focus == Target::Command(Command::AddTcToDeck)
                        && used_tc < max_tc,
                    enabled: used_tc < max_tc,
                },
                Button {
                    target: Target::Command(Command::RemoveTcFromDeck),
                    label: pick(
                        view.lang,
                        "[-] 卸下备牌",
                        "[-] 卸下備牌",
                        "[-] Remove TC",
                        "[-] 外す",
                    ),
                    selected: view.focus == Target::Command(Command::RemoveTcFromDeck),
                    enabled: true,
                },
                Button {
                    target: Target::Command(Command::Back),
                    label: pick(
                        view.lang,
                        "[Esc] 返回",
                        "[Esc] 返回",
                        "[Esc] Back",
                        "[Esc] 戻る",
                    ),
                    selected: view.focus == Target::Command(Command::Back),
                    enabled: true,
                },
            ],
        );
    }
}
