// SPDX-License-Identifier: GPL-3.0-only

use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
};
use wdt_model::{
    DeckList, DeckValidator, GearCatalog, I18nCatalog, School, SpellCatalog, SpellDef,
    SpellSourceKind, WizardProfile,
};

use crate::{
    loc::{
        pick, pip_cost_short, school_label, school_short, source_label, spell_description,
        spell_name, target_label,
    },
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

pub const FILTER_COUNT: usize = 10;

pub fn filtered_indices(spells: &SpellCatalog, filter: usize) -> Vec<usize> {
    spells
        .spells
        .iter()
        .enumerate()
        .filter(|(_, sp)| match filter % FILTER_COUNT {
            0 => true,
            1 => sp.school == School::Fire && sp.source_kind == SpellSourceKind::Trained,
            2 => sp.school == School::Ice && sp.source_kind == SpellSourceKind::Trained,
            3 => sp.school == School::Storm && sp.source_kind == SpellSourceKind::Trained,
            4 => sp.school == School::Myth && sp.source_kind == SpellSourceKind::Trained,
            5 => sp.school == School::Life && sp.source_kind == SpellSourceKind::Trained,
            6 => sp.school == School::Death && sp.source_kind == SpellSourceKind::Trained,
            7 => sp.school == School::Balance && sp.source_kind == SpellSourceKind::Trained,
            8 => sp.source_kind == SpellSourceKind::TreasureCard,
            _ => matches!(
                sp.source_kind,
                SpellSourceKind::ItemCard | SpellSourceKind::PetCard
            ),
        })
        .map(|(i, _)| i)
        .collect()
}

pub fn label(spell: &SpellDef, catalog: &I18nCatalog, lang: &str) -> String {
    spell_name(spell, catalog, lang)
}

pub struct Book<'a> {
    pub spells: &'a SpellCatalog,
    pub words: &'a I18nCatalog,
    pub lang: &'a str,
    pub sprites: &'a SpriteStore,
    pub filter: usize,
    pub selection: usize,
    pub deck: &'a DeckList,
    pub gear: &'a GearCatalog,
    pub profile: &'a WizardProfile,
    pub notice: Option<&'a str>,
}

pub fn render(bar: &mut ButtonBar<'_>, area: Rect, book: Book<'_>) {
    // Top Filter Tabs
    let filter_labels = [
        pick(book.lang, "全部", "全部", "All", "全て"),
        school_short(School::Fire, book.lang),
        school_short(School::Ice, book.lang),
        school_short(School::Storm, book.lang),
        school_short(School::Myth, book.lang),
        school_short(School::Life, book.lang),
        school_short(School::Death, book.lang),
        school_short(School::Balance, book.lang),
        pick(book.lang, "宝藏卡", "寶藏卡", "TC", "宝TC"),
        pick(book.lang, "装备卡", "裝備卡", "Item", "装備"),
    ];
    let tab_bar = Rect::new(area.x + 1, area.y, area.width.saturating_sub(2), 1);
    for (i, rect) in equal_slots(tab_bar, FILTER_COUNT as u16)
        .into_iter()
        .enumerate()
    {
        bar.put(
            rect,
            Button {
                target: Target::Tab(i),
                label: filter_labels[i],
                selected: i == book.filter % FILTER_COUNT,
                enabled: true,
            },
        );
    }

    let body = Rect::new(
        area.x + 1,
        area.y + 1,
        area.width.saturating_sub(2),
        area.height.saturating_sub(2),
    );
    if body.is_empty() {
        return;
    }
    let left_w = body.width.saturating_mul(52) / 100;
    let left_box = Rect::new(body.x, body.y, left_w, body.height);
    let right_box = Rect::new(
        body.x + left_w + 1,
        body.y,
        body.width.saturating_sub(left_w + 1),
        body.height,
    );

    let indices = filtered_indices(book.spells, book.filter);
    let sel = book.selection.min(indices.len().saturating_sub(1));

    let list_inner = halfblock::draw_titled_box(
        bar.buffer,
        left_box,
        &format!(
            "{} ({})",
            pick(
                book.lang,
                "法术书与图鉴",
                "法術書與圖鑑",
                "SPELLBOOK & CODEX",
                "スペルブック"
            ),
            indices.len()
        ),
        BorderStyle::Rounded,
        bar.palette.border,
        bar.palette.gold,
        bar.palette.panel,
    );
    let count = usize::from(list_inner.height);
    let offset = sel.saturating_sub(count.saturating_sub(2));
    for (vis, (list_pos, &catalog_idx)) in indices
        .iter()
        .enumerate()
        .skip(offset)
        .take(count)
        .enumerate()
    {
        let spell = &book.spells.spells[catalog_idx];
        let copies = if spell.source_kind == SpellSourceKind::ItemCard {
            u8::from(!book.deck.disabled_item_cards.contains(&spell.id))
        } else {
            book.deck
                .main_cards
                .iter()
                .chain(&book.deck.sideboard_tc)
                .find(|(id, _)| *id == spell.id)
                .map_or(0, |(_, c)| *c)
        };
        let row_label = format!(
            "[{}×] [{}] {}  ({})",
            copies,
            school_short(spell.school, book.lang),
            label(spell, book.words, book.lang),
            pip_cost_short(spell.pip_cost, book.lang)
        );
        bar.put_list_row(
            row(list_inner, u16::try_from(vis).unwrap_or(0)),
            Button {
                target: Target::Menu(list_pos),
                label: &row_label,
                selected: list_pos == sel,
                enabled: true,
            },
        );
    }

    let preview_pos = match bar.hover {
        Some(Target::Menu(i)) if i < indices.len() => i,
        _ => sel,
    };
    let pane_inner = halfblock::draw_titled_box(
        bar.buffer,
        right_box,
        pick(
            book.lang,
            "卡面图鉴与构筑校验",
            "卡面圖鑑與構築校驗",
            "SPELL SHOWCASE & DECK",
            "カード詳細・デッキ検証",
        ),
        BorderStyle::Rounded,
        bar.palette.border,
        bar.palette.accent,
        bar.palette.panel,
    );
    if pane_inner.is_empty() {
        return;
    }

    if let Some(&catalog_idx) = indices.get(preview_pos)
        && let Some(spell) = book.spells.spells.get(catalog_idx)
    {
        let mut y = 0u16;
        let art_sz = if pane_inner.width >= 34 && pane_inner.height >= 30 {
            Some((32u16, 40u16))
        } else if pane_inner.width >= 18 && pane_inner.height >= 19 {
            Some((16u16, 20u16))
        } else {
            None
        };
        if let Some(sz) = art_sz
            && let Some(raster) = book.sprites.with_fallback(
                &format!("spells/{}.px", spell.sprite_slug),
                spell.school,
                sz,
            )
        {
            let h = sz.1.div_ceil(2);
            halfblock::draw(
                bar.buffer,
                Rect::new(pane_inner.x, pane_inner.y, pane_inner.width, h),
                raster,
                bar.palette.panel,
            );
            y = h;
        }
        halfblock::centered(
            bar.buffer,
            row(pane_inner, y),
            &label(spell, book.words, book.lang),
            Style::new()
                .fg(school_color(spell.school))
                .bg(bar.palette.panel)
                .add_modifier(Modifier::BOLD),
        );
        y += 1;
        halfblock::centered(
            bar.buffer,
            row(pane_inner, y),
            &format!(
                "{} · {} · {}% · {} · {}",
                school_label(spell.school, book.lang),
                pip_cost_short(spell.pip_cost, book.lang),
                spell.base_accuracy,
                source_label(spell.source_kind, book.lang),
                target_label(spell.target_kind, book.lang)
            ),
            Style::new().fg(bar.palette.muted).bg(bar.palette.panel),
        );
        y += 1;
        let desc = spell_description(spell, book.words, book.lang);
        for line in halfblock::wrap_lines(&desc, usize::from(pane_inner.width))
            .into_iter()
            .take(2)
        {
            if y >= pane_inner.height.saturating_sub(5) {
                break;
            }
            halfblock::text(
                bar.buffer,
                row(pane_inner, y),
                &line,
                Style::new().fg(bar.palette.text).bg(bar.palette.panel),
            );
            y += 1;
        }
        if y < pane_inner.height.saturating_sub(4) {
            halfblock::draw_hline(
                bar.buffer,
                pane_inner,
                pane_inner.y + y,
                '─',
                bar.palette.border,
                bar.palette.panel,
            );
            y += 1;
        }
        let main_count: usize = book
            .deck
            .main_cards
            .iter()
            .map(|(_, c)| usize::from(*c))
            .sum();
        let tc_count: usize = book
            .deck
            .sideboard_tc
            .iter()
            .map(|(_, c)| usize::from(*c))
            .sum();
        let max_cards = book
            .gear
            .deck(&book.deck.deck_gear_id)
            .map_or(20, |d| d.max_cards);
        let max_tc = book
            .gear
            .deck(&book.deck.deck_gear_id)
            .map_or(8, |d| d.max_tc);
        if y < pane_inner.height.saturating_sub(3) {
            halfblock::text(
                bar.buffer,
                row(pane_inner, y),
                &format!(
                    "Lv {} {} · {}: {main_count}/{max_cards} · {}: {tc_count}/{max_tc}",
                    book.profile.level.max(1),
                    school_label(book.profile.school, book.lang),
                    pick(book.lang, "主牌", "主牌", "Main", "主"),
                    pick(book.lang, "TC", "TC", "TC", "TC")
                ),
                Style::new().fg(bar.palette.text).bg(bar.palette.panel),
            );
            y += 1;
        }
        if y < pane_inner.height.saturating_sub(2) {
            let valid = DeckValidator::validate(book.deck, book.spells, book.gear, None);
            let (status_str, status_fg) = match valid {
                Ok(()) => (
                    pick(
                        book.lang,
                        "● 卡组合法，可直接出战",
                        "● 卡組合法，可直接出戰",
                        "● Deck valid & battle ready",
                        "● デッキ有効",
                    )
                    .to_owned(),
                    bar.palette.success,
                ),
                Err(errs) => (
                    format!(
                        "× {} ({})",
                        pick(
                            book.lang,
                            "卡组需调整",
                            "卡組需調整",
                            "Deck issues",
                            "デッキ調整要"
                        ),
                        errs.len()
                    ),
                    bar.palette.danger,
                ),
            };
            halfblock::text(
                bar.buffer,
                row(pane_inner, y),
                book.notice.unwrap_or(&status_str),
                Style::new().fg(status_fg).bg(bar.palette.panel),
            );
        }

        let btn_area = Rect::new(
            pane_inner.x,
            pane_inner.bottom().saturating_sub(1),
            pane_inner.width,
            1,
        );
        bar.row_equal(
            btn_area,
            &[
                Button {
                    target: Target::Command(Command::AddCard),
                    label: pick(book.lang, "[+] 加入", "[+] 加入", "[+] Add", "[+] 追加"),
                    selected: false,
                    enabled: true,
                },
                Button {
                    target: Target::Command(Command::RemoveCard),
                    label: pick(book.lang, "[-] 移出", "[-] 移出", "[-] Remove", "[-] 外す"),
                    selected: false,
                    enabled: true,
                },
                Button {
                    target: Target::Command(Command::AutoDeck),
                    label: pick(book.lang, "推荐卡组", "推薦卡組", "Auto Deck", "自動編成"),
                    selected: false,
                    enabled: true,
                },
                Button {
                    target: Target::Command(Command::SaveDeck),
                    label: pick(book.lang, "保存", "保存", "Save", "保存"),
                    selected: false,
                    enabled: true,
                },
            ],
        );
    }

    halfblock::centered(
        bar.buffer,
        row(area, area.height.saturating_sub(1)),
        pick(
            book.lang,
            "Tab 切换学派筛选 · Enter/左键加入或移出 · 滚轮翻页 · Esc 返回",
            "Tab 切換學派篩選 · Enter/左鍵加入或移出 · 滾輪翻頁 · Esc 返回",
            "Tab: filter school · Enter/Click: toggle card · Scroll: browse · Esc: back",
            "Tab流派切替 · Enter/クリックで編成 · スクロール · Esc戻る",
        ),
        Style::new()
            .fg(bar.palette.muted)
            .bg(bar.palette.background),
    );
}
