// SPDX-License-Identifier: GPL-3.0-only

use wdt_ai::{AiDifficulty, CoachRating, CoachTag};
use wdt_core::{DuelOutcome, GlobalEffect, HangingEffectKind, ResolutionEvent, SeatId, TeamSide};
use wdt_model::{
    CharmKind, EffectAtom, GlobalKind, I18nCatalog, PipCost, School, SpellCatalog, SpellDef,
    SpellId, SpellSourceKind, TargetKind, WardKind,
};

use crate::{
    presenter::Speed,
    renderer::{circle3d::WorldBackdrop, subpixel::RenderQuality},
    theme::ThemeId,
};

pub const LANGUAGES: [&str; 4] = ["zh-CN", "zh-TW", "en", "ja"];
pub const DEFAULT_LANG: &str = "zh-CN";

pub fn normalize_lang(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "zh" | "zh-cn" | "zh_cn" | "cn" => "zh-CN".to_owned(),
        "zh-tw" | "zh_tw" | "zh-hk" | "tw" => "zh-TW".to_owned(),
        "ja" | "jp" | "ja-jp" => "ja".to_owned(),
        "en" | "en-us" | "en-gb" => "en".to_owned(),
        _ => DEFAULT_LANG.to_owned(),
    }
}

pub fn next_lang(lang: &str) -> String {
    let idx = LANGUAGES
        .iter()
        .position(|&code| code.eq_ignore_ascii_case(lang))
        .unwrap_or(0);
    LANGUAGES[(idx + 1) % LANGUAGES.len()].to_owned()
}

pub fn prev_lang(lang: &str) -> String {
    let idx = LANGUAGES
        .iter()
        .position(|&code| code.eq_ignore_ascii_case(lang))
        .unwrap_or(0);
    LANGUAGES[(idx + LANGUAGES.len() - 1) % LANGUAGES.len()].to_owned()
}

pub fn lang_label(lang: &str) -> &'static str {
    match lang {
        "zh-CN" => "简体中文 (zh-CN)",
        "zh-TW" => "繁體中文 (zh-TW)",
        "ja" => "日本語 (ja)",
        _ => "English (en)",
    }
}

pub fn lang_pill_label(lang: &str) -> &'static str {
    match lang {
        "zh-CN" => "[L] 简体中文",
        "zh-TW" => "[L] 繁體中文",
        "ja" => "[L] 日本語",
        _ => "[L] English",
    }
}

pub fn backdrop_label(backdrop: WorldBackdrop, lang: &str) -> &'static str {
    match backdrop {
        WorldBackdrop::WizardCity => pick(
            lang,
            "巫师城 · 乌鸦木",
            "巫師城 · 烏鴉木",
            "Wizard City",
            "ウィザードシティ",
        ),
        WorldBackdrop::Krokotopia => pick(
            lang,
            "克罗科托皮亚 · 沙漠",
            "克羅科托皮亞 · 沙漠",
            "Krokotopia",
            "クロコトピア",
        ),
        WorldBackdrop::Marleybone => pick(
            lang,
            "马利斯博恩 · 雾夜",
            "馬利斯博恩 · 霧夜",
            "Marleybone",
            "マーリーボーン",
        ),
        WorldBackdrop::MooShu => pick(
            lang,
            "木舒 · 樱花宝塔",
            "木舒 · 櫻花寶塔",
            "MooShu",
            "ムーシュー",
        ),
        WorldBackdrop::Dragonspyre => pick(
            lang,
            "龙脊山 · 火山废墟",
            "龍脊山 · 火山廢墟",
            "Dragonspyre",
            "ドラゴンスパイア",
        ),
    }
}

pub fn backdrop_landmark(backdrop: WorldBackdrop, lang: &str) -> &'static str {
    match backdrop {
        WorldBackdrop::WizardCity => pick(
            lang,
            "360° 乌鸦木星空 · 世界树巴特尔比 · 蓝金魔法灯柱",
            "360° 烏鴉木星空 · 世界樹巴特爾比 · 藍金魔法燈柱",
            "360° Ravenwood starry sky · Bartleby · Arcane lampposts",
            "360° レイヴンウッド星空 · 世界樹バートルビー",
        ),
        WorldBackdrop::Krokotopia => pick(
            lang,
            "360° 炽热沙漠夕阳 · 双大金字塔与方尖碑 · 烈焰火盆",
            "360° 熾熱沙漠夕陽 · 雙大金字塔與方尖碑 · 烈焰火盆",
            "360° Desert sunset · Twin pyramids & obelisks · Fire braziers",
            "360° 砂漠の夕陽 · 双子のピラミッドとオベリスク",
        ),
        WorldBackdrop::Marleybone => pick(
            lang,
            "360° 月夜雾都天际 · 维多利亚屋脊与大本钟 · 煤气路灯",
            "360° 月夜霧都天際 · 維多利亞屋脊與大本鐘 · 煤氣路燈",
            "360° Moonlit rooftops · Golden Big Ben clock · Gaslamps",
            "360° 霧夜の屋根並み · 黄金のビッグベン · ガス灯",
        ),
        WorldBackdrop::MooShu => pick(
            lang,
            "360° 绯红云霞黄昏 · 多层宝塔与飘落樱花 · 红漆灯笼",
            "360° 緋紅雲霞黃昏 · 多層寶塔與飄落櫻花 · 紅漆燈籠",
            "360° Crimson dusk · Pagodas & drifting cherry petals · Lanterns",
            "360° 茜色の黄昏 · 五重塔と舞い散る桜 · 赤提灯",
        ),
        WorldBackdrop::Dragonspyre => pick(
            lang,
            "360° 火山灰烬绯红天幕 · 破碎黑曜石尖塔 · 熔岩光柱",
            "360° 火山灰燼緋紅天幕 · 破碎黑曜石尖塔 · 熔岩光柱",
            "360° Volcanic ash sky · Shattered obsidian spires · Lava glow",
            "360° 火山灰の紅天 · 砕けた黒曜石尖塔 · 溶岩柱",
        ),
    }
}

pub fn is_cjk(lang: &str) -> bool {
    matches!(lang, "zh-CN" | "zh-TW" | "ja")
}

pub fn pick<'a>(lang: &str, zh_cn: &'a str, zh_tw: &'a str, en: &'a str, ja: &'a str) -> &'a str {
    match lang {
        "zh-CN" => zh_cn,
        "zh-TW" => zh_tw,
        "ja" => ja,
        _ => en,
    }
}

pub fn lookup<'a>(i18n: &'a I18nCatalog, lang: &str, key: &'a str) -> Option<&'a str> {
    let val = i18n.t(lang, key);
    if val != key { Some(val) } else { None }
}

pub fn tr(i18n: &I18nCatalog, lang: &str, key: &str) -> String {
    if let Some(found) = lookup(i18n, lang, key) {
        return clean_display_text(found);
    }
    let tail = key.rsplit('.').next().unwrap_or(key);
    humanize_slug(tail)
}

fn clean_display_text(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("地区 · 地区 · ") {
        return format!("地区 · {rest}");
    }
    if let Some(rest) = trimmed.strip_prefix("地區 · 地區 · ") {
        return format!("地區 · {rest}");
    }
    trimmed.to_owned()
}

pub fn humanize_slug(slug: &str) -> String {
    slug.split(['_', '-'])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn school_label(school: School, lang: &str) -> &'static str {
    match school {
        School::Fire => pick(lang, "火焰", "火焰", "Fire", "炎"),
        School::Ice => pick(lang, "寒冰", "寒冰", "Ice", "氷"),
        School::Storm => pick(lang, "风暴", "風暴", "Storm", "嵐"),
        School::Myth => pick(lang, "神话", "神話", "Myth", "神話"),
        School::Life => pick(lang, "生命", "生命", "Life", "生命"),
        School::Death => pick(lang, "死亡", "死亡", "Death", "死"),
        School::Balance => pick(lang, "平衡", "平衡", "Balance", "均衡"),
        _ => pick(lang, "通用", "通用", "Universal", "汎用"),
    }
}

pub fn school_short(school: School, lang: &str) -> &'static str {
    if is_cjk(lang) {
        match school {
            School::Fire => "火",
            School::Ice => "冰",
            School::Storm => "风",
            School::Myth => "神",
            School::Life => "生",
            School::Death => "死",
            School::Balance => "平",
            _ => "通",
        }
    } else {
        crate::theme::school_badge(school)
    }
}

pub fn theme_label(theme: ThemeId, lang: &str) -> &'static str {
    match theme {
        ThemeId::RavenwoodParchment => pick(
            lang,
            "乌鸦木羊皮卷",
            "烏鴉木羊皮卷",
            "Ravenwood Parchment",
            "レイヴンウッド羊皮紙",
        ),
        ThemeId::KrokotopiaGold => pick(
            lang,
            "克罗科托皮亚鎏金",
            "克羅科托皮亞鎏金",
            "Krokotopia Gold",
            "クロコトピア黄金",
        ),
        ThemeId::MarleyboneFog => pick(
            lang,
            "马利斯博恩迷雾",
            "馬利斯博恩迷霧",
            "Marleybone Fog",
            "マーリーボーン霧夜",
        ),
        ThemeId::MooshuJade => pick(
            lang,
            "木舒翡翠",
            "木舒翡翠",
            "MooShu Jade",
            "ムーシュー翡翠",
        ),
        ThemeId::DragonspyreEmber => pick(
            lang,
            "龙脊山余烬",
            "龍脊山餘燼",
            "Dragonspyre Ember",
            "ドラゴンスパイア熾火",
        ),
        ThemeId::SpiralMidnight => pick(
            lang,
            "螺旋星夜",
            "螺旋星夜",
            "Spiral Midnight",
            "スパイラル星夜",
        ),
        ThemeId::MonochromeA11y => pick(
            lang,
            "高对比单色无障碍",
            "高對比單色無障礙",
            "Monochrome High-Contrast",
            "モノクロ高コントラスト",
        ),
    }
}

pub fn speed_label(speed: Speed, lang: &str) -> &'static str {
    match speed {
        Speed::Normal => pick(lang, "标准", "標準", "Normal", "標準"),
        Speed::Fast => pick(lang, "快速", "快速", "Fast", "高速"),
        Speed::Instant => pick(lang, "即时", "即時", "Instant", "即時"),
    }
}

pub fn render_quality_label(quality: RenderQuality, lang: &str) -> &'static str {
    match quality {
        RenderQuality::Halfblock => pick(
            lang,
            "半块真彩 (1×2)",
            "半塊真彩 (1×2)",
            "Halfblock (1x2)",
            "ハーフブロック (1×2)",
        ),
        RenderQuality::Quadrant2x2 => pick(
            lang,
            "象限超清 (2×2)",
            "象限超清 (2×2)",
            "Quadrant HD (2x2)",
            "クアドラントHD (2×2)",
        ),
    }
}

pub fn difficulty_label(diff: AiDifficulty, lang: &str) -> &'static str {
    match diff {
        AiDifficulty::Apprentice => pick(lang, "学徒", "學徒", "Apprentice", "見習い"),
        AiDifficulty::Initiate => pick(lang, "进阶", "進階", "Initiate", "入門"),
        AiDifficulty::Adept => pick(lang, "精锐", "精銳", "Adept", "熟練"),
        AiDifficulty::Grandmaster => pick(lang, "大宗师", "大宗師", "Grandmaster", "達人"),
    }
}

pub fn source_label(source: SpellSourceKind, lang: &str) -> &'static str {
    match source {
        SpellSourceKind::Trained => pick(lang, "习得法术", "習得法術", "Trained", "習得呪文"),
        SpellSourceKind::TreasureCard => {
            pick(lang, "宝藏卡", "寶藏卡", "Treasure Card", "宝カード")
        }
        SpellSourceKind::ItemCard => pick(lang, "装备卡", "裝備卡", "Item Card", "装備カード"),
        SpellSourceKind::PetCard => pick(lang, "宠物卡", "寵物卡", "Pet Card", "ペット"),
    }
}

pub fn target_label(target: TargetKind, lang: &str) -> &'static str {
    match target {
        TargetKind::SingleEnemy => pick(lang, "单体敌方", "單體敵方", "Single Enemy", "敵単体"),
        TargetKind::AllEnemies => pick(lang, "全体敌方", "全體敵方", "All Enemies", "敵全体"),
        TargetKind::SingleAlly => pick(lang, "单体友方", "單體友方", "Single Ally", "味方単体"),
        TargetKind::AllAllies => pick(lang, "全体友方", "全體友方", "All Allies", "味方全体"),
        TargetKind::SelfOnly => pick(lang, "仅限自身", "僅限自身", "Self Only", "自分のみ"),
        TargetKind::OwnMinion => pick(lang, "己方随从", "己方隨從", "Own Minion", "自ミニオン"),
        TargetKind::GlobalField => pick(lang, "全场光环", "全場光環", "Global Field", "全体場"),
    }
}

pub fn spell_name(spell: &SpellDef, i18n: &I18nCatalog, lang: &str) -> String {
    if is_cjk(lang)
        && let Some(wand_school) = spell.slug.strip_prefix("item_wand_hit_")
    {
        let school = parse_school_slug(wand_school).unwrap_or(spell.school);
        return format!(
            "{}{}",
            school_label(school, lang),
            pick(lang, "法杖攻击", "法杖攻擊", "Wand Hit", "ワンド攻撃")
        );
    }
    if is_cjk(lang)
        && let Some(rest) = spell.slug.strip_prefix("item_")
        && rest.ends_with("_wand_strike")
    {
        return format!(
            "{}{}",
            school_label(spell.school, lang),
            pick(lang, "魔杖重击", "魔杖重擊", "Wand Strike", "ワンド強撃")
        );
    }
    let key = format!("spell.{}", spell.slug);
    if let Some(found) = lookup(i18n, lang, &key) {
        let cleaned = clean_display_text(found);
        if !cleaned.is_empty() && !cleaned.starts_with("spell.") {
            return cleaned;
        }
    }
    humanize_slug(&spell.slug)
}

pub fn spell_description(spell: &SpellDef, i18n: &I18nCatalog, lang: &str) -> String {
    let key = format!("spell.{}.description", spell.slug);
    if let Some(found) = lookup(i18n, lang, &key) {
        let cleaned = clean_display_text(found);
        if !cleaned.is_empty() && !cleaned.starts_with("spell.") {
            return cleaned;
        }
    }
    spell_compact_effect(spell, lang)
}

pub fn spell_compact_effect(spell: &SpellDef, lang: &str) -> String {
    let aoe = matches!(spell.target_kind, TargetKind::AllEnemies);
    let team_heal = matches!(spell.target_kind, TargetKind::AllAllies);
    let Some(first) = spell.effects.first() else {
        return target_label(spell.target_kind, lang).to_owned();
    };
    let s = school_short(spell.school, lang);
    match first {
        EffectAtom::Damage {
            min, max, per_pip, ..
        } => {
            let suffix = if aoe {
                pick(lang, "全", "全", " AOE", "全")
            } else {
                ""
            };
            if let Some(per) = per_pip {
                format!("{per}×X{suffix}")
            } else if min == max {
                format!("{}{min}{suffix}", pick(lang, "伤", "傷", "", "攻"))
            } else {
                format!("{}{min}-{max}{suffix}", pick(lang, "伤", "傷", "", "攻"))
            }
        }
        EffectAtom::Dot {
            initial_min,
            tick_total,
            per_pip_tick_total,
            ..
        } => {
            if let Some(per) = per_pip_tick_total {
                format!("{} {per}×X", pick(lang, "灼", "灼", "DoT", "継続"))
            } else if *initial_min > 0 {
                format!("{initial_min}+{tick_total}")
            } else {
                format!("{} {tick_total}", pick(lang, "持续", "持續", "DoT", "継続"))
            }
        }
        EffectAtom::Drain { min, max, .. } => {
            let suffix = if aoe {
                pick(lang, "全", "全", " AOE", "全")
            } else {
                ""
            };
            if min == max {
                format!("{}{min}{suffix}", pick(lang, "吸", "吸", "Drain ", "吸"))
            } else {
                format!(
                    "{}{min}-{max}{suffix}",
                    pick(lang, "吸", "吸", "Drain ", "吸")
                )
            }
        }
        EffectAtom::MultiHit { hits } => {
            let parts: Vec<String> = hits.iter().map(|(_, lo, _)| lo.to_string()).collect();
            format!(
                "{}{}",
                pick(lang, "连", "連", "Hit ", "連"),
                parts.join("+")
            )
        }
        EffectAtom::RandomSchoolDamage { min, max, .. } => {
            format!("{}{min}-{max}", pick(lang, "三系", "三系", "Rand ", "三系"))
        }
        EffectAtom::Heal { min, max } => {
            let suffix = if team_heal {
                pick(lang, "全", "全", " All", "全")
            } else {
                ""
            };
            if min == max {
                format!("{}+{min}{suffix}", pick(lang, "疗", "療", "Heal ", "癒"))
            } else {
                format!(
                    "{}+{min}-{max}{suffix}",
                    pick(lang, "疗", "療", "Heal ", "癒")
                )
            }
        }
        EffectAtom::Hot {
            initial,
            tick_total,
            ..
        } => format!(
            "{}+{initial}+{tick_total}",
            pick(lang, "愈", "癒", "HoT ", "癒")
        ),
        EffectAtom::SelfDamage { .. } => {
            if spell
                .effects
                .iter()
                .any(|e| matches!(e, EffectAtom::GainPipsSelf { .. }))
            {
                pick(lang, "自伤换豆", "自傷換豆", "Self->Pips", "自傷+豆").to_owned()
            } else if spell
                .effects
                .iter()
                .any(|e| matches!(e, EffectAtom::Heal { .. }))
            {
                pick(lang, "献祭治疗", "獻祭治療", "Sacrifice", "献身回復").to_owned()
            } else {
                pick(lang, "自伤挂刀", "自傷掛刀", "Pact Blade", "自傷強化").to_owned()
            }
        }
        EffectAtom::AddCharm {
            school,
            value_bp,
            kind,
            ..
        } => {
            let sc = school_short(*school, lang);
            let pct = value_bp / 100;
            match kind {
                CharmKind::DamageMod => {
                    if *value_bp >= 0 {
                        format!("{sc}{}+{pct}%", pick(lang, "刀", "刀", " Bld ", "刃"))
                    } else {
                        format!("{}{pct}%", pick(lang, "弱化", "弱化", "Weak ", "弱体"))
                    }
                }
                CharmKind::AccuracyMod => {
                    format!("{}{pct:+}%", pick(lang, "命中", "命中", "Acc ", "命中"))
                }
                CharmKind::OutgoingHealMod => {
                    format!("{}{pct:+}%", pick(lang, "疗强", "療強", "Heal ", "癒強"))
                }
            }
        }
        EffectAtom::AddWard {
            school,
            value_bp,
            kind,
            ..
        } => {
            let sc = school_short(*school, lang);
            let pct = value_bp / 100;
            match kind {
                WardKind::Trap => {
                    if *value_bp >= 7000 {
                        format!(
                            "{}+{pct}%",
                            pick(lang, "佯攻", "佯攻", "Feint ", "フェイント")
                        )
                    } else {
                        format!("{sc}{}+{pct}%", pick(lang, "陷", "陷", " Trap ", "罠"))
                    }
                }
                WardKind::Shield => {
                    format!("{sc}{}{pct}%", pick(lang, "盾", "盾", " Shd ", "盾"))
                }
                WardKind::IncomingHealMod => {
                    format!("{}{pct:+}%", pick(lang, "禁疗", "禁療", "Inf ", "回復減"))
                }
            }
        }
        EffectAtom::AddPrism { from, to } => format!(
            "{} {}→{}",
            pick(lang, "棱", "稜", "Prs", "稜"),
            school_short(*from, lang),
            school_short(*to, lang)
        ),
        EffectAtom::AddAbsorb { amount } => {
            format!("{}{amount}", pick(lang, "吸收", "吸收", "Abs ", "吸収"))
        }
        EffectAtom::AddDispel { school } => format!(
            "{}{}",
            pick(lang, "驱散", "驅散", "Disp ", "打消"),
            school_short(*school, lang)
        ),
        EffectAtom::AddStunBlock { charges } => {
            format!(
                "{}{charges}",
                pick(lang, "防晕×", "防暈×", "StunBlk ", "耐暈×")
            )
        }
        EffectAtom::ApplyStun { rounds } => {
            format!("{}{rounds}", pick(lang, "眩晕", "眩暈", "Stun ", "気絶"))
        }
        EffectAtom::SetGlobal {
            school,
            kind,
            value_bp,
        } => {
            let pct = value_bp / 100;
            let k = match kind {
                GlobalKind::DamageMod => pick(lang, "伤", "傷", "Dmg", "攻"),
                GlobalKind::HealMod => pick(lang, "疗", "療", "Heal", "癒"),
                GlobalKind::PowerPipChanceMod => pick(lang, "金豆", "金豆", "PP", "金豆"),
            };
            format!(
                "{} {}{k}{pct:+}%",
                pick(lang, "域", "域", "Fld", "場"),
                school_short(*school, lang)
            )
        }
        EffectAtom::CleanseCharms { count, .. } => {
            format!(
                "{}{count}",
                pick(lang, "净挂件×", "淨掛件×", "Cleanse ", "浄化×")
            )
        }
        EffectAtom::RemoveWards { count, .. } => {
            format!(
                "{}{count}",
                pick(lang, "破盾×", "破盾×", "Pierce ", "破盾×")
            )
        }
        EffectAtom::SummonMinion { .. } => {
            format!("{s}{}", pick(lang, "召唤", "召喚", " Minion", "召喚"))
        }
        EffectAtom::DismissOwnMinion => {
            pick(lang, "遣散随从", "遣散隨從", "Dismiss", "送還").to_owned()
        }
        EffectAtom::Reshuffle => {
            pick(lang, "重洗牌库", "重洗牌庫", "Reshuffle", "再シャッフル").to_owned()
        }
        EffectAtom::TransferPips { white_pips } | EffectAtom::GainPipsSelf { white_pips } => {
            format!(
                "+{white_pips}{}",
                pick(lang, "白豆", "白豆", " Pip", "白豆")
            )
        }
    }
}

pub fn pip_cost_short(cost: PipCost, lang: &str) -> String {
    match cost {
        PipCost::Fixed(n) => format!("{n}{}", pick(lang, "豆", "豆", "P", "豆")),
        PipCost::AllPips => format!("X{}", pick(lang, "豆", "豆", "P", "豆")),
    }
}

pub fn global_banner(global: &GlobalEffect, lang: &str) -> String {
    let sc = school_label(global.school, lang);
    let kind = match global.kind {
        GlobalKind::DamageMod => pick(lang, "伤害", "傷害", "Damage", "ダメージ"),
        GlobalKind::HealMod => pick(lang, "治疗", "治療", "Healing", "回復"),
        GlobalKind::PowerPipChanceMod => pick(lang, "金豆概率", "金豆機率", "Power Pip", "金豆率"),
    };
    let pct = global.value_bp / 100;
    format!(
        "{}: {sc}{kind} {pct:+}%",
        pick(
            lang,
            "全场光环",
            "全場光環",
            "GLOBAL FIELD",
            "全体フィールド"
        )
    )
}

pub fn coach_rating_label(rating: CoachRating, lang: &str) -> &'static str {
    match rating {
        CoachRating::Excellent => pick(lang, "卓越 (S)", "卓越 (S)", "Excellent (S)", "卓越 (S)"),
        CoachRating::Good => pick(lang, "良好 (A)", "良好 (A)", "Good (A)", "良好 (A)"),
        CoachRating::Mixed => pick(lang, "一般 (B)", "一般 (B)", "Mixed (B)", "普通 (B)"),
        CoachRating::NeedsWork => pick(
            lang,
            "需改进 (C)",
            "需改進 (C)",
            "Needs Work (C)",
            "要改善 (C)",
        ),
    }
}

pub fn coach_tag_label(tag: CoachTag, i18n: &I18nCatalog, lang: &str) -> String {
    let key = match tag {
        CoachTag::WastedHighMultiplierTrap => "coach.wasted_high_multiplier_trap",
        CoachTag::WrongLifoPrismOrder => "coach.wrong_lifo_prism_order",
        CoachTag::MissedPowerPipTempo => "coach.missed_power_pip_tempo",
        CoachTag::NoReshuffleDeckOut => "coach.no_reshuffle_deck_out",
        CoachTag::OverkillResourceWaste => "coach.overkill_resource_waste",
        CoachTag::BadFizzleRisk => "coach.bad_fizzle_risk",
        CoachTag::TeammateTrapCollision => "coach.teammate_trap_collision",
    };
    tr(i18n, lang, key)
}

pub fn damage_step_label(step: &str, lang: &str) -> String {
    match step {
        "base_rng" => pick(
            lang,
            "基础伤害区间",
            "基礎傷害區間",
            "Base damage roll",
            "基礎ダメージ",
        )
        .to_owned(),
        "gear_percent" => pick(
            lang,
            "装备伤害加成%",
            "裝備傷害加成%",
            "Gear damage %",
            "装備ダメージ%",
        )
        .to_owned(),
        "gear_flat" => pick(
            lang,
            "装备固定伤害",
            "裝備固定傷害",
            "Gear flat damage",
            "装備固定ダメージ",
        )
        .to_owned(),
        "charms_lifo" => pick(
            lang,
            "施法者刀/弱化 (LIFO)",
            "施法者刀/弱化 (LIFO)",
            "Caster charms (LIFO)",
            "詠唱者チャーム(LIFO)",
        )
        .to_owned(),
        "global" | "global_field" => pick(
            lang,
            "全场光环修正",
            "全場光環修正",
            "Global field",
            "全体場補正",
        )
        .to_owned(),
        "wards_lifo" => pick(
            lang,
            "目标盾/陷阱/棱镜 (LIFO)",
            "目標盾/陷阱/稜鏡 (LIFO)",
            "Target wards/prism (LIFO)",
            "目標ウォード/プリズム",
        )
        .to_owned(),
        "resistance" => pick(
            lang,
            "目标抗性与克制",
            "目標抗性與克制",
            "Target resist/boost",
            "目標耐性・弱点",
        )
        .to_owned(),
        "absorb" => pick(
            lang,
            "吸收盾抵扣",
            "吸收盾抵扣",
            "Absorb shield",
            "吸収シールド",
        )
        .to_owned(),
        "drain_bypasses_absorb" => pick(
            lang,
            "吸血穿透吸收盾",
            "吸血穿透吸收盾",
            "Drain bypasses absorb",
            "吸収盾貫通ドレイン",
        )
        .to_owned(),
        "dot" | "dot_ticks" => pick(
            lang,
            "持续伤害跳数",
            "持續傷害跳數",
            "DoT ticks",
            "継続ダメージ",
        )
        .to_owned(),
        "multi_hit_sequential_wards" => pick(
            lang,
            "多段打击依次破盾/触发陷阱",
            "多段打擊依次破盾/觸發陷阱",
            "Multi-hit sequential wards",
            "連続攻撃ウォード順次消費",
        )
        .to_owned(),
        other => other.replace('_', " "),
    }
}

pub fn seat_code(seat: SeatId) -> String {
    format!(
        "{}{}",
        if seat.team == TeamSide::Player {
            'A'
        } else {
            'B'
        },
        seat.slot + 1
    )
}

pub fn event_text(
    event: &ResolutionEvent,
    spells: &SpellCatalog,
    i18n: &I18nCatalog,
    lang: &str,
) -> String {
    use ResolutionEvent as E;
    let card = |id: SpellId| {
        spells
            .get(id)
            .map_or_else(|| format!("#{}", id.0), |s| spell_name(s, i18n, lang))
    };
    match event {
        E::RoundStarted => pick(
            lang,
            "── 回合结算开始 ──",
            "── 回合結算開始 ──",
            "-- Round resolution --",
            "── ラウンド解決開始 ──",
        )
        .to_owned(),
        E::CardDiscarded { seat, spell_id } => format!(
            "{} {} [{}]",
            seat_code(*seat),
            pick(lang, "弃置了", "棄置了", "discards", "捨てた"),
            card(*spell_id)
        ),
        E::TreasureCardDrawn { seat, spell_id } => format!(
            "{} {} [{}]",
            seat_code(*seat),
            pick(lang, "抽取宝藏卡", "抽取寶藏卡", "draws TC", "宝カード獲得"),
            card(*spell_id)
        ),
        E::Passed { seat } => format!(
            "{} {}",
            seat_code(*seat),
            pick(
                lang,
                "选择跳过本回合",
                "選擇跳過本回合",
                "passes the turn",
                "パスした"
            )
        ),
        E::SpellCast { seat, spell_id } => format!(
            "{} {} [{}]!",
            seat_code(*seat),
            pick(lang, "施放", "施放", "casts", "詠唱"),
            card(*spell_id)
        ),
        E::StunSkipped { seat } => format!(
            "{} {}",
            seat_code(*seat),
            pick(
                lang,
                "处于眩晕，无法行动",
                "處於眩暈，無法行動",
                "is stunned!",
                "気絶して行動不能"
            )
        ),
        E::SpellFizzled { seat } => format!(
            "{} {}",
            seat_code(*seat),
            pick(
                lang,
                "施法哑火!(0耗豆)",
                "施法啞火!(0耗豆)",
                "fizzled! (0 pips lost)",
                "不発!(豆消費なし)"
            )
        ),
        E::SpellDispelled { seat } => format!(
            "{} {}",
            seat_code(*seat),
            pick(
                lang,
                "法术被驱散!",
                "法術被驅散!",
                "was dispelled!",
                "打ち消された!"
            )
        ),
        E::Damage {
            source,
            target,
            amount,
        } => format!(
            "{} → {} {} -{amount} HP",
            seat_code(*source),
            seat_code(*target),
            pick(lang, "造成伤害", "造成傷害", "deals", "ダメージ")
        ),
        E::Healed {
            source,
            target,
            amount,
        } => format!(
            "{} → {} {} +{amount} HP",
            seat_code(*source),
            seat_code(*target),
            pick(lang, "恢复生命", "恢復生命", "heals", "回復")
        ),
        E::Finished(outcome) => match outcome {
            DuelOutcome::PlayerWin => {
                pick(lang, "▶ 决斗胜利!", "▶ 決鬥勝利!", "> Victory!", "> 勝利!")
            }
            DuelOutcome::EnemyWin => pick(lang, "▶ 决斗落败", "▶ 決鬥落敗", "> Defeat", "> 敗北"),
            DuelOutcome::Draw => pick(lang, "▶ 双方平局", "▶ 雙方平局", "> Draw", "> 引き分け"),
        }
        .to_owned(),
        E::OverTimeTick {
            source,
            target,
            amount,
            is_heal,
        } => format!(
            "{} → {} {} {}{amount}",
            seat_code(*source),
            seat_code(*target),
            if *is_heal {
                pick(lang, "持续治疗", "持續治療", "HoT", "継続回復")
            } else {
                pick(lang, "持续伤害", "持續傷害", "DoT", "継続傷")
            },
            if *is_heal { "+" } else { "-" }
        ),
        E::EffectAdded { target, kind } => format!(
            "{} {} {}",
            seat_code(*target),
            pick(lang, "获得", "獲得", "gains", "獲得"),
            hanging_kind_label(*kind, lang)
        ),
        E::EffectRemoved { target, kind } => format!(
            "{} {} {}",
            seat_code(*target),
            pick(lang, "移除", "移除", "loses", "解除"),
            hanging_kind_label(*kind, lang)
        ),
        E::MinionSummoned { owner, minion } => format!(
            "{} {} {}",
            seat_code(*owner),
            pick(lang, "召唤随从", "召喚隨從", "summons", "召喚"),
            seat_code(*minion)
        ),
        E::MinionDismissed { owner, minion } => format!(
            "{} {} {}",
            seat_code(*owner),
            pick(lang, "遣散随从", "遣散隨從", "dismisses", "送還"),
            seat_code(*minion)
        ),
    }
}

pub fn hanging_kind_label(kind: HangingEffectKind, lang: &str) -> &'static str {
    match kind {
        HangingEffectKind::Charm => pick(lang, "增伤刀", "增傷刀", "Blade", "ブレード"),
        HangingEffectKind::Trap => pick(lang, "陷阱", "陷阱", "Trap", "トラップ"),
        HangingEffectKind::Shield => pick(lang, "护盾", "護盾", "Shield", "シールド"),
        HangingEffectKind::Prism => pick(lang, "棱镜", "稜鏡", "Prism", "プリズム"),
        HangingEffectKind::Absorb => pick(lang, "吸收盾", "吸收盾", "Absorb", "吸収盾"),
        HangingEffectKind::Dispel => pick(lang, "驱散", "驅散", "Dispel", "打消"),
        HangingEffectKind::Accuracy => pick(lang, "命中修正", "命中修正", "Accuracy", "命中補正"),
        HangingEffectKind::HealModifier => {
            pick(lang, "治疗修正", "治療修正", "Heal Mod", "回復補正")
        }
        HangingEffectKind::StunBlock => pick(lang, "防晕护盾", "防暈護盾", "Stun Block", "耐気絶"),
    }
}

pub fn parse_school_slug(slug: &str) -> Option<School> {
    match slug.trim().to_ascii_lowercase().as_str() {
        "fire" => Some(School::Fire),
        "ice" => Some(School::Ice),
        "storm" => Some(School::Storm),
        "myth" => Some(School::Myth),
        "life" => Some(School::Life),
        "death" => Some(School::Death),
        "balance" => Some(School::Balance),
        "universal" => Some(School::Universal),
        _ => None,
    }
}
