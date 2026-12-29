// SPDX-License-Identifier: GPL-3.0-only

use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
};
use wdt_model::{GearCatalog, I18nCatalog, School, SpellCatalog, SpellSourceKind};

use crate::{
    loc::{pick, school_label, spell_name},
    renderer::halfblock::{self, BorderStyle},
    sprites::SpriteStore,
    theme::{SCHOOLS, school_color},
    widgets::{
        button_bar::{Button, ButtonBar},
        hitmap::{Command, Target},
        row,
    },
};

pub const PRESET_NAMES_ZH: [&str; 8] = [
    "年轻巫师",
    "星火学徒",
    "寒霜旅者",
    "苍穹先知",
    "密语术士",
    "翡翠守望",
    "幽冥学者",
    "天平使徒",
];

pub const PRESET_NAMES_TW: [&str; 8] = [
    "年輕巫師",
    "星火學徒",
    "寒霜旅者",
    "蒼穹先知",
    "密語術士",
    "翡翠守望",
    "幽冥學者",
    "天平使徒",
];

pub const PRESET_NAMES_EN: [&str; 8] = [
    "Young Wizard",
    "Ember Apprentice",
    "Frost Strider",
    "Storm Seer",
    "Myth Weaver",
    "Emerald Warden",
    "Shadow Scholar",
    "Balance Adept",
];

pub const PRESET_NAMES_JA: [&str; 8] = [
    "若き魔術師",
    "炎の徒弟",
    "氷霜の旅人",
    "嵐の預言者",
    "神話の紡ぎ手",
    "翡翠の守護者",
    "冥界の学者",
    "均衡の使徒",
];

#[derive(Clone, Copy, Debug, Default)]
pub struct WizardCreateState {
    pub school_idx: usize,
    pub name_idx: usize,
}

impl WizardCreateState {
    pub fn school(&self) -> School {
        SCHOOLS[self.school_idx % SCHOOLS.len()]
    }

    pub fn wizard_name(&self, lang: &str) -> &'static str {
        let i = self.name_idx % PRESET_NAMES_EN.len();
        match lang {
            "zh-CN" => PRESET_NAMES_ZH[i],
            "zh-TW" => PRESET_NAMES_TW[i],
            "ja" => PRESET_NAMES_JA[i],
            _ => PRESET_NAMES_EN[i],
        }
    }

    pub fn cycle_name(&mut self, step: isize) {
        let len = PRESET_NAMES_EN.len() as isize;
        self.name_idx = self.name_idx.wrapping_add_signed(step + len) % PRESET_NAMES_EN.len();
    }
}

pub struct WizardCreateView<'a> {
    pub state: &'a WizardCreateState,
    pub spells: &'a SpellCatalog,
    pub gear: &'a GearCatalog,
    pub i18n: &'a I18nCatalog,
    pub lang: &'a str,
    pub sprites: &'a SpriteStore,
    pub focus: Target,
}

pub fn render(bar: &mut ButtonBar<'_>, area: Rect, view: WizardCreateView<'_>) {
    let header_row = row(area, 0);
    halfblock::fill(bar.buffer, header_row, bar.palette.panel);
    halfblock::centered(
        bar.buffer,
        header_row,
        pick(
            view.lang,
            "▸ 乌鸦木入学仪式 · 创建你的巫师 (选择七大学派) ◂",
            "▸ 烏鴉木入學儀式 · 創建你的巫師 (選擇七大學派) ◂",
            "▸ RAVENWOOD ENROLLMENT · CREATE YOUR WIZARD (7 SCHOOLS) ◂",
            "▸ レイヴンウッド入学式 · 魔術師作成 (七大学派) ◂",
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
    if body.is_empty() {
        return;
    }
    let left_w = body.width.saturating_mul(36) / 100;
    let left_box = Rect::new(body.x, body.y, left_w, body.height);
    let right_box = Rect::new(
        body.x + left_w + 1,
        body.y,
        body.width.saturating_sub(left_w + 1),
        body.height,
    );

    // 1. Left: 7 School Selection Cards
    let list_inner = halfblock::draw_titled_box(
        bar.buffer,
        left_box,
        pick(
            view.lang,
            "七大学派",
            "七大學派",
            "SEVEN SCHOOLS",
            "七大学派",
        ),
        BorderStyle::Rounded,
        bar.palette.gold,
        bar.palette.gold,
        bar.palette.panel,
    );
    let sel_idx = view.state.school_idx % SCHOOLS.len();
    let card_h: u16 = if list_inner.height >= 21 { 3 } else { 1 };
    for (idx, &school) in SCHOOLS.iter().enumerate() {
        let y = u16::try_from(idx).unwrap_or(0) * card_h;
        if y + card_h > list_inner.height {
            break;
        }
        let target = Target::Menu(idx);
        let label = format!(
            "{} · {}",
            school_label(school, view.lang),
            school_archetype(school, view.lang)
        );
        let school_focused = !matches!(view.focus, Target::Command(_));
        if card_h >= 3 {
            bar.put(
                Rect::new(list_inner.x, list_inner.y + y, list_inner.width, card_h),
                Button {
                    target,
                    label: &label,
                    selected: idx == sel_idx && school_focused,
                    enabled: true,
                },
            );
        } else {
            bar.put_list_row(
                row(list_inner, y),
                Button {
                    target,
                    label: &label,
                    selected: idx == sel_idx && school_focused,
                    enabled: true,
                },
            );
        }
    }

    // 2. Right: High-Res School Wizard Portrait + School Badge + Core Stats + Signature Spells
    let preview_idx = match bar.hover {
        Some(Target::Menu(i)) if i < SCHOOLS.len() => i,
        _ => sel_idx,
    };
    let school = SCHOOLS[preview_idx];
    let sc_color = school_color(school);
    let right_inner = halfblock::draw_titled_box(
        bar.buffer,
        right_box,
        &format!(
            "{} · {}",
            school_label(school, view.lang),
            school_archetype(school, view.lang)
        ),
        BorderStyle::Double,
        sc_color,
        sc_color,
        bar.palette.panel,
    );
    if right_inner.is_empty() {
        return;
    }

    let slug = crate::theme::school_name(school).to_ascii_lowercase();
    let mut y = 0u16;

    // Portrait + Badge showcase
    if right_inner.height >= 16 && right_inner.width >= 32 {
        let art_h = if right_inner.height >= 26 { 14 } else { 10 };
        let wiz_w = (right_inner.width * 58) / 100;
        if let Some(wiz_art) = view
            .sprites
            .with_fallback(&format!("characters/wizard_{slug}.px"), school, (32, 40))
            .or_else(|| {
                view.sprites.with_fallback(
                    &format!("characters/wizard_{slug}.px"),
                    school,
                    (16, 20),
                )
            })
        {
            halfblock::draw_fit(
                bar.buffer,
                Rect::new(right_inner.x, right_inner.y, wiz_w, art_h),
                wiz_art,
                bar.palette.panel,
            );
        }
        let badge_x = right_inner.x + wiz_w + 1;
        let badge_w = right_inner.width.saturating_sub(wiz_w + 1);
        if badge_w >= 12
            && let Some(badge_art) =
                view.sprites
                    .with_fallback(&format!("schools/{slug}.px"), school, (16, 20))
        {
            halfblock::draw_fit(
                bar.buffer,
                Rect::new(badge_x, right_inner.y + 1, badge_w, art_h.saturating_sub(2)),
                badge_art,
                bar.palette.panel,
            );
        }
        y = art_h;
    }

    let starter_hp = view
        .gear
        .gear_presets
        .iter()
        .find(|g| g.school == Some(school) && g.level <= 1)
        .map_or(450, |g| g.stats.max_hp);
    let base_acc = school_base_accuracy(school);

    if y < right_inner.height {
        halfblock::centered(
            bar.buffer,
            row(right_inner, y),
            &format!(
                "{}: {}   │   {}: {}%   │   Lv 1 · 100G",
                pick(view.lang, "初始生命", "初始生命", "Start HP", "初期HP"),
                starter_hp,
                pick(view.lang, "基础命中", "基礎命中", "Base Acc", "基本命中"),
                base_acc
            ),
            Style::new()
                .fg(bar.palette.gold)
                .bg(bar.palette.panel)
                .add_modifier(Modifier::BOLD),
        );
        y += 1;
    }

    let trait_desc = school_lore(school, view.lang);
    for line in halfblock::wrap_lines(trait_desc, usize::from(right_inner.width.saturating_sub(2)))
        .into_iter()
        .take(2)
    {
        if y + 5 >= right_inner.height {
            break;
        }
        halfblock::centered(
            bar.buffer,
            row(right_inner, y),
            &line,
            Style::new().fg(bar.palette.text).bg(bar.palette.panel),
        );
        y += 1;
    }

    // Signature Arc 1 Spells preview
    let sig_spells: Vec<String> = view
        .spells
        .spells
        .iter()
        .filter(|s| s.school == school && s.source_kind == SpellSourceKind::Trained)
        .filter(|s| matches!(s.required_level, 1 | 22 | 48))
        .take(3)
        .map(|s| spell_name(s, view.i18n, view.lang))
        .collect();
    if !sig_spells.is_empty() && y + 4 < right_inner.height {
        halfblock::centered(
            bar.buffer,
            row(right_inner, y),
            &format!(
                "{}: {}",
                pick(view.lang, "招牌法术", "招牌法術", "Signature", "代表呪文"),
                sig_spells.join(" · ")
            ),
            Style::new().fg(sc_color).bg(bar.palette.panel),
        );
    }

    // Wizard Name selector & Launch buttons at bottom
    let btn_h = if right_inner.height >= 16 { 3 } else { 1 };
    let name_y = right_inner.bottom().saturating_sub(btn_h + 2);
    if name_y > right_inner.y + 2 {
        let name_label = format!(
            "{}:  ◄  {}  ►",
            pick(view.lang, "巫师名号", "巫師名號", "Wizard Name", "魔術師名"),
            view.state.wizard_name(view.lang)
        );
        bar.put(
            Rect::new(
                right_inner.x + 2.min(right_inner.width / 8),
                name_y,
                right_inner
                    .width
                    .saturating_sub(4.min(right_inner.width / 4)),
                1,
            ),
            Button {
                target: Target::Command(Command::CycleName),
                label: &name_label,
                selected: view.focus == Target::Command(Command::CycleName),
                enabled: true,
            },
        );
    }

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
                target: Target::Command(Command::Confirm),
                label: pick(
                    view.lang,
                    "▸ 踏入螺旋世界",
                    "▸ 踏入螺旋世界",
                    "▸ Enter The Spiral",
                    "▸ スパイラルへ旅立つ",
                ),
                selected: view.focus == Target::Command(Command::Confirm),
                enabled: true,
            },
            Button {
                target: Target::Command(Command::Back),
                label: pick(
                    view.lang,
                    "[Esc] 返回标题",
                    "[Esc] 返回標題",
                    "[Esc] Back",
                    "[Esc] 戻る",
                ),
                selected: view.focus == Target::Command(Command::Back),
                enabled: true,
            },
        ],
    );

    halfblock::centered(
        bar.buffer,
        row(area, area.height.saturating_sub(1)),
        pick(
            view.lang,
            "上下键选择学派 · 左右键更换巫师名 · Enter 确认入学 · Esc 返回",
            "上下鍵選擇學派 · 左右鍵更換巫師名 · Enter 確認入學 · Esc 返回",
            "Up/Down: school · Left/Right: wizard name · Enter: confirm · Esc: back",
            "上下で流派選択 · 左右で名前変更 · Enter確定 · Esc戻る",
        ),
        Style::new()
            .fg(bar.palette.muted)
            .bg(bar.palette.background),
    );
}

fn school_archetype(school: School, lang: &str) -> &'static str {
    match school {
        School::Fire => pick(
            lang,
            "烈焰持续输出",
            "烈焰持續輸出",
            "DoT Striker",
            "炎・継続火力",
        ),
        School::Ice => pick(
            lang,
            "铁壁护盾坦克",
            "鐵壁護盾坦克",
            "Shield Tank",
            "氷・鉄壁防御",
        ),
        School::Storm => pick(
            lang,
            "极限爆发炮台",
            "極限爆發炮台",
            "Glass Cannon",
            "嵐・超高火力",
        ),
        School::Myth => pick(
            lang,
            "双段破盾召唤",
            "雙段破盾召喚",
            "Shield Breaker",
            "神話・破盾",
        ),
        School::Life => pick(
            lang,
            "圣光治疗辅助",
            "聖光治療輔助",
            "Master Healer",
            "生命・回復",
        ),
        School::Death => pick(
            lang,
            "吸血单刷王者",
            "吸血單刷王者",
            "Drain Soloist",
            "死・吸収無双",
        ),
        School::Balance => pick(
            lang,
            "全能刀盾指挥",
            "全能刀盾指揮",
            "Master Buffer",
            "均衡・万能支援",
        ),
        _ => "",
    }
}

fn school_base_accuracy(school: School) -> u8 {
    match school {
        School::Life => 90,
        School::Death | School::Balance => 85,
        School::Ice | School::Myth => 80,
        School::Fire => 75,
        School::Storm => 70,
        _ => 85,
    }
}

fn school_lore(school: School, lang: &str) -> &'static str {
    match school {
        School::Fire => pick(
            lang,
            "炽烈火焰与持续灼烧(DoT)专精，48级火龙兼具爆发与三回合灼烧。",
            "熾烈火焰與持續灼燒(DoT)專精，48級火龍兼具爆發與三回合灼燒。",
            "Masters of blazing DoTs and explosive Fire Dragon finishers.",
            "継続燃焼(DoT)と高火力ファイアドラゴンを操る炎の魔術師。",
        ),
        School::Ice => pick(
            lang,
            "全学派最高生命值与-50%塔盾，48级冰霜巨人全体打击附带眩晕。",
            "全學派最高生命值與-50%塔盾，48級冰霜巨人全體打擊附帶眩暈。",
            "Highest HP, Tower Shield (-50%), and Frost Giant AOE stun.",
            "最高クラスのHPとタワーシールド、全体気絶のフロストジャイアント。",
        ),
        School::Storm => pick(
            lang,
            "最高单发爆发伤害，驾驭雷霆以暴风领主一击清场，风险与回报并存。",
            "最高單發爆發傷害，駕馭雷霆以暴風領主一擊清場，風險與回報並存。",
            "Unmatched burst damage culminating in Storm Lord AOE + stun.",
            "全学派随一の瞬間火力。ストームロードで敵陣を一掃する。",
        ),
        School::Myth => pick(
            lang,
            "经典双段打击(牛头人/双头犬)天然破盾，地震清空敌方全部挂件。",
            "經典雙段打擊(牛頭人/雙頭犬)天然破盾，地震清空敵方全部掛件。",
            "Classic 2-hit shield breakers (Minotaur, Orthrus) and Earthquake.",
            "2連撃で敵の盾を粉砕し、アースクエイクでバフを一掃する。",
        ),
        School::Life => pick(
            lang,
            "90%最高命中与顶尖单体/全队治疗，48级重生全队回血并附400吸收盾。",
            "90%最高命中與頂尖單體/全隊治療，48級重生全隊回血並附400吸收盾。",
            "90% accuracy, premier healing, and Rebirth team heal + 400 absorb.",
            "命中率90%と最高峰の回復力。リバースで味方全体を蘇らせる。",
        ),
        School::Death => pick(
            lang,
            "吸血法术穿透吸收盾并回血50%，更有神级+70%佯攻陷阱，单刷之王。",
            "吸血法術穿透吸收盾並回血50%，更有神級+70%佯攻陷阱，單刷之王。",
            "Drains pierce Absorb & heal 50%, plus iconic +70% Feint trap.",
            "吸収盾貫通のドレインと+70%フェイントを持つソロ攻略の王者。",
        ),
        School::Balance => pick(
            lang,
            "通用增伤刀、三系随机打击与48级能量新星全屏弱化，团队核心大脑。",
            "通用增傷刀、三系隨機打擊與48級能量新星全屏弱化，團隊核心大腦。",
            "Universal blades, tri-school blasts, and Power Nova AOE Weakness.",
            "汎用ブレードとパワーノヴァで戦場を自在に操る戦術家。",
        ),
        _ => "",
    }
}
