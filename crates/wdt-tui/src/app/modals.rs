// SPDX-License-Identifier: GPL-3.0-only

use std::time::{Duration, Instant};

use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
};
use wdt_core::DuelOutcome;

use crate::{
    loc::pick,
    renderer::halfblock::{self, BorderStyle},
    sprites::SpriteStore,
    widgets::{
        button_bar::{Button, ButtonBar},
        centered_rect,
        hitmap::{Command, Target},
        row,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confirm {
    Pass,
    Discard(usize),
    Reshuffle,
}

impl Confirm {
    pub fn title(self, lang: &str) -> &'static str {
        match self {
            Self::Pass => pick(
                lang,
                "确认跳过回合",
                "確認跳過回合",
                "Confirm Pass",
                "パス確認",
            ),
            Self::Discard(_) => pick(
                lang,
                "确认弃置宝藏卡",
                "確認棄置寶藏卡",
                "Discard Treasure Card",
                "宝カード破棄確認",
            ),
            Self::Reshuffle => pick(
                lang,
                "确认施放重洗牌库",
                "確認施放重洗牌庫",
                "Confirm Reshuffle",
                "リシャッフル確認",
            ),
        }
    }

    pub fn prompt(self, lang: &str) -> &'static str {
        match self {
            Self::Pass => pick(
                lang,
                "确定本席跳过回合？按 Enter 或点击确认立即跳过。",
                "確定本席跳過回合？按 Enter 或點擊確認立即跳過。",
                "Pass this turn? Press Enter or click Confirm to pass.",
                "このターンをパスしますか？Enterまたはクリックで確定します。",
            ),
            Self::Discard(_) => pick(
                lang,
                "宝藏卡(TC)弃置后本场决斗无法洗回牌库，确定弃置？",
                "寶藏卡(TC)棄置後本場決鬥無法洗回牌庫，確定棄置？",
                "Spend this Treasure Card permanently for the rest of the duel?",
                "宝カード(TC)は破棄するとこの決闘中は戻りません。破棄しますか？",
            ),
            Self::Reshuffle => pick(
                lang,
                "重洗牌库将把弃牌堆洗回抽牌堆(不含宝藏卡与自身)，确认施放？",
                "重洗牌庫將把棄牌堆洗回抽牌堆(不含寶藏卡與自身)，確認施放？",
                "Confirm casting Reshuffle to recycle discard pile into draw pile?",
                "捨て札を山札へ戻します(TCと自身を除く)。詠唱しますか？",
            ),
        }
    }
}

#[derive(Clone, Debug)]
pub struct DuelResultState {
    pub outcome: DuelOutcome,
    pub mode_title: String,
    pub first_clear: bool,
    pub xp_gained: u64,
    pub gold_gained: u32,
    pub old_level: u8,
    pub new_level: u8,
    pub tp_gained: u8,
    pub unlocked_spells: Vec<String>,
    pub summary_note: Option<String>,
    pub has_next_stage: bool,
    pub next_label: Option<String>,
    pub button_focus: usize,
}

impl DuelResultState {
    pub fn shows_next_stage(&self) -> bool {
        self.outcome == DuelOutcome::PlayerWin && self.has_next_stage
    }

    pub fn button_count(&self) -> usize {
        if self.shows_next_stage() { 4 } else { 3 }
    }

    pub fn selected_command(&self) -> Command {
        if self.shows_next_stage() {
            match self.button_focus % 4 {
                0 => Command::NextStage,
                1 => Command::PlayAgain,
                2 => Command::CoachReview,
                _ => Command::Back,
            }
        } else {
            match self.button_focus % 3 {
                0 => Command::PlayAgain,
                1 => Command::CoachReview,
                _ => Command::Back,
            }
        }
    }
}

pub enum Modal {
    Confirm {
        kind: Confirm,
        started: Instant,
        focus_confirm: bool,
    },
    Pause {
        button_focus: usize,
    },
    DuelResult(DuelResultState),
    Text {
        title: String,
        lines: Vec<String>,
        scroll: usize,
    },
}

impl Modal {
    pub fn confirm(kind: Confirm, started: Instant) -> Self {
        Self::Confirm {
            kind,
            started,
            focus_confirm: true,
        }
    }

    pub fn text(title: impl Into<String>, lines: Vec<String>) -> Self {
        Self::Text {
            title: title.into(),
            lines,
            scroll: 0,
        }
    }

    pub fn held_pass(&self, now: Instant) -> bool {
        matches!(
            self,
            Self::Confirm {
                kind: Confirm::Pass,
                started,
                ..
            } if now.duration_since(*started) >= Duration::from_millis(600)
        )
    }
}

pub fn render(
    bar: &mut ButtonBar<'_>,
    area: Rect,
    modal: &Modal,
    sprites: &SpriteStore,
    lang: &str,
) {
    match modal {
        Modal::Confirm {
            kind,
            focus_confirm,
            ..
        } => {
            let rect = centered_rect(area, 62, 9);
            let inner = halfblock::draw_titled_box(
                bar.buffer,
                rect,
                kind.title(lang),
                BorderStyle::Double,
                bar.palette.accent,
                bar.palette.gold,
                bar.palette.panel,
            );
            if inner.is_empty() {
                return;
            }
            let wrapped = halfblock::wrap_lines(kind.prompt(lang), usize::from(inner.width));
            for (idx, line) in wrapped.iter().take(3).enumerate() {
                halfblock::centered(
                    bar.buffer,
                    row(inner, u16::try_from(idx + 1).unwrap_or(1)),
                    line,
                    Style::new().fg(bar.palette.text).bg(bar.palette.panel),
                );
            }
            let btn_row = Rect::new(inner.x, inner.bottom().saturating_sub(2), inner.width, 1);
            bar.row(
                btn_row,
                &[
                    Button {
                        target: Target::Command(Command::Confirm),
                        label: pick(
                            lang,
                            "[Enter] 确认",
                            "[Enter] 確認",
                            "[Enter] Confirm",
                            "[Enter] 確定",
                        ),
                        selected: *focus_confirm,
                        enabled: true,
                    },
                    Button {
                        target: Target::Command(Command::Cancel),
                        label: pick(
                            lang,
                            "[Esc] 取消",
                            "[Esc] 取消",
                            "[Esc] Cancel",
                            "[Esc] キャンセル",
                        ),
                        selected: !*focus_confirm,
                        enabled: true,
                    },
                ],
            );
        }
        Modal::Pause { button_focus } => {
            let rect = centered_rect(area, 52, 13);
            let inner = halfblock::draw_titled_box(
                bar.buffer,
                rect,
                pick(lang, "决斗暂停", "決鬥暫停", "DUEL PAUSED", "一時停止"),
                BorderStyle::Double,
                bar.palette.accent,
                bar.palette.gold,
                bar.palette.panel,
            );
            if inner.is_empty() {
                return;
            }
            let items = [
                (
                    Command::Cancel,
                    pick(lang, "继续决斗", "繼續決鬥", "Resume Duel", "決闘を再開"),
                ),
                (
                    Command::Theme,
                    pick(
                        lang,
                        "切换界面主题",
                        "切換介面主題",
                        "Cycle Theme",
                        "テーマ切替",
                    ),
                ),
                (
                    Command::Speed,
                    pick(
                        lang,
                        "切换结算速度",
                        "切換結算速度",
                        "Cycle Speed",
                        "速度切替",
                    ),
                ),
                (
                    Command::Back,
                    pick(
                        lang,
                        "撤退并返回上级",
                        "撤退並返回上級",
                        "Retreat & Exit Duel",
                        "撤退して戻る",
                    ),
                ),
            ];
            for (i, (cmd, label)) in items.iter().enumerate() {
                let y = 1 + u16::try_from(i).unwrap_or(0) * 2;
                if y < inner.height {
                    bar.put(
                        row(inner, y),
                        Button {
                            target: Target::Command(*cmd),
                            label,
                            selected: *button_focus == i,
                            enabled: true,
                        },
                    );
                }
            }
        }
        Modal::DuelResult(res) => {
            let modal_h = if area.height >= 24 {
                18
            } else {
                area.height.saturating_sub(2).max(11)
            };
            let modal_w = if res.shows_next_stage() { 76 } else { 70 };
            let rect = centered_rect(area, modal_w, modal_h);
            let (banner_title, border_fg) = match res.outcome {
                DuelOutcome::PlayerWin => (
                    pick(
                        lang,
                        "决斗胜利 · VICTORY",
                        "決鬥勝利 · VICTORY",
                        "VICTORY · DUEL WON",
                        "決闘勝利 · VICTORY",
                    ),
                    bar.palette.gold,
                ),
                DuelOutcome::EnemyWin => (
                    pick(
                        lang,
                        "决斗落败 · DEFEAT",
                        "決鬥落敗 · DEFEAT",
                        "DEFEAT · TRY AGAIN",
                        "決闘敗北 · DEFEAT",
                    ),
                    bar.palette.danger,
                ),
                DuelOutcome::Draw => (
                    pick(
                        lang,
                        "双方平局 · DRAW",
                        "雙方平局 · DRAW",
                        "DRAW · STALEMATE",
                        "引き分け · DRAW",
                    ),
                    bar.palette.accent,
                ),
            };
            let inner = halfblock::draw_titled_box(
                bar.buffer,
                rect,
                banner_title,
                BorderStyle::Double,
                border_fg,
                border_fg,
                bar.palette.panel,
            );
            if inner.is_empty() {
                return;
            }
            let show_trophy =
                res.outcome == DuelOutcome::PlayerWin && inner.width >= 48 && inner.height >= 12;
            let text_area = if show_trophy {
                if let Some(raster) = sprites.get("ui/trophy.px").and_then(|s| s.layer(16, 20)) {
                    halfblock::draw(
                        bar.buffer,
                        Rect::new(inner.x + 1, inner.y + 1, 16, 10),
                        raster,
                        bar.palette.panel,
                    );
                }
                Rect::new(
                    inner.x + 19,
                    inner.y,
                    inner.width.saturating_sub(19),
                    inner.height.saturating_sub(3),
                )
            } else {
                Rect::new(
                    inner.x,
                    inner.y,
                    inner.width,
                    inner.height.saturating_sub(3),
                )
            };

            let mut lines: Vec<(String, Style)> = Vec::new();
            lines.push((
                res.mode_title.clone(),
                Style::new()
                    .fg(bar.palette.accent)
                    .bg(bar.palette.panel)
                    .add_modifier(Modifier::BOLD),
            ));
            if res.xp_gained > 0 || res.gold_gained > 0 {
                let tag = if res.first_clear {
                    pick(lang, "首通奖励", "首通獎勵", "First Clear", "初回報酬")
                } else {
                    pick(lang, "战利品", "戰利品", "Spoils", "報酬")
                };
                lines.push((
                    format!(
                        "{tag}:  +{} XP   +{} {}",
                        res.xp_gained,
                        res.gold_gained,
                        pick(lang, "金币", "金幣", "Gold", "ゴールド")
                    ),
                    Style::new()
                        .fg(bar.palette.gold)
                        .bg(bar.palette.panel)
                        .add_modifier(Modifier::BOLD),
                ));
            }
            if res.new_level > res.old_level {
                lines.push((
                    format!(
                        "{}: Lv {} → Lv {}  (+{} {})",
                        pick(lang, "等级提升!", "等級提升!", "LEVEL UP!", "レベルアップ!"),
                        res.old_level,
                        res.new_level,
                        res.tp_gained,
                        pick(lang, "训练点", "訓練點", "TP", "訓練点")
                    ),
                    Style::new()
                        .fg(bar.palette.success)
                        .bg(bar.palette.panel)
                        .add_modifier(Modifier::BOLD),
                ));
            }
            if !res.unlocked_spells.is_empty() {
                lines.push((
                    format!(
                        "{}: {}",
                        pick(
                            lang,
                            "习得/奖励法术",
                            "習得/獎勵法術",
                            "Spells Earned",
                            "獲得呪文"
                        ),
                        res.unlocked_spells.join(" · ")
                    ),
                    Style::new().fg(bar.palette.item_blue).bg(bar.palette.panel),
                ));
            }
            if let Some(note) = &res.summary_note {
                for wrapped in halfblock::wrap_lines(note, usize::from(text_area.width)) {
                    lines.push((
                        wrapped,
                        Style::new().fg(bar.palette.text).bg(bar.palette.panel),
                    ));
                }
            }

            for (i, (line, style)) in lines.iter().enumerate() {
                let y = 1 + u16::try_from(i).unwrap_or(0);
                if y >= text_area.height {
                    break;
                }
                halfblock::text(bar.buffer, row(text_area, y), line, *style);
            }

            let btn_h = if inner.height >= 12 { 3 } else { 1 };
            let btn_y = inner.bottom().saturating_sub(btn_h);
            let btn_area = Rect::new(inner.x, btn_y, inner.width, btn_h);
            let compact = inner.width < 58;
            if res.shows_next_stage() {
                let default_next = if compact {
                    pick(lang, "下一关", "下一關", "Next", "次へ")
                } else {
                    pick(lang, "▸ 下一关", "▸ 下一關", "▸ Next Stage", "▸ 次の戦")
                };
                let next_lbl = res.next_label.as_deref().unwrap_or(default_next);
                let replay_lbl = if compact {
                    pick(lang, "重打", "重打", "Retry", "再戦")
                } else {
                    pick(lang, "再来一战", "再來一戰", "Play Again", "もう一度戦う")
                };
                let coach_lbl = if compact {
                    pick(lang, "复盘", "復盤", "Coach", "分析")
                } else {
                    pick(
                        lang,
                        "赛后AI复盘",
                        "賽後AI復盤",
                        "AI Coach Review",
                        "AIコーチ分析",
                    )
                };
                let back_lbl = pick(lang, "返回", "返回", "Return", "戻る");
                bar.row_equal(
                    btn_area,
                    &[
                        Button {
                            target: Target::Command(Command::NextStage),
                            label: next_lbl,
                            selected: res.button_focus == 0,
                            enabled: true,
                        },
                        Button {
                            target: Target::Command(Command::PlayAgain),
                            label: replay_lbl,
                            selected: res.button_focus == 1,
                            enabled: true,
                        },
                        Button {
                            target: Target::Command(Command::CoachReview),
                            label: coach_lbl,
                            selected: res.button_focus == 2,
                            enabled: true,
                        },
                        Button {
                            target: Target::Command(Command::Back),
                            label: back_lbl,
                            selected: res.button_focus == 3,
                            enabled: true,
                        },
                    ],
                );
            } else {
                bar.row_equal(
                    btn_area,
                    &[
                        Button {
                            target: Target::Command(Command::PlayAgain),
                            label: pick(lang, "再来一战", "再來一戰", "Play Again", "もう一度戦う"),
                            selected: res.button_focus == 0,
                            enabled: true,
                        },
                        Button {
                            target: Target::Command(Command::CoachReview),
                            label: pick(
                                lang,
                                "赛后AI复盘",
                                "賽後AI復盤",
                                "AI Coach Review",
                                "AIコーチ分析",
                            ),
                            selected: res.button_focus == 1,
                            enabled: true,
                        },
                        Button {
                            target: Target::Command(Command::Back),
                            label: pick(lang, "返回", "返回", "Return", "戻る"),
                            selected: res.button_focus == 2,
                            enabled: true,
                        },
                    ],
                );
            }
        }
        Modal::Text {
            title,
            lines,
            scroll,
        } => {
            let rect = centered_rect(area, 66, area.height.saturating_sub(4).clamp(10, 22));
            let inner = halfblock::draw_titled_box(
                bar.buffer,
                rect,
                title,
                BorderStyle::Double,
                bar.palette.accent,
                bar.palette.gold,
                bar.palette.panel,
            );
            if inner.is_empty() {
                return;
            }
            let body_h = usize::from(inner.height.saturating_sub(2));
            for (idx, line) in lines.iter().skip(*scroll).take(body_h).enumerate() {
                halfblock::text(
                    bar.buffer,
                    row(inner, u16::try_from(idx).unwrap_or(0)),
                    line,
                    Style::new().fg(bar.palette.text).bg(bar.palette.panel),
                );
            }
            let btn_row = Rect::new(inner.x, inner.bottom().saturating_sub(1), inner.width, 1);
            bar.row(
                btn_row,
                &[Button {
                    target: Target::Command(Command::Cancel),
                    label: pick(
                        lang,
                        "[Esc/Enter] 关闭",
                        "[Esc/Enter] 關閉",
                        "[Esc/Enter] Close",
                        "[Esc/Enter] 閉じる",
                    ),
                    selected: true,
                    enabled: true,
                }],
            );
        }
    }
}
