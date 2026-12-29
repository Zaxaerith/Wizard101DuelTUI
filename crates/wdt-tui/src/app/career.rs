// SPDX-License-Identifier: GPL-3.0-only

use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
};
use wdt_model::{
    CareerState, DeckList, EncounterDef, I18nCatalog, School, SpellCatalog, WorldCatalog,
};

use crate::{
    loc::{self, pick, school_label, tr},
    renderer::{
        halfblock::{self, BorderStyle},
        subpixel::{self, RenderQuality},
    },
    sprites::SpriteStore,
    theme::{rgb, school_color},
    widgets::{
        button_bar::{Button, ButtonBar},
        hitmap::{Command, Target},
        row,
    },
};

pub fn encounters<'a>(worlds: &'a WorldCatalog, world_id: &str) -> Vec<&'a EncounterDef> {
    let mut entries: Vec<_> = worlds
        .encounters
        .iter()
        .filter(|encounter| encounter.world_id == world_id)
        .collect();
    entries.sort_by_key(|encounter| encounter.order);
    entries
}

pub fn unlocked(
    worlds: &WorldCatalog,
    world_index: usize,
    encounters: &[&EncounterDef],
    index: usize,
    career: &CareerState,
) -> bool {
    let prior_worlds_cleared = worlds.worlds.iter().take(world_index).all(|world| {
        worlds
            .encounters
            .iter()
            .filter(|encounter| encounter.world_id == world.id)
            .all(|encounter| career.completed_encounters.contains(&encounter.id))
    });
    prior_worlds_cleared
        && (index == 0
            || encounters
                .get(index - 1)
                .is_some_and(|previous| career.completed_encounters.contains(&previous.id)))
}

pub struct CareerView<'a> {
    pub worlds: &'a WorldCatalog,
    pub world_index: usize,
    pub world_id: &'a str,
    pub world_name_key: &'a str,
    pub encounters: &'a [&'a EncounterDef],
    pub career: &'a CareerState,
    pub deck: &'a DeckList,
    pub spells: &'a SpellCatalog,
    pub i18n: &'a I18nCatalog,
    pub lang: &'a str,
    pub sprites: &'a SpriteStore,
    pub selection: usize,
    pub button_focus: Option<usize>,
    pub map_view: bool,
    pub quality: RenderQuality,
    pub focus: Target,
}

pub fn render(bar: &mut ButtonBar<'_>, area: Rect, view: CareerView<'_>) {
    let w_name = tr(view.i18n, view.lang, view.world_name_key);
    let completed = view
        .encounters
        .iter()
        .filter(|e| view.career.completed_encounters.contains(&e.id))
        .count();

    // Top Header
    let header_row = row(area, 0);
    halfblock::fill(bar.buffer, header_row, bar.palette.panel);
    halfblock::centered(
        bar.buffer,
        header_row,
        &format!(
            "▸ {w_name}  │  {}: {completed}/{}  │  Lv {} {} · {} {} · {} {} ◂",
            pick(view.lang, "关卡进度", "關卡進度", "Cleared", "制覇"),
            view.encounters.len(),
            view.career.wizard.level.max(1),
            school_label(view.career.wizard.school, view.lang),
            view.career.wizard.gold,
            pick(view.lang, "金币", "金幣", "Gold", "G"),
            view.career.wizard.training_points,
            pick(view.lang, "训练点", "訓練點", "TP", "TP")
        ),
        Style::new()
            .fg(bar.palette.accent)
            .bg(bar.palette.panel)
            .add_modifier(Modifier::BOLD),
    );

    let body = Rect::new(
        area.x + 1,
        area.y + 1,
        area.width.saturating_sub(2),
        area.height.saturating_sub(2),
    );
    if body.is_empty() {
        return;
    }
    let map_path = format!("maps/world_{}.px", view.world_id);
    let world_map_raster = view.sprites.get(&map_path).and_then(|sp| {
        sp.layer(240, 120)
            .or_else(|| sp.layer(160, 90))
            .or_else(|| sp.layer(96, 54))
    });
    let show_map =
        view.map_view && body.width >= 92 && body.height >= 22 && world_map_raster.is_some();

    let left_w = if show_map {
        body.width.saturating_mul(52) / 100
    } else {
        body.width.saturating_mul(44) / 100
    };
    let left_box = Rect::new(body.x, body.y, left_w, body.height);
    let right_box = Rect::new(
        body.x + left_w + 1,
        body.y,
        body.width.saturating_sub(left_w + 1),
        body.height,
    );

    // 1. Left Panel: Original World Zone Topology Map [M] OR Full Scrollable Encounter List
    if show_map && let Some(raster) = world_map_raster {
        let map_bg = rgb(0x0b0e20);
        let map_inner = halfblock::draw_titled_box(
            bar.buffer,
            left_box,
            &format!(
                "{w_name} · {} ({completed}/{})",
                pick(view.lang, "区域地图", "區域地圖", "ZONE MAP", "エリア地図"),
                view.encounters.len()
            ),
            BorderStyle::Rounded,
            bar.palette.sigil_outer,
            bar.palette.gold,
            map_bg,
        );
        draw_map_toggle_pill(bar, left_box, true, view.lang);

        let ticker_h: u16 = if map_inner.height >= 12 { 2 } else { 1 };
        let map_vp = Rect::new(
            map_inner.x,
            map_inner.y,
            map_inner.width,
            map_inner.height.saturating_sub(ticker_h),
        );
        let drawn =
            subpixel::draw_raster_fit(bar.buffer, map_vp, raster, [11, 14, 32], view.quality);
        let landmarks = world_landmarks(view.world_id, view.lang);
        let enc_len = view.encounters.len().max(1);
        let lm_len = landmarks.len().max(1);

        for (li, &(nx, ny, name)) in landmarks.iter().enumerate() {
            if drawn.is_empty() {
                break;
            }
            let start_idx = li * enc_len / lm_len;
            let end_idx = ((li + 1) * enc_len / lm_len)
                .max(start_idx + 1)
                .min(enc_len);
            let zone_selected = view.selection >= start_idx && view.selection < end_idx;
            let zone_all_done = (start_idx..end_idx).all(|idx| {
                view.encounters
                    .get(idx)
                    .is_some_and(|e| view.career.completed_encounters.contains(&e.id))
            });
            let zone_any_open = (start_idx..end_idx).any(|idx| {
                unlocked(
                    view.worlds,
                    view.world_index,
                    view.encounters,
                    idx,
                    view.career,
                )
            });
            let mark = if zone_all_done {
                "●"
            } else if zone_any_open {
                "▸"
            } else {
                "×"
            };
            let rep_idx = (start_idx..end_idx)
                .find(|&idx| {
                    unlocked(
                        view.worlds,
                        view.world_index,
                        view.encounters,
                        idx,
                        view.career,
                    ) && view
                        .encounters
                        .get(idx)
                        .is_some_and(|e| !view.career.completed_encounters.contains(&e.id))
                })
                .unwrap_or(start_idx);

            let label = format!("{mark} {name}");
            let pill_w = u16::try_from(unicode_width::UnicodeWidthStr::width(label.as_str()) + 2)
                .unwrap_or(14)
                .min(map_vp.width);
            let cx = drawn.x + (f32::from(drawn.width) * nx).round() as u16;
            let cy = drawn.y + (f32::from(drawn.height) * ny).round() as u16;
            let px = cx
                .saturating_sub(pill_w / 2)
                .max(map_vp.left())
                .min(map_vp.right().saturating_sub(pill_w));
            let py = cy.max(map_vp.top()).min(map_vp.bottom().saturating_sub(1));
            bar.put(
                Rect::new(px, py, pill_w, 1),
                Button {
                    target: Target::Menu(rep_idx),
                    label: &label,
                    selected: zone_selected && view.button_focus.is_none(),
                    enabled: true,
                },
            );
        }

        // Bottom active encounter strip so ↑/↓ cycles every individual encounter smoothly!
        let ticker_y = map_vp.bottom();
        if let Some(cur_enc) = view
            .encounters
            .get(view.selection.min(view.encounters.len().saturating_sub(1)))
        {
            let cur_open = unlocked(
                view.worlds,
                view.world_index,
                view.encounters,
                view.selection.min(view.encounters.len().saturating_sub(1)),
                view.career,
            );
            let cur_done = view.career.completed_encounters.contains(&cur_enc.id);
            let st = if cur_done {
                pick(view.lang, "● 已通关", "● 已通關", "● CLEARED", "● 制覇")
            } else if cur_open {
                pick(view.lang, "▸ 可挑战", "▸ 可挑戰", "▸ READY", "▸ 挑戦可")
            } else {
                pick(view.lang, "× 未解锁", "× 未解鎖", "× LOCKED", "× 未解放")
            };
            let line = format!(
                "◂ {:02}/{:02} {} ({}) [{}] ▸",
                cur_enc.order,
                view.encounters.len(),
                tr(view.i18n, view.lang, &cur_enc.name_key),
                if cur_enc.party_format.is_empty() {
                    "1v1"
                } else {
                    cur_enc.party_format.as_str()
                },
                st
            );
            let strip = Rect::new(map_inner.x, ticker_y, map_inner.width, ticker_h);
            halfblock::fill(bar.buffer, strip, bar.palette.panel);
            halfblock::centered(
                bar.buffer,
                row(strip, 0),
                &line,
                Style::new()
                    .fg(bar.palette.gold)
                    .bg(bar.palette.panel)
                    .add_modifier(Modifier::BOLD),
            );
            if ticker_h >= 2 {
                halfblock::centered(
                    bar.buffer,
                    row(strip, 1),
                    pick(
                        view.lang,
                        "↑/↓ 切换具体关卡 · 点击地标跳转区域 · [M] 切换完整列表",
                        "↑/↓ 切換具體關卡 · 點擊地標跳轉區域 · [M] 切換完整列表",
                        "Up/Down: step encounter · Click landmark · [M]: full list",
                        "↑/↓ 遭遇戦選択 · 地標クリック · [M] 一覧表示へ",
                    ),
                    Style::new().fg(bar.palette.muted).bg(bar.palette.panel),
                );
            }
        }
    } else {
        let list_inner = halfblock::draw_titled_box(
            bar.buffer,
            left_box,
            &format!(
                "{} ({completed}/{})",
                pick(
                    view.lang,
                    "主线关卡列表",
                    "主線關卡列表",
                    "ENCOUNTERS",
                    "遭遇戦一覧"
                ),
                view.encounters.len()
            ),
            BorderStyle::Rounded,
            bar.palette.border,
            bar.palette.gold,
            bar.palette.panel,
        );
        if world_map_raster.is_some() && body.width >= 92 && body.height >= 22 {
            draw_map_toggle_pill(bar, left_box, false, view.lang);
        }
        let visible_rows = usize::from(list_inner.height);
        let offset = view
            .selection
            .saturating_sub(visible_rows.saturating_sub(2));
        for (vis_idx, (index, encounter)) in view
            .encounters
            .iter()
            .enumerate()
            .skip(offset)
            .take(visible_rows)
            .enumerate()
        {
            let is_open = unlocked(
                view.worlds,
                view.world_index,
                view.encounters,
                index,
                view.career,
            );
            let is_done = view.career.completed_encounters.contains(&encounter.id);
            let status = if is_done {
                pick(
                    view.lang,
                    "[● 已通关]",
                    "[● 已通關]",
                    "[● CLEARED]",
                    "[● 制覇]",
                )
            } else if is_open {
                pick(
                    view.lang,
                    "[▸ 可挑战]",
                    "[▸ 可挑戰]",
                    "[▸ READY]",
                    "[▸ 挑戦可]",
                )
            } else {
                pick(
                    view.lang,
                    "[× 未解锁]",
                    "[× 未解鎖]",
                    "[× LOCKED]",
                    "[× 未解放]",
                )
            };
            let enc_name = tr(view.i18n, view.lang, &encounter.name_key);
            let fmt = if encounter.party_format.is_empty() {
                "1v1"
            } else {
                encounter.party_format.as_str()
            };
            let label = format!("{:02}. {enc_name} ({fmt}) {status}", encounter.order);
            bar.put_list_row(
                row(list_inner, u16::try_from(vis_idx).unwrap_or(0)),
                Button {
                    target: Target::Menu(index),
                    label: &label,
                    selected: (index == view.selection && view.button_focus.is_none())
                        || view.focus == Target::Menu(index),
                    enabled: true,
                },
            );
        }
    }

    // 2. Bordered Right 3-Section Encounter Dossier
    let preview_idx = match bar.hover {
        Some(Target::Menu(i)) if i < view.encounters.len() => i,
        _ => view.selection.min(view.encounters.len().saturating_sub(1)),
    };
    let Some(encounter) = view.encounters.get(preview_idx).copied() else {
        return;
    };
    let is_open = unlocked(
        view.worlds,
        view.world_index,
        view.encounters,
        preview_idx,
        view.career,
    );
    let is_done = view.career.completed_encounters.contains(&encounter.id);
    let enc_name = tr(view.i18n, view.lang, &encounter.name_key);
    let dossier_inner = halfblock::draw_titled_box(
        bar.buffer,
        right_box,
        &format!(
            "{} · {enc_name}",
            pick(
                view.lang,
                "首领情报",
                "首領情報",
                "BOSS DOSSIER",
                "ボス情報"
            )
        ),
        BorderStyle::Rounded,
        bar.palette.border,
        bar.palette.accent,
        bar.palette.panel,
    );
    if dossier_inner.is_empty() {
        return;
    }

    let btn_h: u16 = if dossier_inner.height >= 16 { 3 } else { 1 };
    let content_h = dossier_inner.height.saturating_sub(btn_h + 1);
    let content_area = Rect::new(
        dossier_inner.x,
        dossier_inner.y,
        dossier_inner.width,
        content_h,
    );

    // Section 1: Boss 32x40 (or 16x20) Halfblock Portrait + Core Stats
    let boss_school = encounter.boss_school.unwrap_or(School::Death);
    let art_size = if content_area.width >= 58 && content_area.height >= 21 {
        Some((32u16, 40u16))
    } else if content_area.width >= 38 && content_area.height >= 11 {
        Some((16u16, 20u16))
    } else {
        None
    };

    let info_rect = if let Some(sz) = art_size {
        let art_w = sz.0 + 2;
        let art_h = sz.1.div_ceil(2);
        let sprite_path = format!("characters/{}.px", encounter.id);
        if let Some(raster) = view.sprites.with_fallback(&sprite_path, boss_school, sz) {
            halfblock::draw(
                bar.buffer,
                Rect::new(
                    content_area.x,
                    content_area.y,
                    art_w,
                    art_h.min(content_area.height),
                ),
                raster,
                bar.palette.panel,
            );
        }
        Rect::new(
            content_area.x + art_w + 1,
            content_area.y,
            content_area.width.saturating_sub(art_w + 1),
            content_area.height,
        )
    } else {
        content_area
    };

    let mut y = 0u16;
    let text = Style::new().fg(bar.palette.text).bg(bar.palette.panel);
    let muted = Style::new().fg(bar.palette.muted).bg(bar.palette.panel);

    halfblock::text(
        bar.buffer,
        row(info_rect, y),
        &enc_name,
        Style::new()
            .fg(school_color(boss_school))
            .bg(bar.palette.panel)
            .add_modifier(Modifier::BOLD),
    );
    y += 1;

    let hp_str = encounter
        .enemies
        .first()
        .map(|e| e.hp)
        .or(encounter.boss_hp)
        .unwrap_or(150);
    let party_str = if encounter.party_format.is_empty() {
        "1v1"
    } else {
        encounter.party_format.as_str()
    };
    let rec_lv = encounter.recommended_level.max(1);
    let stat_lines = [
        format!(
            "{}: {}   |   HP: {}   |   {}",
            pick(view.lang, "学派", "學派", "School", "流派"),
            school_label(boss_school, view.lang),
            hp_str,
            party_str
        ),
        format!(
            "{}: Lv {}   |   {}: {} {}   |   {}",
            pick(view.lang, "推荐等级", "推薦等級", "Rec. Lv", "推奨Lv"),
            rec_lv,
            pick(view.lang, "敌方阵容", "敵方陣容", "Enemies", "敵編成"),
            encounter.enemies.len().max(1),
            pick(view.lang, "名", "名", "unit(s)", "体"),
            if is_done {
                pick(view.lang, "已通关", "已通關", "Cleared", "制覇済")
            } else if is_open {
                pick(view.lang, "可挑战", "可挑戰", "Unlocked", "挑戦可能")
            } else {
                pick(view.lang, "未解锁", "未解鎖", "Locked", "未解放")
            }
        ),
    ];
    for line in stat_lines {
        if y >= info_rect.height {
            break;
        }
        halfblock::text(bar.buffer, row(info_rect, y), &line, text);
        y += 1;
    }

    // List individual enemies if multiple
    if !encounter.enemies.is_empty() && y < info_rect.height {
        let roster: Vec<String> = encounter
            .enemies
            .iter()
            .take(4)
            .map(|e| {
                format!(
                    "{}({} {}HP)",
                    if e.name.is_empty() {
                        school_label(e.school, view.lang)
                    } else {
                        e.name.as_str()
                    },
                    loc::school_short(e.school, view.lang),
                    e.hp
                )
            })
            .collect();
        for wrapped in halfblock::wrap_lines(&roster.join(" · "), usize::from(info_rect.width))
            .into_iter()
            .take(2)
        {
            if y >= info_rect.height {
                break;
            }
            halfblock::text(bar.buffer, row(info_rect, y), &wrapped, muted);
            y += 1;
        }
    }

    if y < info_rect.height {
        halfblock::draw_hline(
            bar.buffer,
            info_rect,
            info_rect.y + y,
            '─',
            bar.palette.border,
            bar.palette.panel,
        );
        y += 1;
    }

    // Section 2: Summary + First-Clear Rewards + Deck Status
    if !encounter.summary_key.is_empty() && y < info_rect.height {
        let sum = tr(view.i18n, view.lang, &encounter.summary_key);
        for wrapped in halfblock::wrap_lines(&sum, usize::from(info_rect.width))
            .into_iter()
            .take(2)
        {
            if y >= info_rect.height {
                break;
            }
            halfblock::text(bar.buffer, row(info_rect, y), &wrapped, text);
            y += 1;
        }
    }

    let rw = &encounter.first_clear_rewards;
    if y < info_rect.height {
        let reward_line = format!(
            "{}: +{} XP  ·  +{} {}  ·  {} {}",
            pick(view.lang, "首通奖励", "首通獎勵", "First Clear", "初回報酬"),
            rw.xp.max(15),
            rw.gold.max(7),
            pick(view.lang, "金币", "金幣", "Gold", "G"),
            rw.spell_ids.len(),
            pick(view.lang, "张法术", "張法術", "spell(s)", "呪文")
        );
        halfblock::text(
            bar.buffer,
            row(info_rect, y),
            &reward_line,
            Style::new().fg(bar.palette.gold).bg(bar.palette.panel),
        );
        y += 1;
    }

    if !rw.spell_ids.is_empty() && y < info_rect.height {
        let names: Vec<String> = rw
            .spell_ids
            .iter()
            .filter_map(|id| view.spells.get(*id))
            .map(|sp| loc::spell_name(sp, view.i18n, view.lang))
            .collect();
        if !names.is_empty() {
            halfblock::text(
                bar.buffer,
                row(info_rect, y),
                &format!(
                    "  {}: {}",
                    pick(view.lang, "掉落法术", "掉落法術", "Drops", "ドロップ"),
                    names.join(" · ")
                ),
                Style::new().fg(bar.palette.item_blue).bg(bar.palette.panel),
            );
            y += 1;
        }
    }

    if y < info_rect.height {
        let main_n: usize = view
            .deck
            .main_cards
            .iter()
            .map(|(_, c)| usize::from(*c))
            .sum();
        let tc_n: usize = view
            .deck
            .sideboard_tc
            .iter()
            .map(|(_, c)| usize::from(*c))
            .sum();
        let owned_tc: u16 = view.career.wizard.tc_inventory.values().copied().sum();
        halfblock::text(
            bar.buffer,
            row(info_rect, y),
            &format!(
                "{}: {} {} · {} {} ({} {})",
                pick(view.lang, "当前卡组", "當前卡組", "Deck", "デッキ"),
                main_n,
                pick(view.lang, "主牌", "主牌", "main", "主"),
                tc_n,
                pick(view.lang, "备牌TC", "備牌TC", "TC", "TC"),
                owned_tc,
                pick(view.lang, "库存", "庫存", "owned", "所持")
            ),
            muted,
        );
    }

    // Section 3: Team-Up Companion Toggle (when encounter allows allies!) + Clean Action Strip
    let has_team_up = encounter.optional_ally_seats > 0;
    let max_allies = encounter.optional_ally_seats.min(3);
    let active_allies = view.career.wizard.companion_count.min(max_allies);
    let team_up_label = if active_allies == 0 {
        format!(
            "{}: {} (0/{max_allies})",
            pick(view.lang, "队友集结", "隊友集結", "Team-Up", "仲間集結"),
            pick(view.lang, "单挑", "單挑", "Solo", "ソロ")
        )
    } else {
        format!(
            "{}: +{active_allies} {} ({active_allies}/{max_allies})",
            pick(view.lang, "队友集结", "隊友集結", "Team-Up", "仲間集結"),
            pick(view.lang, "AI队友", "AI隊友", "AI Ally", "AI仲間")
        )
    };
    if has_team_up && dossier_inner.height >= btn_h + 4 {
        let tu_area = Rect::new(
            dossier_inner.x,
            dossier_inner.bottom().saturating_sub(btn_h + 2),
            dossier_inner.width,
            1,
        );
        bar.put(
            tu_area,
            Button {
                target: Target::Command(Command::ToggleTeamUp),
                label: &team_up_label,
                selected: view.button_focus == Some(5),
                enabled: true,
            },
        );
    }

    let btn_area = Rect::new(
        dossier_inner.x,
        dossier_inner.bottom().saturating_sub(btn_h),
        dossier_inner.width,
        btn_h,
    );
    bar.row_equal(
        btn_area,
        &[
            Button {
                target: Target::Command(Command::StartBattle),
                label: if is_open {
                    pick(view.lang, "▸ 迎战", "▸ 迎戰", "▸ Battle", "▸ 迎撃")
                } else {
                    pick(view.lang, "× 未解锁", "× 未解鎖", "× Locked", "× 未解放")
                },
                selected: view.button_focus == Some(0),
                enabled: is_open,
            },
            Button {
                target: Target::Command(Command::Trainer),
                label: pick(view.lang, "学派导师", "學派導師", "Trainers", "導師"),
                selected: view.button_focus == Some(1),
                enabled: true,
            },
            Button {
                target: Target::Command(Command::TcShop),
                label: pick(view.lang, "宝藏卡店", "寶藏卡店", "TC Shop", "宝カード"),
                selected: view.button_focus == Some(2),
                enabled: true,
            },
            Button {
                target: Target::Command(Command::Spellbook),
                label: pick(view.lang, "法术书", "法術書", "Deck", "デッキ"),
                selected: view.button_focus == Some(3),
                enabled: true,
            },
            Button {
                target: Target::Command(Command::GearRoom),
                label: pick(view.lang, "装备库", "裝備庫", "Gear", "装備庫"),
                selected: view.button_focus == Some(4),
                enabled: true,
            },
        ],
    );

    halfblock::centered(
        bar.buffer,
        row(area, area.height.saturating_sub(1)),
        pick(
            view.lang,
            "↑/↓ 选关 · PgUp/PgDn 翻页 · [M] 区域地图/列表 · ←/→/Tab 操作栏 · Enter 迎战 · Esc 返回",
            "↑/↓ 選關 · PgUp/PgDn 翻頁 · [M] 區域地圖/列表 · ←/→/Tab 操作欄 · Enter 迎戰 · Esc 返回",
            "Up/Down: encounter · PgUp/PgDn: page · [M] Map/List · Left/Right: actions · Enter: fight · Esc: back",
            "↑/↓ 選択 · PgUp/PgDn · [M] 地図/一覧 · ←/→ 操作 · Enter 出撃 · Esc 戻る",
        ),
        Style::new()
            .fg(bar.palette.muted)
            .bg(bar.palette.background),
    );
}

fn draw_map_toggle_pill(bar: &mut ButtonBar<'_>, box_area: Rect, in_map: bool, lang: &str) {
    let label = if in_map {
        pick(lang, " [M] 列表 ", " [M] 列表 ", " [M] List ", " [M] 一覧 ")
    } else {
        pick(lang, " [M] 地图 ", " [M] 地圖 ", " [M] Map ", " [M] 地図 ")
    };
    let w = u16::try_from(unicode_width::UnicodeWidthStr::width(label)).unwrap_or(10);
    if box_area.width <= w + 16 {
        return;
    }
    let px = box_area.right().saturating_sub(w + 2);
    let pill = Rect::new(px, box_area.y, w, 1);
    let target = Target::Command(Command::ToggleMapView);
    bar.hits.add(target, pill);
    let hovered = bar.hover == Some(target);
    let style = if hovered {
        Style::new()
            .fg(bar.palette.select_fg)
            .bg(bar.palette.select_bg)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::new()
            .fg(bar.palette.gold)
            .bg(bar.palette.panel)
            .add_modifier(Modifier::BOLD)
    };
    bar.buffer
        .set_stringn(px, box_area.y, label, usize::from(w), style);
}

/// Official Contract 11.1 normalized landmark coordinates `(nx, ny, localized_name)` for each Arc 1 world.
fn world_landmarks<'a>(world_id: &str, lang: &'a str) -> Vec<(f32, f32, &'a str)> {
    match world_id {
        "wizard_city" => vec![
            (
                0.50,
                0.44,
                pick(
                    lang,
                    "公共广场·乌鸦木",
                    "公共廣場·烏鴉木",
                    "The Commons",
                    "コモンズ",
                ),
            ),
            (
                0.20,
                0.30,
                pick(
                    lang,
                    "独角兽大道",
                    "獨角獸大道",
                    "Unicorn Way",
                    "ユニコーン通り",
                ),
            ),
            (
                0.22,
                0.74,
                pick(
                    lang,
                    "三叉戟大道",
                    "三叉戟大道",
                    "Triton Ave",
                    "トリトン通り",
                ),
            ),
            (
                0.78,
                0.28,
                pick(
                    lang,
                    "独眼巨人巷",
                    "獨眼巨人巷",
                    "Cyclops Lane",
                    "サイクロプス街",
                ),
            ),
            (
                0.80,
                0.72,
                pick(
                    lang,
                    "火猫巷",
                    "火貓巷",
                    "Firecat Alley",
                    "ファイアキャット街",
                ),
            ),
            (
                0.50,
                0.16,
                pick(lang, "幽灵洞窟", "幽靈洞窟", "Haunted Cave", "幽霊洞窟"),
            ),
        ],
        "krokotopia" => vec![
            (
                0.18,
                0.52,
                pick(lang, "绿洲", "綠洲", "The Oasis", "オアシス"),
            ),
            (
                0.46,
                0.28,
                pick(
                    lang,
                    "太阳金字塔",
                    "太陽金字塔",
                    "Pyramid of Sun",
                    "太陽ピラミッド",
                ),
            ),
            (
                0.56,
                0.56,
                pick(lang, "烈焰密室", "烈焰密室", "Chamber of Fire", "炎の玄室"),
            ),
            (
                0.78,
                0.32,
                pick(
                    lang,
                    "狮身鳄面像",
                    "獅身鱷面像",
                    "Krokosphinx",
                    "クロコスフィンクス",
                ),
            ),
            (
                0.82,
                0.74,
                pick(lang, "风暴之墓", "風暴之墓", "Tomb of Storms", "嵐の墓"),
            ),
        ],
        "marleybone" => vec![
            (
                0.18,
                0.58,
                pick(
                    lang,
                    "摄政广场",
                    "攝政廣場",
                    "Regent's Sq",
                    "リージェント広場",
                ),
            ),
            (
                0.36,
                0.28,
                pick(lang, "海德公园", "海德公園", "Hyde Park", "ハイドパーク"),
            ),
            (
                0.54,
                0.72,
                pick(
                    lang,
                    "切尔西庭院",
                    "切爾西庭院",
                    "Chelsea Court",
                    "チェルシー中庭",
                ),
            ),
            (
                0.68,
                0.34,
                pick(lang, "钢铁厂", "鋼鐵廠", "Ironworks", "製鉄所"),
            ),
            (
                0.78,
                0.68,
                pick(
                    lang,
                    "纽盖特监狱",
                    "紐蓋特監獄",
                    "Newgate Prison",
                    "ニューゲート監獄",
                ),
            ),
            (
                0.86,
                0.22,
                pick(lang, "大本钟", "大本鐘", "Big Ben", "ビッグベン"),
            ),
        ],
        "mooshu" => vec![
            (
                0.20,
                0.50,
                pick(lang, "翡翠皇宫", "翡翠皇宮", "Jade Palace", "翡翠宮殿"),
            ),
            (
                0.40,
                0.26,
                pick(lang, "羽室村", "羽室村", "Hametsu", "羽室村"),
            ),
            (
                0.46,
                0.74,
                pick(lang, "绯红田野", "緋紅田野", "Crimson Fields", "紅の野"),
            ),
            (
                0.68,
                0.30,
                pick(lang, "白泷神殿", "白瀧神殿", "Shirataki", "白滝神殿"),
            ),
            (
                0.72,
                0.72,
                pick(lang, "古墓地", "古墓地", "Burial Grounds", "古墓地"),
            ),
            (
                0.86,
                0.48,
                pick(lang, "生命之树", "生命之樹", "Tree of Life", "生命の樹"),
            ),
        ],
        "dragonspyre" => vec![
            (
                0.16,
                0.54,
                pick(lang, "雅典娜神庙", "雅典娜神廟", "Atheneum", "アテネウム"),
            ),
            (
                0.34,
                0.30,
                pick(lang, "征服广场", "征服廣場", "Conquests", "征服広場"),
            ),
            (
                0.48,
                0.66,
                pick(lang, "亡灵墓地", "亡靈墓地", "Necropolis", "ネクロポリス"),
            ),
            (
                0.62,
                0.28,
                pick(lang, "熔炉区", "熔爐區", "Crucible", "るつぼ"),
            ),
            (
                0.72,
                0.72,
                pick(lang, "幼龙孵化场", "幼龍孵化場", "Hatchery", "孵化場"),
            ),
            (
                0.86,
                0.38,
                pick(lang, "烈焰王冠", "烈焰王冠", "Crown of Fire", "炎の王冠"),
            ),
        ],
        _ => Vec::new(),
    }
}
