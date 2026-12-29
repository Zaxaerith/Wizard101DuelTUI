// SPDX-License-Identifier: GPL-3.0-only

use ratatui::{
    layout::Rect,
    style::{Color, Modifier, Style},
};
use wdt_ai::AiDifficulty;
use wdt_core::{SeatId, TeamSide};
use wdt_model::{CareerState, GearCatalog, I18nCatalog, School, SpellCatalog, WorldCatalog};

use super::battle::DuelConfig;
use crate::{
    loc::{
        backdrop_label, backdrop_landmark, difficulty_label, lang_label, lang_pill_label, pick,
        pip_cost_short, render_quality_label, school_label, speed_label, spell_compact_effect,
        spell_name, theme_label, tr,
    },
    presenter::Speed,
    renderer::{
        camera3d::{Camera3D, PAD_RING_RADIUS, Vec3},
        circle3d::{Circle3DScene, SceneCombatant, WorldBackdrop, render_circle3d},
        halfblock::{self, BorderStyle},
        subpixel::{RenderQuality, SubpixelCanvas},
    },
    sprites::SpriteStore,
    storage::Progress,
    theme::{Palette, SCHOOLS, ThemeId, school_color, school_name},
    widgets::{
        button_bar::{Button, ButtonBar},
        centered_rect,
        dossier::{self, LuxuryMenuRow, ShowcaseCard},
        equal_slots,
        hitmap::{Command, Target},
        row,
    },
};

pub const START: usize = 5;
pub const TITLE_MENU_COUNT: usize = 7;

/// Full 4-row solid-block `WIZARD 101` title logo (51 cols, strictly width-1 safe glyphs).
const LOGO_FULL: [&str; 4] = [
    "█   █ ███ █████ ▄███▄ ████▄ ████▄    ▄█  ▄███▄  ▄█ ",
    "█   █  █    ▄█▀ █▄▄▄█ █▄▄▄▀ █   █     █  █  ██   █ ",
    "█ █ █  █  ▄█▀   █   █ █ ▀█▄ █   █     █  ██  █   █ ",
    "▀█▀█▀ ███ █████ █   █ █   █ ████▀    ███ ▀███▀  ███",
];

/// Compact 3-row solid-block `WIZARD 101` logo for tighter heights (e.g. 80x24 / 60x18).
const LOGO_COMPACT: [&str; 3] = [
    "█   █ ███ █████ ▄███▄ ████▄ ████▄    ▄█  ▄███▄  ▄█ ",
    "█ █ █  █   ▄█▀  █▄▄▄█ █▄▄▀  █   █     █  █   █   █ ",
    "▀█▀█▀ ███ █████ █   █ █  ▀█ ████▀    ███ ▀███▀  ███",
];

/// Ultra-compact 2-row block logo if inner width < 51 columns.
const LOGO_MINI: [&str; 2] = [
    "█ █ █ ▄█▀ ▄█▄ █▄▀ █▄   ▄█ ▄█▄ ▄█",
    "▀█▀█▀ █▄▄ █ █ █▀▄ █▄▀  ▄█ ▀█▀ ▄█",
];

const CREST_TOP: &str = "▄   ▄█▄   ▄";
const CREST_BOT: &str = "▀███▄█▄███▀";

pub struct TitleView<'a> {
    pub sprites: &'a SpriteStore,
    pub career: &'a CareerState,
    pub spells: &'a SpellCatalog,
    pub gear: &'a GearCatalog,
    pub worlds: &'a WorldCatalog,
    pub progress: &'a Progress,
    pub i18n: &'a I18nCatalog,
    pub replay_count: usize,
    pub camera: &'a Camera3D,
    pub quality: RenderQuality,
    pub focus: Target,
    pub lang: &'a str,
    pub theme: ThemeId,
}

pub struct SettingsView<'a> {
    pub sprites: &'a SpriteStore,
    pub lang: &'a str,
    pub theme: ThemeId,
    pub speed: Speed,
    pub quality: RenderQuality,
    pub wizard_school: School,
    pub focus: Target,
}

/// QBT-grade Royal Arcane Title Screen: unified double-gold stage, vertical-gradient giant block
/// `WIZARD 101` logo, borderless magazine menu on left, focus-reactive 3D Duel Circle / museum
/// Showcase Card / live 8-color theme swatch preview on right.
pub fn title(bar: &mut ButtonBar<'_>, area: Rect, view: TitleView<'_>) {
    if area.is_empty() {
        return;
    }

    let body = Rect::new(area.x, area.y, area.width, area.height.saturating_sub(1));
    let stage = if body.width >= 100 && body.height >= 26 {
        centered_rect(body, body.width.min(124), body.height.min(44))
    } else {
        body
    };
    let lang_pill = lang_pill_label(view.lang);
    let inner = dossier::draw_royal_stage_frame(
        bar.buffer,
        bar.hits,
        stage,
        "WIZARD101 DUEL TUI",
        Some((
            Target::Command(Command::CycleLang),
            lang_pill,
            bar.hover == Some(Target::Command(Command::CycleLang)),
        )),
        bar.palette,
    );
    if inner.is_empty() {
        return;
    }

    // 1. Top Hero Banner: Pixel Arcane Crest + Vertical-Gradient Giant Block Logo + Subtitle + Hairline
    let grad = view.theme.logo_gradient();
    let mut y = inner.y;

    if inner.height >= 31 && inner.width >= 54 {
        y += 1;
        halfblock::centered(
            bar.buffer,
            Rect::new(inner.x, y, inner.width, 1),
            CREST_TOP,
            Style::new()
                .fg(grad[0])
                .bg(bar.palette.panel)
                .add_modifier(Modifier::BOLD),
        );
        y += 1;
        halfblock::centered(
            bar.buffer,
            Rect::new(inner.x, y, inner.width, 1),
            CREST_BOT,
            Style::new()
                .fg(grad[2])
                .bg(bar.palette.panel)
                .add_modifier(Modifier::BOLD),
        );
        y += 1;
    }

    if inner.height >= 20 && inner.width >= 52 {
        for (idx, line) in LOGO_FULL.iter().enumerate() {
            if y >= inner.bottom() {
                break;
            }
            halfblock::centered(
                bar.buffer,
                Rect::new(inner.x, y, inner.width, 1),
                line,
                Style::new()
                    .fg(grad[idx])
                    .bg(bar.palette.panel)
                    .add_modifier(Modifier::BOLD),
            );
            y += 1;
        }
    } else if inner.width >= 52 && inner.height >= 14 {
        for (idx, line) in LOGO_COMPACT.iter().enumerate() {
            if y >= inner.bottom() {
                break;
            }
            halfblock::centered(
                bar.buffer,
                Rect::new(inner.x, y, inner.width, 1),
                line,
                Style::new()
                    .fg(grad[idx.min(3)])
                    .bg(bar.palette.panel)
                    .add_modifier(Modifier::BOLD),
            );
            y += 1;
        }
    } else if inner.height >= 10 {
        for (idx, line) in LOGO_MINI.iter().enumerate() {
            if y >= inner.bottom() {
                break;
            }
            halfblock::centered(
                bar.buffer,
                Rect::new(inner.x, y, inner.width, 1),
                line,
                Style::new()
                    .fg(grad[idx * 2])
                    .bg(bar.palette.panel)
                    .add_modifier(Modifier::BOLD),
            );
            y += 1;
        }
    }

    if y + 8 < inner.bottom() {
        let subtitle = pick(
            view.lang,
            "━━━━  沃尔学院 · 第一幕经典决斗圈 (Lv 1-50)  ━━━━",
            "━━━━  沃爾學院 · 第一幕經典決鬥圈 (Lv 1-50)  ━━━━",
            "━━━━  RAVENWOOD · CLASSIC ARC 1 DUEL CIRCLE (Lv 1-50)  ━━━━",
            "━━━━  レイヴンウッド · 第一幕クラシック決闘サークル (Lv 1-50)  ━━━━",
        );
        halfblock::centered(
            bar.buffer,
            Rect::new(inner.x, y, inner.width, 1),
            subtitle,
            Style::new()
                .fg(bar.palette.accent)
                .bg(bar.palette.panel)
                .add_modifier(Modifier::BOLD),
        );
        y += 1;
    }

    if y + 8 < inner.bottom() {
        let rule_rect = Rect::new(inner.x + 2, y, inner.width.saturating_sub(4), 1);
        halfblock::draw_hline(
            bar.buffer,
            rule_rect,
            y,
            '─',
            bar.palette.border_subtle,
            bar.palette.panel,
        );
        let cx = rule_rect.x + rule_rect.width / 2;
        halfblock::set_cell(bar.buffer, cx, y, '●', bar.palette.gold, bar.palette.panel);
        y += 1;
    }

    let lower = Rect::new(inner.x, y, inner.width, inner.bottom().saturating_sub(y));
    if lower.is_empty() {
        draw_title_footer(bar, area, &view);
        return;
    }

    // 2. Golden-Ratio Lower Stage (52% Borderless Magazine Menu | Hairline | 48% Live Showcase)
    let split = lower.width >= 88 && lower.height >= 14;
    let left = if split {
        Rect::new(
            lower.x + 1,
            lower.y,
            lower.width.saturating_mul(52) / 100 - 1,
            lower.height,
        )
    } else {
        Rect::new(
            lower.x + 1,
            lower.y,
            lower.width.saturating_sub(2),
            lower.height,
        )
    };

    let wiz = &view.career.wizard;
    let created = wiz.created || !view.career.completed_encounters.is_empty();
    let total_enc = view.worlds.encounters.len().max(1);
    let cleared_enc = view.career.completed_encounters.len();
    let current_world_name =
        current_active_world_name(view.worlds, view.career, view.i18n, view.lang);

    let play_title = if created {
        pick(
            view.lang,
            "继续旅程",
            "繼續旅程",
            "Continue Journey",
            "冒険を続ける",
        )
    } else {
        pick(
            view.lang,
            "开始游玩",
            "開始遊玩",
            "Start Playing",
            "ゲーム開始",
        )
    };
    let play_badge = format!("{current_world_name} {cleared_enc}/{total_enc}");
    let wiz_badge = format!(
        "Lv.{} {}",
        wiz.level.max(1),
        school_label(wiz.school, view.lang)
    );
    let spell_badge = format!(
        "{} {}",
        view.spells.spells.len(),
        pick(view.lang, "法术", "法術", "Spells", "呪文")
    );
    let gear_badge = format!(
        "{} {}",
        view.gear.gear_presets.len(),
        pick(view.lang, "套装", "套裝", "Sets", "装備")
    );
    let rec_badge = format!(
        "{}{} {}{}",
        view.progress.wins,
        pick(view.lang, "胜", "勝", "W", "勝"),
        view.progress.losses,
        pick(view.lang, "负", "負", "L", "敗")
    );
    let theme_badge = theme_label(view.theme, view.lang).to_owned();
    let exit_badge = pick(view.lang, "安全存档", "安全存檔", "Safe Save", "自動保存").to_owned();

    let items: [(&str, &str, Option<Color>, &str); TITLE_MENU_COUNT] = [
        (
            play_title,
            &play_badge,
            Some(bar.palette.gold),
            pick(
                view.lang,
                "第一幕五大世界螺旋生涯 · 自由 1v1-4v4 · 残局与复盘",
                "第一幕五大世界螺旋生涯 · 自由 1v1-4v4 · 殘局與復盤",
                "Arc 1 Spiral Campaign · Free Duel 1v1-4v4 · Puzzles & Coach",
                "第一幕キャリア · フリー決闘1v1-4v4 · パズル＆AI分析",
            ),
        ),
        (
            pick(
                view.lang,
                "创建新巫师",
                "創建新巫師",
                "Create New Wizard",
                "新規魔術師作成",
            ),
            &wiz_badge,
            Some(school_color(wiz.school)),
            pick(
                view.lang,
                "在七大学派中重塑你的巫师形象与初始构筑",
                "在七大學派中重塑你的巫師形象與初始構築",
                "Choose from the Seven Schools of Magic and forge a starter deck",
                "七学派から流派を選び新たな魔術師を作成",
            ),
        ),
        (
            pick(
                view.lang,
                "法术书与卡组构筑",
                "法術書與卡組構築",
                "Spellbook & Deck Builder",
                "スペルブック・デッキ",
            ),
            &spell_badge,
            Some(bar.palette.accent),
            pick(
                view.lang,
                "浏览经典第一幕法术图鉴、7 张极简压牌与宝藏卡",
                "瀏覽經典第一幕法術圖鑑、7 張極簡壓牌與寶藏卡",
                "Inspect Arc 1 spells, trim lean 7-card decks & TC sideboard",
                "第一幕の呪文図鑑とデッキ編成を確認",
            ),
        ),
        (
            pick(
                view.lang,
                "装备库与宝藏卡库",
                "裝備庫與寶藏卡庫",
                "Gear Vault & TC Sideboard",
                "装備庫・宝カード庫",
            ),
            &gear_badge,
            Some(bar.palette.item_blue),
            pick(
                view.lang,
                "切换头盔长袍法杖属性加成与随身宝藏卡备牌",
                "切換頭盔長袍法杖屬性加成與隨身寶藏卡備牌",
                "Compare gear sets, power pip % & load bought Treasure Cards",
                "装備セットの比較装着と宝カード(TC)編成",
            ),
        ),
        (
            pick(
                view.lang,
                "荣誉战绩与复盘档案",
                "榮譽戰績與復盤檔案",
                "Records & Replay Archive",
                "戦績・リプレイ記録",
            ),
            &rec_badge,
            Some(bar.palette.success),
            pick(
                view.lang,
                "检视生涯胜率、AI 教练复盘与失误诊断",
                "檢視生涯勝率、AI 教練復盤與失誤診斷",
                "Review match history, Arc 1 milestones & AI Coach evaluations",
                "勝敗記録とAIコーチによる復習分析を確認",
            ),
        ),
        (
            pick(
                view.lang,
                "系统设置",
                "系統設置",
                "Settings",
                "システム設定",
            ),
            &theme_badge,
            Some(bar.palette.sigil_inner),
            pick(
                view.lang,
                "7 套螺旋世界主题 · 四语切换 · 2×2 超清画质 · 演出速度",
                "7 套螺旋世界主題 · 四語切換 · 2×2 超清畫質 · 演出速度",
                "7 Spiral themes · 4 languages · 2x2 Quadrant HD · Speed",
                "7種のテーマ · 4言語 · 2x2高画質 · 演出速度",
            ),
        ),
        (
            pick(view.lang, "退出游戏", "退出遊戲", "Exit Game", "ゲーム終了"),
            &exit_badge,
            Some(bar.palette.muted),
            pick(
                view.lang,
                "所有进度与卡组均已原子落盘，随时安全离开",
                "所有進度與卡組均已原子落盤，隨時安全離開",
                "All career saves & decks are safely persisted on disk",
                "セーブデータは自動保存済みです",
            ),
        ),
    ];

    let row_stride: u16 = if left.height >= 16 { 2 } else { 1 };
    let top_pad: u16 = if left.height >= 17 { 1 } else { 0 };
    let mut cur_y = left.y + top_pad;
    for (i, &(title_txt, badge_txt, badge_col, sub_txt)) in items.iter().enumerate() {
        let target = Target::Menu(i);
        let selected = view.focus == target;
        let item_h = if row_stride == 2 || (selected && left.height >= 9) {
            2
        } else {
            1
        };
        if cur_y >= left.bottom() {
            break;
        }
        let clipped_h = item_h.min(left.bottom().saturating_sub(cur_y));
        dossier::draw_luxury_menu_row(
            bar,
            Rect::new(left.x, cur_y, left.width, clipped_h),
            LuxuryMenuRow {
                target,
                title: title_txt,
                right_badge: badge_txt,
                badge_color: badge_col,
                subtitle: sub_txt,
                selected,
                enabled: true,
            },
        );
        cur_y += clipped_h;
    }

    // 3. Right Column: Focus-Reactive Museum Showcase / Live 3D Duel Circle Preview
    if split {
        let divider_x = left.right() + 1;
        dossier::draw_vertical_hairline(
            bar.buffer,
            Rect::new(divider_x, lower.y, 1, lower.height),
            bar.palette,
        );
        let right = Rect::new(
            divider_x + 2,
            lower.y + u16::from(lower.height >= 17),
            lower.right().saturating_sub(divider_x + 3),
            lower
                .height
                .saturating_sub(if lower.height >= 17 { 2 } else { 1 }),
        );
        let focus_idx = match view.focus {
            Target::Menu(i) => i,
            _ => 0,
        };
        render_title_showcase(bar, right, &view, focus_idx);
    }

    draw_title_footer(bar, area, &view);
}

fn render_title_showcase(
    bar: &mut ButtonBar<'_>,
    area: Rect,
    view: &TitleView<'_>,
    focus_idx: usize,
) {
    if area.width < 22 || area.height < 12 {
        return;
    }
    let wiz = &view.career.wizard;
    let p_slug = school_name(wiz.school).to_ascii_lowercase();

    match focus_idx {
        0 => {
            // Focus 0 (Play/Continue): Live Rotating 3D Duel Circle Showcase inside double-gold frame!
            let inner = halfblock::draw_titled_box(
                bar.buffer,
                area,
                pick(
                    view.lang,
                    "实时 3D 决斗圈 · 乌鸦木预览",
                    "即時 3D 決鬥圈 · 烏鴉木預覽",
                    "LIVE 3D DUEL CIRCLE PREVIEW",
                    "リアルタイム 3D 決闘サークル",
                ),
                BorderStyle::Double,
                bar.palette.gold,
                bar.palette.gold,
                bar.palette.panel,
            );
            if inner.width >= 18 && inner.height >= 8 {
                let vp = Rect::new(
                    inner.x,
                    inner.y,
                    inner.width,
                    inner.height.saturating_sub(2),
                );
                let ambrose = view.sprites.with_fallback(
                    "characters/headmaster_ambrose.px",
                    School::Balance,
                    (32, 40),
                );
                let malistaire = view.sprites.with_fallback(
                    "characters/malistaire_the_undying.px",
                    School::Death,
                    (32, 40),
                );
                let eff_quality = if vp.width < 40 || vp.height < 10 {
                    RenderQuality::Halfblock
                } else {
                    view.quality
                };
                let mut canvas = SubpixelCanvas::new(vp, eff_quality);
                let scene = Circle3DScene {
                    backdrop: WorldBackdrop::from_theme(view.theme),
                    camera: view.camera,
                    global_color: Some([128, 102, 206]),
                    combatants: vec![
                        SceneCombatant {
                            seat: SeatId {
                                team: TeamSide::Player,
                                slot: 0,
                            },
                            school: School::Balance,
                            world_pos: Vec3::new(0.0, 0.0, PAD_RING_RADIUS),
                            alive: true,
                            active: true,
                            aimed: false,
                            legal_highlight: None,
                            hit_flash: 0.0,
                            cast_glow: 0.45,
                            orbit_colors: vec![[246, 204, 86], [130, 214, 248]],
                            raster: ambrose,
                        },
                        SceneCombatant {
                            seat: SeatId {
                                team: TeamSide::Enemy,
                                slot: 0,
                            },
                            school: School::Death,
                            world_pos: Vec3::new(0.0, 0.0, -PAD_RING_RADIUS),
                            alive: true,
                            active: false,
                            aimed: false,
                            legal_highlight: None,
                            hit_flash: 0.0,
                            cast_glow: 0.55,
                            orbit_colors: vec![[198, 140, 224], [240, 92, 84]],
                            raster: malistaire,
                        },
                    ],
                    aim_arc: None,
                    aoe_wave_color: None,
                    vfx: None,
                    time: view.camera.time_acc,
                };
                let _ = render_circle3d(&mut canvas, vp, bar.buffer, &scene);

                let cap_y = inner.bottom().saturating_sub(2);
                halfblock::centered(
                    bar.buffer,
                    Rect::new(inner.x, cap_y, inner.width, 1),
                    pick(
                        view.lang,
                        "安布罗斯校长 vs 不死马利斯泰尔",
                        "安布羅斯校長 vs 不死馬利斯泰爾",
                        "Headmaster Ambrose vs Malistaire",
                        "アンブローズ校長 vs 不死マリステア",
                    ),
                    Style::new()
                        .fg(bar.palette.gold)
                        .bg(bar.palette.panel)
                        .add_modifier(Modifier::BOLD),
                );
                halfblock::centered(
                    bar.buffer,
                    Rect::new(inner.x, cap_y + 1, inner.width, 1),
                    &format!(
                        "{} · {}",
                        render_quality_label(view.quality, view.lang),
                        pick(
                            view.lang,
                            "[Q/E] 旋转视角",
                            "[Q/E] 旋轉視角",
                            "[Q/E] Orbit Camera",
                            "[Q/E] カメラ回転"
                        )
                    ),
                    Style::new().fg(bar.palette.muted).bg(bar.palette.panel),
                );
            }
        }
        1 => {
            // Focus 1 (Create New Wizard): Wizard Portrait + 7 School Swatches
            let art = view.sprites.with_fallback(
                &format!("characters/wizard_{p_slug}.px"),
                wiz.school,
                (32, 40),
            );
            let school_swatches: Vec<Color> = SCHOOLS.iter().map(|&s| school_color(s)).collect();
            let display_name = if wiz.name == "Young Wizard" && crate::loc::is_cjk(view.lang) {
                pick(
                    view.lang,
                    "年轻巫师",
                    "年輕巫師",
                    "Young Wizard",
                    "若き魔術師",
                )
            } else {
                wiz.name.as_str()
            };
            let title_str = format!("{} · Lv.{}", display_name, wiz.level.max(1));
            let card_rect = centered_rect(area, area.width.min(44), area.height.min(22));
            dossier::draw_showcase_card(
                bar.buffer,
                card_rect,
                ShowcaseCard {
                    top_left: "● 7 SCHOOLS",
                    top_left_color: bar.palette.gold,
                    top_center: "ARC I",
                    top_right: school_label(wiz.school, view.lang),
                    top_right_color: school_color(wiz.school),
                    raster: art,
                    title: &title_str,
                    title_color: school_color(wiz.school),
                    caption: school_tagline(wiz.school, view.lang),
                    swatches: Some(&school_swatches),
                },
                bar.palette,
            );
        }
        2 => {
            // Focus 2 (Spellbook): Signature Lv 48 School Spell Card
            let slug = signature_spell_slug(wiz.school);
            let spell = view
                .spells
                .spells
                .iter()
                .find(|s| s.slug == slug)
                .or_else(|| view.spells.spells.first());
            let art = view
                .sprites
                .with_fallback(&format!("spells/{slug}.px"), wiz.school, (32, 40))
                .or_else(|| {
                    view.sprites
                        .with_fallback(&format!("spells/{slug}.px"), wiz.school, (16, 20))
                });
            let (pip_txt, name_txt, eff_txt) = if let Some(sp) = spell {
                (
                    format!("● {}", pip_cost_short(sp.pip_cost, view.lang)),
                    spell_name(sp, view.i18n, view.lang),
                    format!(
                        "{} · {}%",
                        spell_compact_effect(sp, view.lang),
                        sp.base_accuracy
                    ),
                )
            } else {
                (
                    "● 7P".to_owned(),
                    school_label(wiz.school, view.lang).to_owned(),
                    String::new(),
                )
            };
            let card_rect = centered_rect(area, area.width.min(44), area.height.min(22));
            dossier::draw_showcase_card(
                bar.buffer,
                card_rect,
                ShowcaseCard {
                    top_left: &pip_txt,
                    top_left_color: bar.palette.gold,
                    top_center: "Lv.48",
                    top_right: school_label(wiz.school, view.lang),
                    top_right_color: school_color(wiz.school),
                    raster: art,
                    title: &name_txt,
                    title_color: bar.palette.gold,
                    caption: &eff_txt,
                    swatches: None,
                },
                bar.palette,
            );
        }
        3 => {
            // Focus 3 (Gear Vault): Wizard Equipment Summary Card
            let art = view.sprites.with_fallback(
                &format!("characters/wizard_{p_slug}.px"),
                wiz.school,
                (32, 40),
            );
            let eq = view
                .gear
                .gear_presets
                .iter()
                .find(|g| g.id == wiz.equipped_gear_id)
                .or_else(|| view.gear.gear_presets.first());
            let (eq_name, eq_stats) = if let Some(g) = eq {
                (
                    tr(view.i18n, view.lang, &g.name_key),
                    format!(
                        "HP {} · {} {}% · TC {}",
                        g.stats.max_hp,
                        pick(view.lang, "金豆", "金豆", "PP", "金豆"),
                        g.stats.power_pip_chance,
                        wiz.tc_inventory.values().copied().sum::<u16>()
                    ),
                )
            } else {
                (
                    pick(
                        view.lang,
                        "初始装备",
                        "初始裝備",
                        "Starter Gear",
                        "初期装備",
                    )
                    .to_owned(),
                    String::new(),
                )
            };
            let card_rect = centered_rect(area, area.width.min(44), area.height.min(22));
            dossier::draw_showcase_card(
                bar.buffer,
                card_rect,
                ShowcaseCard {
                    top_left: "● VAULT",
                    top_left_color: bar.palette.item_blue,
                    top_center: "GEAR",
                    top_right: school_label(wiz.school, view.lang),
                    top_right_color: school_color(wiz.school),
                    raster: art,
                    title: &eq_name,
                    title_color: bar.palette.item_blue,
                    caption: &eq_stats,
                    swatches: None,
                },
                bar.palette,
            );
        }
        4 => {
            // Focus 4 (Records): Malistaire Arc 1 Final Boss Challenge Plaque
            let art = view.sprites.with_fallback(
                "characters/malistaire_the_undying.px",
                School::Death,
                (32, 40),
            );
            let cap = format!(
                "{} {}/{} · {} {}",
                pick(view.lang, "主线", "主線", "Arc 1", "第一幕"),
                view.career.completed_encounters.len(),
                view.worlds.encounters.len(),
                view.replay_count,
                pick(view.lang, "场录像", "場錄像", "Replays", "リプレイ")
            );
            let card_rect = centered_rect(area, area.width.min(44), area.height.min(22));
            dossier::draw_showcase_card(
                bar.buffer,
                card_rect,
                ShowcaseCard {
                    top_left: "● 10,000 HP",
                    top_left_color: bar.palette.danger,
                    top_center: "FINAL BOSS",
                    top_right: school_label(School::Death, view.lang),
                    top_right_color: school_color(School::Death),
                    raster: art,
                    title: pick(
                        view.lang,
                        "不死马利斯泰尔",
                        "不死馬利斯泰爾",
                        "Malistaire the Undying",
                        "不死マリステア",
                    ),
                    title_color: school_color(School::Death),
                    caption: &cap,
                    swatches: None,
                },
                bar.palette,
            );
        }
        5 => {
            // Focus 5 (Settings): Headmaster Ambrose + Live 8-Color Theme Swatches!
            let art = view.sprites.with_fallback(
                "characters/headmaster_ambrose.px",
                School::Balance,
                (32, 40),
            );
            let swatches = theme_swatches(bar.palette);
            let cap = format!(
                "{} · {}",
                lang_label(view.lang),
                render_quality_label(view.quality, view.lang)
            );
            let card_rect = centered_rect(area, area.width.min(44), area.height.min(22));
            dossier::draw_showcase_card(
                bar.buffer,
                card_rect,
                ShowcaseCard {
                    top_left: "● THEME",
                    top_left_color: bar.palette.gold,
                    top_center: "[T] / [G]",
                    top_right: "7 THEMES",
                    top_right_color: bar.palette.accent,
                    raster: art,
                    title: theme_label(view.theme, view.lang),
                    title_color: bar.palette.gold,
                    caption: &cap,
                    swatches: Some(&swatches),
                },
                bar.palette,
            );
        }
        _ => {
            // Focus 6 (Exit): Headmaster Ambrose Farewell Card
            let art = view.sprites.with_fallback(
                "characters/headmaster_ambrose.px",
                School::Balance,
                (32, 40),
            );
            let card_rect = centered_rect(area, area.width.min(44), area.height.min(22));
            dossier::draw_showcase_card(
                bar.buffer,
                card_rect,
                ShowcaseCard {
                    top_left: "● RAVENWOOD",
                    top_left_color: bar.palette.gold,
                    top_center: "HEADMASTER",
                    top_right: school_label(School::Balance, view.lang),
                    top_right_color: school_color(School::Balance),
                    raster: art,
                    title: pick(
                        view.lang,
                        "安布罗斯校长",
                        "安布羅斯校長",
                        "Headmaster Ambrose",
                        "アンブローズ校長",
                    ),
                    title_color: bar.palette.gold,
                    caption: pick(
                        view.lang,
                        "愿螺旋星光永远照耀你的法杖",
                        "願螺旋星光永遠照耀你的法杖",
                        "May the Spiral guide your wand safely home",
                        "スパイラルの星光があなたの杖を導かんことを",
                    ),
                    swatches: None,
                },
                bar.palette,
            );
        }
    }
}

fn draw_title_footer(bar: &mut ButtonBar<'_>, area: Rect, view: &TitleView<'_>) {
    let f_row = row(area, area.height.saturating_sub(1));
    halfblock::fill(bar.buffer, f_row, bar.palette.background);
    let left_hint = pick(
        view.lang,
        " ↑/↓ 选择  Enter 确认  [T] 主题  [G] 画质  [L] 语言  [Q/E] 旋镜",
        " ↑/↓ 選擇  Enter 確認  [T] 主題  [G] 畫質  [L] 語言  [Q/E] 旋鏡",
        " Up/Down: Select  Enter: Confirm  [T] Theme  [G] HD  [L] Lang  [Q/E] Orbit",
        " ↑/↓ 選択  Enter 決定  [T] テーマ  [G] 画質  [L] 言語  [Q/E] 回転",
    );
    let right_meta = format!("v{} · GPL-3.0-only ", env!("CARGO_PKG_VERSION"));
    halfblock::text(
        bar.buffer,
        f_row,
        left_hint,
        Style::new()
            .fg(bar.palette.muted)
            .bg(bar.palette.background),
    );
    if f_row.width >= 68 {
        halfblock::right_aligned(
            bar.buffer,
            f_row,
            &right_meta,
            Style::new()
                .fg(bar.palette.border)
                .bg(bar.palette.background),
        );
    }
}

pub fn tabs(bar: &mut ButtonBar<'_>, area: Rect, tab: usize, focus: Target, lang: &str) {
    let tab_labels = [
        pick(
            lang,
            "[1] 第一幕螺旋生涯",
            "[1] 第一幕螺旋生涯",
            "[1] Arc 1 Spiral Career",
            "[1] 第一幕キャリア",
        ),
        pick(
            lang,
            "[2] 自由决斗 1v1-4v4",
            "[2] 自由決鬥 1v1-4v4",
            "[2] Free Duel 1v1-4v4",
            "[2] フリー決闘",
        ),
        pick(
            lang,
            "[3] 残局·教学·复盘工坊",
            "[3] 殘局·教學·復盤工坊",
            "[3] Puzzles · Tutorials · Coach",
            "[3] パズル・演習・分析",
        ),
    ];
    let tab_h: u16 = if area.height >= 26 { 3 } else { 1 };
    let tab_row = Rect::new(area.x + 1, area.y, area.width.saturating_sub(2), tab_h);
    for (i, rect) in equal_slots(tab_row, 3).into_iter().enumerate() {
        let target = Target::Tab(i);
        let padded = Rect::new(
            rect.x,
            rect.y,
            rect.width.saturating_sub(1).max(1),
            rect.height,
        );
        bar.put(
            padded,
            Button {
                target,
                label: tab_labels[i],
                selected: i == tab || focus == target,
                enabled: true,
            },
        );
    }
}

/// Overhauled Free Duel Setup & Pre-Duel Matchup Studio (Contract 10.2).
pub fn free_duel(
    bar: &mut ButtonBar<'_>,
    area: Rect,
    config: &DuelConfig,
    sprites: &SpriteStore,
    focus: Target,
    lang: &str,
) {
    let top_offset = if area.height >= 26 { 3 } else { 1 };
    let body = Rect::new(
        area.x + 1,
        area.y + top_offset,
        area.width.saturating_sub(2),
        area.height.saturating_sub(top_offset + 1),
    );
    if body.is_empty() {
        return;
    }

    let split = body.width >= 90;
    let left_w = if split {
        body.width.saturating_mul(46) / 100
    } else {
        body.width
    };
    let left = Rect::new(body.x, body.y, left_w, body.height);
    let inner = halfblock::draw_titled_box(
        bar.buffer,
        left,
        pick(
            lang,
            "自由决斗配置 · 1v1 至 4v4",
            "自由決鬥配置 · 1v1 至 4v4",
            "FREE DUEL SETUP (1v1 - 4v4)",
            "フリー決闘設定",
        ),
        BorderStyle::Double,
        bar.palette.border,
        bar.palette.gold,
        bar.palette.panel,
    );
    if inner.is_empty() {
        return;
    }

    let size_badge = format!("◂ {}v{} ▸", config.size, config.size);
    let player_badge = format!("◂ {} ▸", school_label(config.player, lang));
    let enemy_badge = format!("◂ {} ▸", school_label(config.enemy, lang));
    let diff_badge = format!("◂ {} ▸", difficulty_label(config.difficulty, lang));
    let world_badge = format!("◂ {} ▸", backdrop_label(config.backdrop, lang));

    let rows: [(&str, &str, Option<Color>, &str); 5] = [
        (
            pick(lang, "队伍规模", "隊伍規模", "Team Size", "チーム規模"),
            &size_badge,
            Some(bar.palette.gold),
            pick(
                lang,
                "支持单挑 1v1 至 4v4 全席位多巫师协同决斗",
                "支持單挑 1v1 至 4v4 全席位多巫師協同決鬥",
                "Solo 1v1 up to full 4v4 classic Arc 1 team duel circle",
                "1v1から4v4のフルチーム決闘まで対応",
            ),
        ),
        (
            pick(lang, "我方学派", "我方學派", "Player School", "味方流派"),
            &player_badge,
            Some(school_color(config.player)),
            school_tagline(config.player, lang),
        ),
        (
            pick(lang, "敌方学派", "敵方學派", "Enemy School", "敵流派"),
            &enemy_badge,
            Some(school_color(config.enemy)),
            school_tagline(config.enemy, lang),
        ),
        (
            pick(lang, "AI 难度", "AI 難度", "AI Difficulty", "AI難易度"),
            &diff_badge,
            Some(bar.palette.accent),
            difficulty_blurb(config.difficulty, lang),
        ),
        (
            pick(
                lang,
                "决斗世界场景",
                "決鬥世界場景",
                "3D World Backdrop",
                "決闘ワールド背景",
            ),
            &world_badge,
            Some(bar.palette.sigil_inner),
            backdrop_landmark(config.backdrop, lang),
        ),
    ];

    let launch_h: u16 = if inner.height >= 18 { 3 } else { 1 };
    let launch_y = inner.bottom().saturating_sub(launch_h);
    let row_h: u16 = if inner.height >= 24 { 2 } else { 1 };
    let mut y = inner.y + 1;
    for (i, &(label, badge, badge_col, sub)) in rows.iter().enumerate() {
        let target = Target::Menu(i);
        let selected = focus == target;
        let h = if row_h == 2 || (selected && inner.height >= 12) {
            2
        } else {
            1
        };
        if y >= launch_y {
            break;
        }
        let clipped_h = h.min(launch_y.saturating_sub(y));
        dossier::draw_luxury_menu_row(
            bar,
            Rect::new(inner.x + 1, y, inner.width.saturating_sub(2), clipped_h),
            LuxuryMenuRow {
                target,
                title: label,
                right_badge: badge,
                badge_color: badge_col,
                subtitle: sub,
                selected,
                enabled: true,
            },
        );
        y += clipped_h;
    }

    // Player School Compact Briefing (eliminates dead empty lower-left space!)
    if y + 4 <= launch_y {
        y += 1;
        dossier::draw_section_divider(
            bar.buffer,
            inner,
            y,
            pick(
                lang,
                "我方学派简报",
                "我方學派簡報",
                "PLAYER SCHOOL BRIEF",
                "味方流派ブリーフ",
            ),
            bar.palette,
        );
        y += 1;
        if y < launch_y {
            halfblock::text(
                bar.buffer,
                Rect::new(inner.x + 2, y, inner.width.saturating_sub(4), 1),
                &format!(
                    "● {}  ·  {}",
                    school_label(config.player, lang),
                    school_accuracy_summary(config.player, lang)
                ),
                Style::new()
                    .fg(school_color(config.player))
                    .bg(bar.palette.panel)
                    .add_modifier(Modifier::BOLD),
            );
            y += 1;
        }
        if y < launch_y {
            halfblock::text(
                bar.buffer,
                Rect::new(inner.x + 2, y, inner.width.saturating_sub(4), 1),
                school_signature_summary(config.player, lang),
                Style::new().fg(bar.palette.muted).bg(bar.palette.panel),
            );
        }
    }

    // Prominent Launch Button (Target::Menu(START))
    let launch_label = if config.external.is_some() {
        pick(
            lang,
            "▸ 踏入 3D 决斗圈 (外部 WDI v1 引擎)",
            "▸ 踏入 3D 決鬥圈 (外部 WDI v1 引擎)",
            "▸ Enter 3D Duel Circle (External WDI v1)",
            "▸ 3D決闘サークルへ (外部WDI v1)",
        )
    } else {
        pick(
            lang,
            "▸ 踏入 3D 决斗圈 (内置 AI 引擎)",
            "▸ 踏入 3D 決鬥圈 (內置 AI 引擎)",
            "▸ Enter 3D Duel Circle (Built-in AI)",
            "▸ 3D決闘サークルへ (内蔵AI)",
        )
    };
    bar.put(
        Rect::new(
            inner.x + 1,
            launch_y,
            inner.width.saturating_sub(2),
            launch_h,
        ),
        Button {
            target: Target::Menu(START),
            label: launch_label,
            selected: focus == Target::Menu(START),
            enabled: true,
        },
    );

    // Right Column (54%): Luxury Pre-Duel Matchup Studio
    if split {
        let right = Rect::new(
            left.right() + 1,
            body.y,
            body.right().saturating_sub(left.right() + 1),
            body.height,
        );
        render_free_duel_studio(bar, right, config, sprites, lang);
    }

    halfblock::centered(
        bar.buffer,
        row(area, area.height.saturating_sub(1)),
        pick(
            lang,
            "↑/↓ 选择配置 · ←/→ 切换学派/难度/场景 · Enter 踏入 3D 决斗圈 · Tab 切换页面 · Esc 返回",
            "↑/↓ 選擇配置 · ←/→ 切換學派/難度/場景 · Enter 踏入 3D 決鬥圈 · Tab 切換頁面 · Esc 返回",
            "Up/Down: Row · Left/Right: Cycle · Enter: Launch 3D Duel · Tab: Switch · Esc: Back",
            "↑/↓ 選択 · ←/→ 変更 · Enter 決闘開始 · Tab 切替 · Esc 戻る",
        ),
        Style::new()
            .fg(bar.palette.muted)
            .bg(bar.palette.background),
    );
}

fn render_free_duel_studio(
    bar: &mut ButtonBar<'_>,
    area: Rect,
    config: &DuelConfig,
    sprites: &SpriteStore,
    lang: &str,
) {
    let r_inner = halfblock::draw_titled_box(
        bar.buffer,
        area,
        pick(
            lang,
            "对阵战前预览工作室 · MATCHUP STUDIO",
            "對陣戰前預覽工作室 · MATCHUP STUDIO",
            "PRE-DUEL MATCHUP STUDIO",
            "対戦プレビュースタジオ",
        ),
        BorderStyle::Double,
        bar.palette.gold,
        bar.palette.gold,
        bar.palette.panel,
    );
    if r_inner.width < 28 || r_inner.height < 12 {
        return;
    }

    let p_slug = school_name(config.player).to_ascii_lowercase();
    let e_slug = school_name(config.enemy).to_ascii_lowercase();
    let p_art = sprites.with_fallback(
        &format!("characters/wizard_{p_slug}.px"),
        config.player,
        (32, 40),
    );
    let e_art = sprites.with_fallback(
        &format!("characters/wizard_{e_slug}.px"),
        config.enemy,
        (32, 40),
    );

    // Upper lifted card-matte face-off stage
    let stage_h = (r_inner.height * 54 / 100).clamp(10, 18);
    let stage_box = halfblock::draw_box(
        bar.buffer,
        Rect::new(
            r_inner.x + 1,
            r_inner.y,
            r_inner.width.saturating_sub(2),
            stage_h,
        ),
        BorderStyle::Rounded,
        bar.palette.border_subtle,
        bar.palette.card_matte,
    );
    if stage_box.width >= 24 && stage_box.height >= 8 {
        let vs_w: u16 = 6;
        let side_w = stage_box.width.saturating_sub(vs_w) / 2;
        let p_rect = Rect::new(
            stage_box.x,
            stage_box.y,
            side_w,
            stage_box.height.saturating_sub(2),
        );
        let e_rect = Rect::new(
            stage_box.x + side_w + vs_w,
            stage_box.y,
            stage_box.width.saturating_sub(side_w + vs_w),
            stage_box.height.saturating_sub(2),
        );
        if let Some(art) = p_art {
            halfblock::draw_fit(bar.buffer, p_rect, art, bar.palette.card_matte);
        }
        if let Some(art) = e_art {
            halfblock::draw_fit(bar.buffer, e_rect, art, bar.palette.card_matte);
        }

        // Center antique-gold V S crest
        let mid_y = stage_box.y + stage_box.height / 2;
        let vs_rect = Rect::new(stage_box.x + side_w, mid_y.saturating_sub(1), vs_w, 1);
        halfblock::centered(
            bar.buffer,
            vs_rect,
            "V S",
            Style::new()
                .fg(bar.palette.gold)
                .bg(bar.palette.card_matte)
                .add_modifier(Modifier::BOLD),
        );
        halfblock::centered(
            bar.buffer,
            Rect::new(stage_box.x + side_w, mid_y, vs_w, 1),
            &format!("{}v{}", config.size, config.size),
            Style::new()
                .fg(bar.palette.accent)
                .bg(bar.palette.card_matte),
        );

        let name_y = stage_box.bottom().saturating_sub(2);
        let p_title = if config.size == 1 {
            format!("[A1] {}", school_label(config.player, lang))
        } else {
            format!(
                "[A1..A{}] {}",
                config.size,
                school_label(config.player, lang)
            )
        };
        let e_title = if config.size == 1 {
            format!("[B1] {}", school_label(config.enemy, lang))
        } else {
            format!(
                "[B1..B{}] {}",
                config.size,
                school_label(config.enemy, lang)
            )
        };
        halfblock::centered(
            bar.buffer,
            Rect::new(stage_box.x, name_y, side_w, 1),
            &p_title,
            Style::new()
                .fg(school_color(config.player))
                .bg(bar.palette.card_matte)
                .add_modifier(Modifier::BOLD),
        );
        halfblock::centered(
            bar.buffer,
            Rect::new(stage_box.x + side_w + vs_w, name_y, e_rect.width, 1),
            &e_title,
            Style::new()
                .fg(school_color(config.enemy))
                .bg(bar.palette.card_matte)
                .add_modifier(Modifier::BOLD),
        );

        // Formation dots row
        let form_y = name_y + 1;
        let p_dots: String = (1..=config.size).map(|i| format!("●A{i} ")).collect();
        let e_dots: String = (1..=config.size).map(|i| format!("●B{i} ")).collect();
        halfblock::centered(
            bar.buffer,
            Rect::new(stage_box.x, form_y, side_w, 1),
            p_dots.trim_end(),
            Style::new()
                .fg(bar.palette.success)
                .bg(bar.palette.card_matte),
        );
        halfblock::centered(
            bar.buffer,
            Rect::new(stage_box.x + side_w + vs_w, form_y, e_rect.width, 1),
            e_dots.trim_end(),
            Style::new()
                .fg(bar.palette.danger)
                .bg(bar.palette.card_matte),
        );
    }

    // Lower Intelligence Section: School Opposite / 3D Backdrop / Engine Mode
    let mut y = r_inner.y + stage_h + 1;
    if y < r_inner.bottom() {
        dossier::draw_section_divider(
            bar.buffer,
            r_inner,
            y,
            pick(
                lang,
                "战术情报与场景",
                "戰術情報與場景",
                "TACTICAL BRIEF & ARENA",
                "戦術情報・ステージ",
            ),
            bar.palette,
        );
        y += 1;
    }

    if y < r_inner.bottom() {
        let matchup = school_matchup_hint(config.player, config.enemy, lang);
        halfblock::text(
            bar.buffer,
            Rect::new(r_inner.x + 2, y, r_inner.width.saturating_sub(4), 1),
            &format!(
                "▸ {}: {matchup}",
                pick(lang, "学派相性", "學派相性", "Matchup", "相性")
            ),
            Style::new()
                .fg(bar.palette.gold)
                .bg(bar.palette.panel)
                .add_modifier(Modifier::BOLD),
        );
        y += 1;
    }
    if y < r_inner.bottom() {
        halfblock::text(
            bar.buffer,
            Rect::new(r_inner.x + 2, y, r_inner.width.saturating_sub(4), 1),
            &format!(
                "▸ {}: {}",
                pick(lang, "3D 天幕", "3D 天幕", "3D Skybox", "3D背景"),
                backdrop_label(config.backdrop, lang)
            ),
            Style::new()
                .fg(bar.palette.sigil_inner)
                .bg(bar.palette.panel)
                .add_modifier(Modifier::BOLD),
        );
        y += 1;
    }
    if y < r_inner.bottom() {
        halfblock::text(
            bar.buffer,
            Rect::new(r_inner.x + 4, y, r_inner.width.saturating_sub(6), 1),
            backdrop_landmark(config.backdrop, lang),
            Style::new().fg(bar.palette.muted).bg(bar.palette.panel),
        );
        y += 1;
    }
    if y + 1 < r_inner.bottom() {
        y += 1;
        let engine_txt = if let Some(cmd) = &config.external {
            format!("● WDI v1: {cmd}")
        } else {
            format!(
                "● {} ({})",
                pick(
                    lang,
                    "内置期望极小极大 AI 引擎",
                    "內置期望極小極大 AI 引擎",
                    "Built-in Expectiminimax AI Engine",
                    "内蔵AIエンジン"
                ),
                difficulty_label(config.difficulty, lang)
            )
        };
        halfblock::text(
            bar.buffer,
            Rect::new(r_inner.x + 2, y, r_inner.width.saturating_sub(4), 1),
            &engine_txt,
            Style::new().fg(bar.palette.accent).bg(bar.palette.panel),
        );
    }
}

pub fn records(
    bar: &mut ButtonBar<'_>,
    area: Rect,
    progress: &Progress,
    career: &CareerState,
    replay_count: usize,
    focus: Target,
    lang: &str,
) {
    let rect = centered_rect(
        area,
        area.width.saturating_sub(4).clamp(48, 86),
        area.height.saturating_sub(4).clamp(14, 24),
    );
    let inner = dossier::draw_royal_stage_frame(
        bar.buffer,
        bar.hits,
        rect,
        pick(
            lang,
            "荣誉战绩与生涯档案",
            "榮譽戰績與生涯檔案",
            "RECORDS & ARCHIVE",
            "戦績・プロフィール",
        ),
        None,
        bar.palette,
    );
    if inner.is_empty() {
        return;
    }
    let mut y = inner.y + 1;
    let total_games = progress.wins + progress.losses + progress.draws;
    let win_rate = (progress.wins * 100).checked_div(total_games).unwrap_or(0);

    if y < inner.bottom() {
        halfblock::centered(
            bar.buffer,
            Rect::new(inner.x, y, inner.width, 1),
            &format!(
                "▸ Lv {} {}  ·  {} {}  ·  {} {} ◂",
                career.wizard.level.max(1),
                school_label(career.wizard.school, lang),
                career.wizard.gold,
                pick(lang, "金币", "金幣", "Gold", "G"),
                career.wizard.training_points,
                pick(lang, "训练点", "訓練點", "TP", "TP")
            ),
            Style::new()
                .fg(school_color(career.wizard.school))
                .bg(bar.palette.panel)
                .add_modifier(Modifier::BOLD),
        );
        y += 2;
    }
    if y < inner.bottom() {
        halfblock::centered(
            bar.buffer,
            Rect::new(inner.x, y, inner.width, 1),
            &format!(
                "{}: {}   ·   {}: {}   ·   {}: {}   ·   {}: {}%",
                pick(lang, "胜场", "勝場", "Wins", "勝利"),
                progress.wins,
                pick(lang, "败场", "敗場", "Losses", "敗北"),
                progress.losses,
                pick(lang, "平局", "平局", "Draws", "引分"),
                progress.draws,
                pick(lang, "胜率", "勝率", "Win Rate", "勝率"),
                win_rate
            ),
            Style::new()
                .fg(bar.palette.gold)
                .bg(bar.palette.panel)
                .add_modifier(Modifier::BOLD),
        );
        y += 2;
    }

    if y + 6 < inner.bottom() {
        dossier::draw_section_divider(
            bar.buffer,
            inner,
            y,
            pick(
                lang,
                "第一幕里程碑",
                "第一幕里程碑",
                "ARC 1 MILESTONES",
                "第一幕マイルストーン",
            ),
            bar.palette,
        );
        y += 1;
    }

    let bar_x = inner.x + 3;
    let bar_w = inner.width.saturating_sub(6);
    if y + 3 < inner.bottom() {
        dossier::draw_stat_bar(
            bar.buffer,
            Rect::new(bar_x, y, bar_w, 1),
            pick(
                lang,
                "螺旋主线关卡",
                "螺旋主線關卡",
                "Arc 1 Duels ",
                "螺旋遭遇戦",
            ),
            career.completed_encounters.len() as u32,
            68,
            bar.palette.gold,
            bar.palette,
        );
        y += 2;
    }
    if y + 3 < inner.bottom() {
        dossier::draw_stat_bar(
            bar.buffer,
            Rect::new(bar_x, y, bar_w, 1),
            pick(
                lang,
                "战术残局破解",
                "戰術殘局破解",
                "Tactical Pzl",
                "戦術パズル",
            ),
            progress.completed_puzzles.len() as u32,
            20,
            bar.palette.success,
            bar.palette,
        );
        y += 2;
    }
    if y + 3 < inner.bottom() {
        dossier::draw_stat_bar(
            bar.buffer,
            Rect::new(bar_x, y, bar_w, 1),
            pick(
                lang,
                "互动教学通关",
                "互動教學通關",
                "Tutorials   ",
                "チュートリアル",
            ),
            progress.completed_tutorials.len() as u32,
            5,
            bar.palette.sigil_inner,
            bar.palette,
        );
        y += 2;
    }
    if y + 2 < inner.bottom() {
        halfblock::centered(
            bar.buffer,
            Rect::new(inner.x, y, inner.width, 1),
            &format!(
                "{}: {} {}",
                pick(
                    lang,
                    "已保存本地决斗录像",
                    "已保存本地決鬥錄像",
                    "Saved Local Replays",
                    "保存済みリプレイ"
                ),
                replay_count,
                pick(lang, "场", "場", "matches", "件")
            ),
            Style::new().fg(bar.palette.muted).bg(bar.palette.panel),
        );
    }

    let btn_y = inner.bottom().saturating_sub(2);
    bar.row(
        Rect::new(inner.x + 1, btn_y, inner.width.saturating_sub(2), 1),
        &[
            Button {
                target: Target::Menu(0),
                label: pick(
                    lang,
                    "▸ 打开录像与AI教练复盘",
                    "▸ 開啟錄像與AI教練復盤",
                    "▸ Open Replays & AI Coach",
                    "▸ リプレイ＆AIコーチを開く",
                ),
                selected: focus == Target::Menu(0),
                enabled: true,
            },
            Button {
                target: Target::Menu(1),
                label: pick(
                    lang,
                    "[Esc] 返回主菜单",
                    "[Esc] 返回主選單",
                    "[Esc] Return",
                    "[Esc] 戻る",
                ),
                selected: focus == Target::Menu(1),
                enabled: true,
            },
        ],
    );
}

pub fn settings(bar: &mut ButtonBar<'_>, area: Rect, view: SettingsView<'_>) {
    let rect = centered_rect(
        area,
        area.width.saturating_sub(4).clamp(52, 108),
        area.height.saturating_sub(3).clamp(15, 28),
    );
    let inner = dossier::draw_royal_stage_frame(
        bar.buffer,
        bar.hits,
        rect,
        pick(
            view.lang,
            "系统设置 · SETTINGS",
            "系統設置 · SETTINGS",
            "SYSTEM SETTINGS",
            "システム設定",
        ),
        None,
        bar.palette,
    );
    if inner.is_empty() {
        return;
    }

    let split = inner.width >= 76 && inner.height >= 16;
    let left_w = if split {
        inner.width.saturating_mul(56) / 100
    } else {
        inner.width
    };
    let left = Rect::new(
        inner.x + 1,
        inner.y + 1,
        left_w.saturating_sub(2),
        inner.height.saturating_sub(2),
    );

    let lang_val = format!("◂ {} ▸", lang_label(view.lang));
    let theme_val = format!("◂ {} ▸", theme_label(view.theme, view.lang));
    let speed_val = format!("◂ {} ▸", speed_label(view.speed, view.lang));
    let qual_val = format!("◂ {} ▸", render_quality_label(view.quality, view.lang));
    let school_val = format!("◂ {} ▸", school_label(view.wizard_school, view.lang));

    let rows: [(&str, &str, Option<Color>, &str); 6] = [
        (
            pick(view.lang, "界面语言", "介面語言", "Language", "表示言語"),
            &lang_val,
            Some(bar.palette.accent),
            pick(
                view.lang,
                "支持简体中文 / 繁體中文 / English / 日本語实时热切",
                "支持簡體中文 / 繁體中文 / English / 日本語即時熱切",
                "Switch live between zh-CN / zh-TW / English / Japanese",
                "4言語をリアルタイム切替",
            ),
        ),
        (
            pick(view.lang, "界面主题", "介面主題", "Color Theme", "テーマ"),
            &theme_val,
            Some(bar.palette.gold),
            pick(
                view.lang,
                "7 套第一幕世界配色 + 无障碍高对比单色主题",
                "7 套第一幕世界配色 + 無障礙高對比單色主題",
                "7 Arc 1 Spiral world palettes + Monochrome A11y",
                "7種の第一幕テーマとモノクロ高コントラスト",
            ),
        ),
        (
            pick(
                view.lang,
                "结算动画速度",
                "結算動畫速度",
                "Animation Speed",
                "演出速度",
            ),
            &speed_val,
            Some(bar.palette.sigil_inner),
            pick(
                view.lang,
                "标准 (1.0x) / 快速 (2.0x) / 即时 (0ms 无动画)",
                "標準 (1.0x) / 快速 (2.0x) / 即時 (0ms 無動畫)",
                "Normal (1.0x) / Fast (2.0x) / Instant (0ms skip)",
                "標準 (1.0x) / 高速 (2.0x) / 即時 (スキップ)",
            ),
        ),
        (
            pick(
                view.lang,
                "3D 像素画质 [G]",
                "3D 像素畫質 [G]",
                "3D Render Quality [G]",
                "3D描画画質 [G]",
            ),
            &qual_val,
            Some(bar.palette.success),
            pick(
                view.lang,
                "象限超清 (2×2 水平双倍像素) / 半块真彩 (1×2 无损真色)",
                "象限超清 (2×2 水平雙倍像素) / 半塊真彩 (1×2 無損真色)",
                "Quadrant HD (2x2 doubled horiz res) / Halfblock (1x2 truecolor)",
                "2x2超解像クアドラント / 1x2真彩ハーフブロック",
            ),
        ),
        (
            pick(
                view.lang,
                "生涯主修学派",
                "生涯主修學派",
                "Wizard School",
                "主修流派",
            ),
            &school_val,
            Some(school_color(view.wizard_school)),
            pick(
                view.lang,
                "切换主修学派并自动刷新推荐起始装备与卡组",
                "切換主修學派並自動刷新推薦起始裝備與卡組",
                "Changes primary school and refreshes starter gear & deck",
                "主修流派を変更し初期装備とデッキを更新",
            ),
        ),
        (
            pick(
                view.lang,
                "[Esc] 保存并返回主菜单",
                "[Esc] 保存並返回主選單",
                "[Esc] Save & Return",
                "[Esc] 保存して戻る",
            ),
            "",
            None,
            pick(
                view.lang,
                "所有修改已实时自动保存至本地 settings.json",
                "所有修改已即時自動保存至本地 settings.json",
                "All changes auto-save immediately to settings.json",
                "変更は即座に自動保存されます",
            ),
        ),
    ];

    let row_h: u16 = if left.height >= 16 { 2 } else { 1 };
    let mut y = left.y;
    for (i, &(label, val, col, sub)) in rows.iter().enumerate() {
        let target = Target::Menu(i);
        let selected = view.focus == target;
        let h = if row_h == 2 || (selected && left.height >= 8) {
            2
        } else {
            1
        };
        if y >= left.bottom() {
            break;
        }
        let clipped_h = h.min(left.bottom().saturating_sub(y));
        dossier::draw_luxury_menu_row(
            bar,
            Rect::new(left.x, y, left.width, clipped_h),
            LuxuryMenuRow {
                target,
                title: label,
                right_badge: val,
                badge_color: col,
                subtitle: sub,
                selected,
                enabled: true,
            },
        );
        y += clipped_h;
    }

    // Right Column: Live 8-Color Theme Swatch Card + Headmaster Ambrose Preview
    if split {
        let div_x = left.right() + 1;
        dossier::draw_vertical_hairline(
            bar.buffer,
            Rect::new(div_x, inner.y, 1, inner.height),
            bar.palette,
        );
        let right = Rect::new(
            div_x + 2,
            inner.y + 1,
            inner.right().saturating_sub(div_x + 3),
            inner.height.saturating_sub(2),
        );
        let ambrose = view.sprites.with_fallback(
            "characters/headmaster_ambrose.px",
            School::Balance,
            (32, 40),
        );
        let swatches = theme_swatches(bar.palette);
        let cap = format!(
            "{} · {}",
            render_quality_label(view.quality, view.lang),
            speed_label(view.speed, view.lang)
        );
        let card = centered_rect(right, right.width.min(42), right.height.min(22));
        dossier::draw_showcase_card(
            bar.buffer,
            card,
            ShowcaseCard {
                top_left: "● LIVE PREVIEW",
                top_left_color: bar.palette.gold,
                top_center: "PALETTE",
                top_right: school_label(view.wizard_school, view.lang),
                top_right_color: school_color(view.wizard_school),
                raster: ambrose,
                title: theme_label(view.theme, view.lang),
                title_color: bar.palette.gold,
                caption: &cap,
                swatches: Some(&swatches),
            },
            bar.palette,
        );
    }

    halfblock::centered(
        bar.buffer,
        row(area, area.height.saturating_sub(1)),
        pick(
            view.lang,
            "←/→/Enter/鼠标点击实时切换并自动保存 · [T] 主题 · [G] 画质 · Esc 返回",
            "←/→/Enter/滑鼠點擊即時切換並自動保存 · [T] 主題 · [G] 畫質 · Esc 返回",
            "Left/Right/Enter/Click to change & auto-save · [T] Theme · [G] HD · Esc Return",
            "←/→/Enter/クリックで変更・自動保存 · [T] テーマ · [G] 画質 · Esc 戻る",
        ),
        Style::new()
            .fg(bar.palette.muted)
            .bg(bar.palette.background),
    );
}

fn theme_swatches(p: Palette) -> [Color; 8] {
    [
        p.background,
        p.card_matte,
        p.border,
        p.select_bg,
        p.gold,
        p.accent,
        p.sigil_outer,
        p.sigil_inner,
    ]
}

fn current_active_world_name(
    worlds: &WorldCatalog,
    career: &CareerState,
    i18n: &I18nCatalog,
    lang: &str,
) -> String {
    for world in &worlds.worlds {
        let all_done = worlds
            .encounters
            .iter()
            .filter(|e| e.world_id == world.id)
            .all(|e| career.completed_encounters.contains(&e.id));
        if !all_done {
            return tr(i18n, lang, &world.name_key);
        }
    }
    worlds
        .worlds
        .last()
        .map(|w| tr(i18n, lang, &w.name_key))
        .unwrap_or_else(|| {
            pick(lang, "螺旋世界", "螺旋世界", "The Spiral", "スパイラル").to_owned()
        })
}

fn signature_spell_slug(school: School) -> &'static str {
    match school {
        School::Fire => "fire_dragon",
        School::Ice => "frost_giant",
        School::Storm => "storm_lord",
        School::Myth => "orthrus",
        School::Life => "rebirth",
        School::Death => "scarecrow",
        School::Balance => "power_nova",
        _ => "fire_dragon",
    }
}

fn school_tagline(school: School, lang: &str) -> &'static str {
    match school {
        School::Fire => pick(
            lang,
            "炽烈持续灼烧与强力群攻 · 擅长连击破盾",
            "熾烈持續灼燒與強力群攻 · 擅長連擊破盾",
            "High damage-over-time burns & fierce AOE pressure",
            "強力な継続燃焼(DoT)と全体攻撃に特化",
        ),
        School::Ice => pick(
            lang,
            "全学派最高生命与塔盾抗性 · 坚不可摧的防线",
            "全學派最高生命與塔盾抗性 · 堅不可摧的防線",
            "Highest HP, Tower Shields & relentless frost control",
            "最高HPとタワーシールドで鉄壁の守り",
        ),
        School::Storm => pick(
            lang,
            "极限爆发输出 · 高风险高回报的雷霆主炮",
            "極限爆發輸出 · 高風險高回報的雷霆主砲",
            "Glass-cannon lightning burst with unmatched damage",
            "圧倒的瞬間火力を誇る雷撃アタッカー",
        ),
        School::Myth => pick(
            lang,
            "经典双段破盾双头犬与随从召唤 · 专克护盾与眩晕",
            "經典雙段破盾雙頭犬與隨從召喚 · 專克護盾與眩暈",
            "Classic double-hit Orthrus shield-breaker & minions",
            "二段攻撃オルトロスとミニオンで盾を粉砕",
        ),
        School::Life => pick(
            lang,
            "90% 极稳命中与群体复活护盾治疗 · 团队核心奶妈",
            "90% 極穩命中與群體復活護盾治療 · 團隊核心奶媽",
            "90% base accuracy, Rebirth team heals & absorb shields",
            "高命中とリバース全体回復で味方を支える",
        ),
        School::Death => pick(
            lang,
            "吸血穿透吸收盾 + 佯攻 +70% 陷阱 · 单刷之王",
            "吸血穿透吸收盾 + 佯攻 +70% 陷阱 · 單刷之王",
            "Absorb-piercing drains & Feint +70% trap mastery",
            "吸収盾貫通ドレインとフェイント+70%罠の覇者",
        ),
        School::Balance => pick(
            lang,
            "通用增益刀盾与全系辅助 · 攻守兼备的战术大师",
            "通用增益刀盾與全系輔助 · 攻守兼備的戰術大師",
            "Universal blades, Power Nova weakness & tri-school versatility",
            "汎用バフと弱体全体技で戦況を支配する万能派",
        ),
        _ => "",
    }
}

fn school_accuracy_summary(school: School, lang: &str) -> &'static str {
    match school {
        School::Fire => pick(
            lang,
            "基础命中 75% · DoT 灼烧",
            "基礎命中 75% · DoT 灼燒",
            "75% Acc · DoT Burn",
            "命中75% · DoT",
        ),
        School::Ice => pick(
            lang,
            "基础命中 80% · 塔盾高血",
            "基礎命中 80% · 塔盾高血",
            "80% Acc · Tank & Shield",
            "命中80% · 高耐久",
        ),
        School::Storm => pick(
            lang,
            "基础命中 70% · 极限直伤",
            "基礎命中 70% · 極限直傷",
            "70% Acc · Peak Burst",
            "命中70% · 超火力",
        ),
        School::Myth => pick(
            lang,
            "基础命中 80% · 双段破盾",
            "基礎命中 80% · 雙段破盾",
            "80% Acc · Double-Hit",
            "命中80% · 二段撃",
        ),
        School::Life => pick(
            lang,
            "基础命中 90% · 强力治疗",
            "基礎命中 90% · 強力治療",
            "90% Acc · Master Healer",
            "命中90% · 回復",
        ),
        School::Death => pick(
            lang,
            "基础命中 85% · 吸血佯攻",
            "基礎命中 85% · 吸血佯攻",
            "85% Acc · Drain & Feint",
            "命中85% · 吸収",
        ),
        School::Balance => pick(
            lang,
            "基础命中 85% · 通用增益",
            "基礎命中 85% · 通用增益",
            "85% Acc · Universal Buff",
            "命中85% · 万能",
        ),
        _ => "",
    }
}

fn school_signature_summary(school: School, lang: &str) -> &'static str {
    match school {
        School::Fire => pick(
            lang,
            "招牌法术: 火焰猫 · 流星雨 · 烈焰巨龙",
            "招牌法術: 火焰貓 · 流星雨 · 烈焰巨龍",
            "Signatures: Fire Cat · Meteor Strike · Fire Dragon",
            "代表呪文: ファイアキャット · ファイアドラゴン",
        ),
        School::Ice => pick(
            lang,
            "招牌法术: 塔盾 · 暴风雪 · 冰霜巨人",
            "招牌法術: 塔盾 · 暴風雪 · 冰霜巨人",
            "Signatures: Tower Shield · Blizzard · Frost Giant",
            "代表呪文: タワーシールド · フロストジャイアント",
        ),
        School::Storm => pick(
            lang,
            "招牌法术: 暴风雨 · 雷霆领主 · 暴怒海妖",
            "招牌法術: 暴風雨 · 雷霆領主 · 暴怒海妖",
            "Signatures: Tempest · Storm Lord · Triton",
            "代表呪文: テンペスト · ストームロード",
        ),
        School::Myth => pick(
            lang,
            "招牌法术: 地震 · 巨魔 · 双头犬奥斯拉斯",
            "招牌法術: 地震 · 巨魔 · 雙頭犬奧斯拉斯",
            "Signatures: Humongofrog · Earthquake · Orthrus",
            "代表呪文: アースクエイク · オルトロス",
        ),
        School::Life => pick(
            lang,
            "招牌法术: 萨梯之愈 · 圣域 · 生命重生",
            "招牌法術: 薩梯之癒 · 聖域 · 生命重生",
            "Signatures: Satyr · Sanctuary · Rebirth",
            "代表呪文: サテュロス · リバース",
        ),
        School::Death => pick(
            lang,
            "招牌法术: 佯攻 +70% · 吸血鬼 · 稻草人",
            "招牌法術: 佯攻 +70% · 吸血鬼 · 稻草人",
            "Signatures: Feint +70% · Vampire · Scarecrow",
            "代表呪文: フェイント · スケアクロウ",
        ),
        School::Balance => pick(
            lang,
            "招牌法术: 平衡之刃 · 审判 · 能量新星",
            "招牌法術: 平衡之刃 · 審判 · 能量新星",
            "Signatures: Balanceblade · Judgement · Power Nova",
            "代表呪文: バランスブレード · パワーノヴァ",
        ),
        _ => "",
    }
}

fn school_matchup_hint(player: School, enemy: School, lang: &str) -> &'static str {
    if player == enemy {
        return pick(
            lang,
            "同系镜像对决 · 善用棱镜/刀盾博弈抢先手",
            "同系鏡像對決 · 善用稜鏡/刀盾博弈搶先手",
            "Mirror school duel · Bring Prisms & shields",
            "同流派ミラー対決 · プリズム活用が鍵",
        );
    }
    let opposite = matches!(
        (player, enemy),
        (School::Fire, School::Ice)
            | (School::Ice, School::Fire)
            | (School::Storm, School::Myth)
            | (School::Myth, School::Storm)
            | (School::Life, School::Death)
            | (School::Death, School::Life)
    );
    if opposite {
        pick(
            lang,
            "互为对立学派！彼此伤害天然增幅，建议备好对立色盾",
            "互為對立學派！彼此傷害天然增幅，建議備好對立色盾",
            "Opposite schools! Mutual boost threat — pack opposing shields",
            "対立学派！互いに弱点倍率となる激戦",
        )
    } else if player == School::Balance || enemy == School::Balance {
        pick(
            lang,
            "平衡系无克制弱点 · 留神弱化(-25%)与全系刀叠加",
            "平衡系無克制弱點 · 留神弱化(-25%)與全系刀疊加",
            "Balance has no opposite school · Watch Weakness & universal blades",
            "バランスは弱点なし · 弱体化と汎用バフに注意",
        )
    } else {
        pick(
            lang,
            "中性学派对阵 · 比拼金豆节奏与 LIFO 刀/佯攻爆发",
            "中性學派對陣 · 比拼金豆節奏與 LIFO 刀/佯攻爆發",
            "Neutral matchup · Decided by pip tempo & LIFO blade/trap stacking",
            "中立相性 · 魔豆テンポとバフ積みが勝敗を分ける",
        )
    }
}

fn difficulty_blurb(diff: AiDifficulty, lang: &str) -> &'static str {
    match diff {
        AiDifficulty::Apprentice => pick(
            lang,
            "轻量启发式出牌 · 适合新手熟悉经典第一幕规则",
            "輕量啟發式出牌 · 適合新手熟悉經典第一幕規則",
            "Light heuristic play · Friendly for learning Arc 1 mechanics",
            "基本戦術 · ルール習得に最適",
        ),
        AiDifficulty::Initiate => pick(
            lang,
            "会叠加本系刀盾与把握斩杀线 · 模拟日常主线 Boss",
            "會疊加本系刀盾與把握斬殺線 · 模擬日常主線 Boss",
            "Stacks blades/shields and spots lethal lines like Arc 1 bosses",
            "バフ積みとリーサル判断を行う標準ボス級",
        ),
        AiDifficulty::Adept => pick(
            lang,
            "期望值前瞻搜索 · 懂得驱散破盾与多段斩杀配合",
            "期望值前瞻搜索 · 懂得驅散破盾與多段斬殺配合",
            "Expectiminimax search · Plays around shields, traps & dispels",
            "期待値先読み探索 · 盾割りや打消しも活用",
        ),
        AiDifficulty::Grandmaster => pick(
            lang,
            "深度信息集搜索 · 精密算豆与最优 LIFO 斩杀博弈",
            "深度信息集搜索 · 精密算豆與最優 LIFO 斬殺博弈",
            "Deep ISMCTS + expectiminimax · Optimal pip & LIFO calculation",
            "深層探索AI · 精密な魔豆管理と最適LIFO計算",
        ),
    }
}
