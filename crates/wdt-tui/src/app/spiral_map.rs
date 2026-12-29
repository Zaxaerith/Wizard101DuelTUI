// SPDX-License-Identifier: GPL-3.0-only

use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
};
use wdt_model::{CareerState, I18nCatalog, School, WorldCatalog};

use crate::{
    loc::{pick, school_label, tr},
    renderer::{
        halfblock::{self, BorderStyle},
        subpixel::{self, RenderQuality},
    },
    sprites::SpriteStore,
    theme::{rgb, school_color},
    widgets::{
        button_bar::{Button, ButtonBar},
        dossier,
        hitmap::{Command, Target},
        row,
    },
};

/// Official normalized anchor coordinates `(nx, ny, pill_y_offset)` for the 240x120 Spiral Map
/// (Contract 11.1). Label pills sit neatly BELOW each floating island without covering pixel art!
const MAP_ANCHORS_NORM: [(f32, f32, i16); 5] = [
    (0.18, 0.34, 3), // wizard_city
    (0.34, 0.74, 3), // krokotopia
    (0.52, 0.30, 3), // marleybone
    (0.68, 0.72, 3), // mooshu
    (0.84, 0.32, 3), // dragonspyre
];

pub struct SpiralMapView<'a> {
    pub sprites: &'a SpriteStore,
    pub worlds: &'a WorldCatalog,
    pub i18n: &'a I18nCatalog,
    pub lang: &'a str,
    pub career: &'a CareerState,
    pub selected_world: usize,
    pub quality: RenderQuality,
    pub focus: Target,
}

pub fn render(bar: &mut ButtonBar<'_>, area: Rect, view: SpiralMapView<'_>) {
    let top_y = if area.height >= 26 { 3 } else { 1 };
    let body = Rect::new(
        area.x + 1,
        area.y + top_y,
        area.width.saturating_sub(2),
        area.height.saturating_sub(top_y + 1),
    );
    if body.is_empty() {
        return;
    }

    let map_w = if body.width >= 96 {
        body.width.saturating_mul(66) / 100
    } else {
        body.width.saturating_mul(58) / 100
    };
    let map_box = Rect::new(body.x, body.y, map_w, body.height);
    let dossier_box = Rect::new(
        body.x + map_w + 1,
        body.y,
        body.width.saturating_sub(map_w + 1),
        body.height,
    );

    // 1. Bordered Left Spiral Map Viewport (fills viewport proportionally with 160x90 master!)
    let map_bg = rgb(0x0b0e20);
    let map_inner = halfblock::draw_titled_box(
        bar.buffer,
        map_box,
        pick(
            view.lang,
            "第一幕 · 螺旋星图 (THE SPIRAL)",
            "第一幕 · 螺旋星圖 (THE SPIRAL)",
            "ARC 1 · THE SPIRAL MAP",
            "第一幕 · スパイラル星図",
        ),
        BorderStyle::Rounded,
        bar.palette.sigil_outer,
        bar.palette.gold,
        map_bg,
    );

    let map_sprite = view
        .sprites
        .get("maps/spiral_map.px")
        .or_else(|| view.sprites.get("maps/spiral_map_fallback.px"));
    let raster = map_sprite.and_then(|sp| {
        sp.layer(240, 120)
            .or_else(|| sp.layer(160, 90))
            .or_else(|| sp.layer(96, 54))
    });
    let drawn_rect = if let Some(r) = raster {
        subpixel::draw_raster_fit(bar.buffer, map_inner, r, [11, 14, 32], view.quality)
    } else {
        map_inner
    };

    // Place 5 clickable world pills cleanly BELOW each floating island (zero sprite obscuration!)
    for (index, world) in view
        .worlds
        .worlds
        .iter()
        .enumerate()
        .take(MAP_ANCHORS_NORM.len())
    {
        if drawn_rect.is_empty() {
            break;
        }
        let (nx, ny, y_off) = MAP_ANCHORS_NORM[index];
        let name = tr(view.i18n, view.lang, &world.name_key);
        let unlocked = world_unlocked(view.worlds, index, view.career);
        let (cleared, total) = world_progress(view.worlds, &world.id, view.career);
        let mark = if cleared == total && total > 0 {
            "●"
        } else if unlocked {
            "▸"
        } else {
            "×"
        };
        let label = format!("{mark} {} Lv{}-{}", name, world.level_min, world.level_max);
        let pill_w = u16::try_from(unicode_width::UnicodeWidthStr::width(label.as_str()) + 2)
            .unwrap_or(18)
            .min(map_inner.width);
        let center_x = drawn_rect.x + (f32::from(drawn_rect.width) * nx).round() as u16;
        let island_y = drawn_rect.y + (f32::from(drawn_rect.height) * ny).round() as u16;
        let scaled_off = if drawn_rect.height >= 22 {
            y_off
        } else {
            (y_off - 1).max(1)
        };
        let node_y = island_y.saturating_add_signed(scaled_off);
        let x = center_x
            .saturating_sub(pill_w / 2)
            .max(map_inner.left())
            .min(map_inner.right().saturating_sub(pill_w));
        let y = node_y
            .max(map_inner.top())
            .min(map_inner.bottom().saturating_sub(1));
        let target = Target::Menu(index);
        // Register the island visual hitbox above the pill too so clicking the island itself works!
        let island_hit = Rect::new(
            center_x
                .saturating_sub(6)
                .max(map_inner.left())
                .min(map_inner.right().saturating_sub(1)),
            island_y
                .saturating_sub(3)
                .max(map_inner.top())
                .min(map_inner.bottom().saturating_sub(1)),
            12.min(map_inner.right().saturating_sub(center_x.saturating_sub(6))),
            6.min(
                map_inner
                    .bottom()
                    .saturating_sub(island_y.saturating_sub(3)),
            ),
        );
        bar.hits.add(target, island_hit);
        bar.put(
            Rect::new(x, y, pill_w, 1),
            Button {
                target,
                label: &label,
                selected: index == view.selected_world && !matches!(view.focus, Target::Command(_)),
                enabled: true,
            },
        );
    }

    // 2. Bordered Right 3-Section World Dossier
    if dossier_box.width < 12 {
        return;
    }
    let world_idx = view
        .selected_world
        .min(view.worlds.worlds.len().saturating_sub(1));
    let Some(world) = view.worlds.worlds.get(world_idx) else {
        return;
    };
    let w_name = tr(view.i18n, view.lang, &world.name_key);
    let inner = halfblock::draw_titled_box(
        bar.buffer,
        dossier_box,
        &format!(
            "{} · {w_name}",
            pick(
                view.lang,
                "世界档案",
                "世界檔案",
                "WORLD DOSSIER",
                "ワールド情報"
            )
        ),
        BorderStyle::Rounded,
        bar.palette.border,
        bar.palette.accent,
        bar.palette.panel,
    );
    if inner.is_empty() {
        return;
    }

    let (cleared, total) = world_progress(view.worlds, &world.id, view.career);
    let unlocked = world_unlocked(view.worlds, world_idx, view.career);
    let trainers_n = view
        .worlds
        .trainers
        .iter()
        .filter(|t| t.world_id == world.id)
        .count();
    let shop_cards: usize = view
        .worlds
        .tc_shops
        .iter()
        .filter(|s| s.world_id == world.id)
        .map(|s| s.spell_ids.len())
        .sum();
    let mut y = 0u16;

    // Section 1: Lifted Card-Matte Signature Boss Portrait + World Title & Lore
    let boss_enc = world_signature_boss(view.worlds, &world.id);
    if let Some(boss) = boss_enc
        && inner.height >= 22
        && inner.width >= 18
    {
        let sprite_path = format!("characters/{}.px", boss.id);
        let boss_school = boss.boss_school.unwrap_or(School::Death);
        let art_h = if inner.height >= 32 { 11 } else { 9 };
        let matte = Rect::new(
            inner.x + 1,
            inner.y + y,
            inner.width.saturating_sub(2),
            art_h,
        );
        let art_box = halfblock::draw_box(
            bar.buffer,
            matte,
            BorderStyle::Rounded,
            bar.palette.border_subtle,
            bar.palette.card_matte,
        );
        if let Some(art) = view
            .sprites
            .with_fallback(&sprite_path, boss_school, (32, 40))
            .or_else(|| {
                view.sprites
                    .with_fallback(&sprite_path, boss_school, (16, 20))
            })
        {
            halfblock::draw_fit(bar.buffer, art_box, art, bar.palette.card_matte);
        }
        y += art_h;
    }

    halfblock::centered(
        bar.buffer,
        row(inner, y),
        &format!("{w_name}  (Lv {}–{})", world.level_min, world.level_max),
        Style::new()
            .fg(bar.palette.gold)
            .bg(bar.palette.panel)
            .add_modifier(Modifier::BOLD),
    );
    y += 1;

    if let Some(boss) = boss_enc
        && y < inner.height
    {
        let boss_line = format!(
            "{}: {}",
            pick(view.lang, "核心首领", "核心首領", "Key Boss", "主要ボス"),
            tr(view.i18n, view.lang, &boss.name_key)
        );
        halfblock::centered(
            bar.buffer,
            row(inner, y),
            &boss_line,
            Style::new()
                .fg(school_color(boss.boss_school.unwrap_or(School::Death)))
                .bg(bar.palette.panel)
                .add_modifier(Modifier::BOLD),
        );
        y += 1;
    }

    // World flavor blurb
    let blurb = world_blurb(&world.id, view.lang);
    for line in halfblock::wrap_lines(blurb, usize::from(inner.width.saturating_sub(2)))
        .into_iter()
        .take(2)
    {
        if y + 10 >= inner.height {
            break;
        }
        halfblock::centered(
            bar.buffer,
            row(inner, y),
            &line,
            Style::new().fg(bar.palette.muted).bg(bar.palette.panel),
        );
        y += 1;
    }

    // Section 2: Authentic Arc 1 Zone Tour + Wizard Profile & Smart Facilities
    if y + 7 < inner.height {
        dossier::draw_section_divider(
            bar.buffer,
            inner,
            inner.y + y,
            pick(view.lang, "标志区域", "標誌區域", "KEY ZONES", "主要エリア"),
            bar.palette,
        );
        y += 1;
        let zones = world_zones(&world.id, view.lang);
        for line in halfblock::wrap_lines(zones, usize::from(inner.width.saturating_sub(2)))
            .into_iter()
            .take(2)
        {
            if y + 6 >= inner.height {
                break;
            }
            halfblock::text(
                bar.buffer,
                Rect::new(inner.x + 1, inner.y + y, inner.width.saturating_sub(2), 1),
                &line,
                Style::new().fg(bar.palette.text).bg(bar.palette.panel),
            );
            y += 1;
        }
    }

    if y + 5 < inner.height {
        dossier::draw_section_divider(
            bar.buffer,
            inner,
            inner.y + y,
            pick(
                view.lang,
                "行囊与设施",
                "行囊與設施",
                "WIZARD & SHOPS",
                "魔術師・施設",
            ),
            bar.palette,
        );
        y += 1;
    }

    if y < inner.height {
        let wiz = &view.career.wizard;
        halfblock::text(
            bar.buffer,
            Rect::new(inner.x + 1, inner.y + y, inner.width.saturating_sub(2), 1),
            &format!(
                "▸ Lv {} {}  ·  {} {}  ·  {} {}",
                wiz.level.max(1),
                school_label(wiz.school, view.lang),
                wiz.gold,
                pick(view.lang, "金币", "金幣", "G", "G"),
                wiz.training_points,
                pick(view.lang, "训练点", "訓練點", "TP", "TP")
            ),
            Style::new()
                .fg(school_color(wiz.school))
                .bg(bar.palette.panel)
                .add_modifier(Modifier::BOLD),
        );
        y += 1;
    }
    if y < inner.height {
        let trainer_txt = if trainers_n > 0 {
            format!(
                "{}: {trainers_n}",
                pick(view.lang, "本地导师", "本地導師", "Trainers", "導師")
            )
        } else {
            pick(
                view.lang,
                "乌鸦木主导师可学",
                "烏鴉木主導師可學",
                "Ravenwood Trainers",
                "レイヴンウッド導師",
            )
            .to_owned()
        };
        halfblock::text(
            bar.buffer,
            Rect::new(inner.x + 1, inner.y + y, inner.width.saturating_sub(2), 1),
            &format!(
                "  {trainer_txt}  ·  {}: {shop_cards}{}",
                pick(view.lang, "宝藏卡店", "寶藏卡店", "TC Shop", "TC店"),
                pick(view.lang, "种", "種", "", "種")
            ),
            Style::new().fg(bar.palette.accent).bg(bar.palette.panel),
        );
        y += 1;
    }

    // Section 3: World & Arc 1 Completion Bars + Dual Action Buttons
    let btn_h = if inner.height >= 18 { 3 } else { 1 };
    if y + btn_h + 2 < inner.height {
        dossier::draw_section_divider(
            bar.buffer,
            inner,
            inner.y + y,
            pick(view.lang, "探索进度", "探索進度", "PROGRESS", "達成進捗"),
            bar.palette,
        );
        y += 1;
    }
    if y + btn_h < inner.height {
        dossier::draw_stat_bar(
            bar.buffer,
            Rect::new(inner.x + 1, inner.y + y, inner.width.saturating_sub(2), 1),
            pick(view.lang, "本世界", "本世界", "World", "世界"),
            cleared as u32,
            total.max(1) as u32,
            bar.palette.success,
            bar.palette,
        );
        y += 1;
    }
    if y + btn_h < inner.height {
        dossier::draw_stat_bar(
            bar.buffer,
            Rect::new(inner.x + 1, inner.y + y, inner.width.saturating_sub(2), 1),
            pick(view.lang, "第一幕", "第一幕", "Arc 1", "第一幕"),
            view.career.completed_encounters.len() as u32,
            view.worlds.encounters.len().max(1) as u32,
            bar.palette.gold,
            bar.palette,
        );
        y += 1;
    }
    if y + btn_h < inner.height {
        let status_msg = if unlocked {
            pick(
                view.lang,
                "● 已开放探索与决斗挑战",
                "● 已開放探索與決鬥挑戰",
                "● Open for exploration & duels",
                "● 探索・決闘開放中",
            )
        } else {
            pick(
                view.lang,
                "× 需先通关上一世界全部关卡",
                "× 需先通關上一世界全部關卡",
                "× Clear prior world to unlock",
                "× 前ワールド全制覇で解放",
            )
        };
        halfblock::text(
            bar.buffer,
            Rect::new(inner.x + 1, inner.y + y, inner.width.saturating_sub(2), 1),
            status_msg,
            Style::new()
                .fg(if unlocked {
                    bar.palette.success
                } else {
                    bar.palette.muted
                })
                .bg(bar.palette.panel),
        );
    }

    let btn_area = Rect::new(
        inner.x + 1,
        inner.bottom().saturating_sub(btn_h),
        inner.width.saturating_sub(2),
        btn_h,
    );
    bar.row_equal(
        btn_area,
        &[
            Button {
                target: Target::Command(Command::Confirm),
                label: pick(
                    view.lang,
                    "▸ 进入此世界",
                    "▸ 進入此世界",
                    "▸ Enter World",
                    "▸ 入場",
                ),
                selected: view.focus == Target::Command(Command::Confirm),
                enabled: true,
            },
            Button {
                target: Target::Command(Command::GearRoom),
                label: pick(view.lang, "装备库", "裝備庫", "Gear Vault", "装備庫"),
                selected: view.focus == Target::Command(Command::GearRoom),
                enabled: true,
            },
        ],
    );

    halfblock::centered(
        bar.buffer,
        row(area, area.height.saturating_sub(1)),
        pick(
            view.lang,
            "鼠标悬停/点击星图岛屿切换 · Enter/点击「进入此世界」 · Tab 切换模式 · Esc 返回",
            "滑鼠懸停/點擊星圖島嶼切換 · Enter/點擊「進入此世界」 · Tab 切換模式 · Esc 返回",
            "Hover/Click island · Enter: open world · Tab: switch mode · Esc: back",
            "島をクリックで選択 · Enterで入場 · Tab切替 · Esc戻る",
        ),
        Style::new()
            .fg(bar.palette.muted)
            .bg(bar.palette.background),
    );
}

fn world_signature_boss<'a>(
    worlds: &'a WorldCatalog,
    world_id: &str,
) -> Option<&'a wdt_model::EncounterDef> {
    let preferred = match world_id {
        "wizard_city" => "lord_nightshade",
        "krokotopia" => "krokopatra",
        "marleybone" => "meowiarty",
        "mooshu" => "jade_oni",
        "dragonspyre" => "malistaire",
        _ => "",
    };
    worlds
        .encounters
        .iter()
        .find(|e| e.world_id == world_id && e.id == preferred)
        .or_else(|| {
            worlds
                .encounters
                .iter()
                .filter(|e| e.world_id == world_id)
                .max_by_key(|e| e.order)
        })
}

fn world_zones(world_id: &str, lang: &str) -> &'static str {
    match world_id {
        "wizard_city" => pick(
            lang,
            "公共广场 · 乌鸦木 · 独角兽大道 · 三叉戟大道 · 火猫巷 · 幽灵洞窟",
            "公共廣場 · 烏鴉木 · 獨角獸大道 · 三叉戟大道 · 火貓巷 · 幽靈洞窟",
            "The Commons · Ravenwood · Unicorn Way · Triton Ave · Firecat Alley · Haunted Cave",
            "コモンズ · レイヴンウッド · ユニコーン通り · トリトン通り · 幽霊洞窟",
        ),
        "krokotopia" => pick(
            lang,
            "绿洲广场 · 太阳金字塔 · 尼尔斯平衡树 · 狮身鳄面像 · 皇室墓室",
            "綠洲廣場 · 太陽金字塔 · 尼爾斯平衡樹 · 獅身鱷面像 · 皇室墓室",
            "The Oasis · Pyramid of the Sun · Krokosphinx · Tomb of Storms · Temple of Storms",
            "オアシス · 太陽のピラミッド · クロコスフィンクス · 嵐の墓",
        ),
        "marleybone" => pick(
            lang,
            "摄政广场 · 皇家博物馆 · 海德公园 · 切尔西庭院 · 卡曾斯坦实验室 · 大本钟",
            "攝政廣場 · 皇家博物館 · 海德公園 · 切爾西庭院 · 卡曾斯坦實驗室 · 大本鐘",
            "Regent's Square · Royal Museum · Hyde Park · Chelsea Court · Big Ben",
            "リージェント広場 · 王立博物館 · ハイドパーク · ビッグベン",
        ),
        "mooshu" => pick(
            lang,
            "翠玉宫殿 · 悲伤村庄 · 羽室村 · 古树林 · 紫禁城 · 绯红田野",
            "翠玉宮殿 · 悲傷村莊 · 羽室村 · 古樹林 · 紫禁城 · 緋紅田野",
            "Jade Palace · Village of Sorrow · Hametsu · Ancient Burial Grounds · Crimson Fields",
            "翡翠宮殿 · 悲嘆の村 · 古樹林 · 紫禁城 · 紅の野",
        ),
        "dragonspyre" => pick(
            lang,
            "龙脊山学院 · 雅典娜神庙 · 征服广场 · 亡灵墓地 · 龙渊圣坛 · 烈焰王冠",
            "龍脊山學院 · 雅典娜神廟 · 征服廣場 · 亡靈墓地 · 龍淵聖壇 · 烈焰王冠",
            "Basilica · Atheneum · Plaza of Conquests · Necropolis · The Great Spyre",
            "学院 · アテネウム · 征服広場 · ネクロポリス · 大尖塔",
        ),
        _ => "",
    }
}

fn world_blurb(world_id: &str, lang: &str) -> &'static str {
    match world_id {
        "wizard_city" => pick(
            lang,
            "雷文伍德七大学派发源地，学习基础魔豆、刀盾与驱散。",
            "雷文伍德七大學派發源地，學習基礎魔豆、刀盾與驅散。",
            "Home of Ravenwood's seven schools. Master pips, charms, and dispels.",
            "レイヴンウッド七学派の本拠地。魔豆と基本戦術を学ぶ。",
        ),
        "krokotopia" => pick(
            lang,
            "烈日金字塔与平衡之树尼尔斯所在地，解锁元素与灵魂之刃。",
            "烈日金字塔與平衡之樹尼爾斯所在地，解鎖元素與靈魂之刃。",
            "Sun-baked pyramids and Niles the Balance Tree (Elemental/Spirit Blades).",
            "砂漠のピラミッドとバランス樹ニールズの地。",
        ),
        "marleybone" => pick(
            lang,
            "维多利亚煤气灯屋顶与大本钟塔楼，直面喵里亚蒂与奥林匹斯试炼。",
            "維多利亞煤氣燈屋頂與大本鐘塔樓，直面喵里亞蒂與奧林匹斯試煉。",
            "Gaslamp rooftops, Big Ben tower, Meowiarty, and Mount Olympus.",
            "ガス灯の街並みとビッグベン、ミャオアティとの対決。",
        ),
        "mooshu" => pick(
            lang,
            "翠玉宝塔与绯红樱花林，迎战四大恶鬼、解锁中后期神牌。",
            "翠玉寶塔與緋紅櫻花林，迎戰四大惡鬼、解鎖中後期神牌。",
            "Jade pagodas and crimson cherry groves guarded by the Four Oni.",
            "翡翠の五重塔と桜林、四鬼との決戦。",
        ),
        "dragonspyre" => pick(
            lang,
            "黑曜石火山废墟与大尖塔，迎战不死马利斯泰尔 10,000 HP 终极决斗！",
            "黑曜石火山廢墟與大尖塔，迎戰不死馬利斯泰爾 10,000 HP 終極決鬥！",
            "Obsidian volcanic ruins culminating in Malistaire's 10,000 HP duel!",
            "黒曜石の火山遺跡、不死マリステアとの最終決戦！",
        ),
        _ => "",
    }
}

pub fn world_progress(
    worlds: &WorldCatalog,
    world_id: &str,
    career: &CareerState,
) -> (usize, usize) {
    let mut total = 0usize;
    let mut cleared = 0usize;
    for enc in &worlds.encounters {
        if enc.world_id == world_id {
            total += 1;
            if career.completed_encounters.contains(&enc.id) {
                cleared += 1;
            }
        }
    }
    (cleared, total)
}

pub fn world_unlocked(worlds: &WorldCatalog, world_index: usize, career: &CareerState) -> bool {
    worlds.worlds.iter().take(world_index).all(|world| {
        worlds
            .encounters
            .iter()
            .filter(|e| e.world_id == world.id)
            .all(|e| career.completed_encounters.contains(&e.id))
    })
}
