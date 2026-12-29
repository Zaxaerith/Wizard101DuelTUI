// SPDX-License-Identifier: GPL-3.0-only

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
};

use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
};
use wdt_ai::{CoachReport, SearchConfig, scan_duel_coach};
use wdt_core::{CoreError, ReplayRecord};
use wdt_model::{GearCatalog, I18nCatalog, PuzzleCatalog, SpellCatalog, TutorialCatalog};

use crate::{
    loc::{coach_rating_label, coach_tag_label, event_text, pick, tr},
    renderer::halfblock::{self, BorderStyle},
    storage::Progress,
    widgets::{
        button_bar::{Button, ButtonBar},
        equal_slots,
        hitmap::{Command, Target},
        row,
    },
};

pub struct CoachWorker {
    cancel: Arc<AtomicBool>,
    rx: Receiver<Result<CoachReport, CoreError>>,
}

impl CoachWorker {
    pub fn spawn(record: ReplayRecord, spells: Arc<SpellCatalog>, gear: GearCatalog) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_bg = Arc::clone(&cancel);
        let (tx, rx) = mpsc::channel();
        let _ = thread::Builder::new()
            .name("wdt-coach".into())
            .spawn(move || {
                let res =
                    scan_duel_coach(&record, &spells, &gear, SearchConfig::default(), &cancel_bg);
                let _ = tx.send(res);
            });
        Self { cancel, rx }
    }

    pub fn try_finish(&self) -> Option<Result<CoachReport, CoreError>> {
        match self.rx.try_recv() {
            Ok(res) => Some(res),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(CoreError::NotImplemented)),
        }
    }
}

impl Drop for CoachWorker {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub struct WorkshopState {
    pub sub_tab: usize, // 0 = Puzzles, 1 = Tutorials, 2 = Replays & Coach
    pub selection: usize,
    pub replay_files: Vec<String>,
    pub loaded_replay: Option<ReplayRecord>,
    pub replay_cursor: usize,
    pub coach_report: Option<CoachReport>,
    pub coach_error: Option<String>,
    pub coach_worker: Option<CoachWorker>,
}

impl WorkshopState {
    pub fn poll_coach(&mut self) {
        if let Some(worker) = &self.coach_worker
            && let Some(result) = worker.try_finish()
        {
            self.coach_worker = None;
            match result {
                Ok(report) => {
                    self.coach_report = Some(report);
                    self.coach_error = None;
                }
                Err(err) => {
                    self.coach_error = Some(err.to_string());
                }
            }
        }
    }
}

pub struct WorkshopView<'a> {
    pub state: &'a WorkshopState,
    pub puzzles: &'a PuzzleCatalog,
    pub tutorials: &'a TutorialCatalog,
    pub spells: &'a SpellCatalog,
    pub progress: &'a Progress,
    pub i18n: &'a I18nCatalog,
    pub lang: &'a str,
    pub focus: Target,
}

pub fn render(bar: &mut ButtonBar<'_>, area: Rect, view: WorkshopView<'_>) {
    let top_y = if area.height >= 26 { 3 } else { 1 };
    // Sub-tabs row inside Workshop
    let sub_labels = [
        pick(
            view.lang,
            "战术残局 (20关)",
            "戰術殘局 (20關)",
            "Tactical Puzzles (20)",
            "戦術パズル (20)",
        ),
        pick(
            view.lang,
            "实战教学 (5课)",
            "實戰教學 (5課)",
            "Interactive Tutorials (5)",
            "実践チュートリアル (5)",
        ),
        pick(
            view.lang,
            "录像回放与AI教练",
            "錄像回放與AI教練",
            "Replays & AI Coach",
            "リプレイ＆AIコーチ",
        ),
    ];
    let sub_bar = Rect::new(area.x + 2, area.y + top_y, area.width.saturating_sub(4), 1);
    for (i, rect) in equal_slots(sub_bar, 3).into_iter().enumerate() {
        bar.put(
            Rect::new(rect.x, rect.y, rect.width.saturating_sub(1).max(1), 1),
            Button {
                target: Target::Button(i),
                label: sub_labels[i],
                selected: i == view.state.sub_tab % 3,
                enabled: true,
            },
        );
    }

    let body = Rect::new(
        area.x + 1,
        area.y + top_y + 1,
        area.width.saturating_sub(2),
        area.height.saturating_sub(top_y + 2),
    );
    if body.is_empty() {
        return;
    }
    let left_w = body.width.saturating_mul(44) / 100;
    let left_box = Rect::new(body.x, body.y, left_w, body.height);
    let right_box = Rect::new(
        body.x + left_w + 1,
        body.y,
        body.width.saturating_sub(left_w + 1),
        body.height,
    );

    match view.state.sub_tab % 3 {
        0 => render_puzzles(bar, left_box, right_box, &view),
        1 => render_tutorials(bar, left_box, right_box, &view),
        _ => render_replays(bar, left_box, right_box, &view),
    }

    let footer = if view.state.sub_tab % 3 == 2 {
        pick(
            view.lang,
            "↑/↓ 选择录像 · ←/→ 切换子工坊 · [ / ] 或 Q/E 步进回放 · Enter 运行AI复盘 · Esc 返回",
            "↑/↓ 選擇錄像 · ←/→ 切換子工坊 · [ / ] 或 Q/E 步進回放 · Enter 運行AI復盤 · Esc 返回",
            "Up/Down: replay · Left/Right: sub-tab · [ / ] or Q/E: step · Enter: AI Coach · Esc: back",
            "↑/↓ 選択 · ←/→ タブ切替 · [ / ] または Q/E 再生歩進 · Enter 分析 · Esc 戻る",
        )
    } else {
        pick(
            view.lang,
            "↑/↓ 选择条目 · ←/→ 切换子工坊 · PgUp/PgDn 翻页 · Enter 启动挑战 · Tab 切主栏 · Esc 返回",
            "↑/↓ 選擇條目 · ←/→ 切換子工坊 · PgUp/PgDn 翻頁 · Enter 啟動挑戰 · Tab 切主欄 · Esc 返回",
            "Up/Down: select · Left/Right: sub-tab · PgUp/PgDn: page · Enter: launch · Esc: back",
            "↑/↓ 選択 · ←/→ タブ切替 · PgUp/PgDn 頁送 · Enter 開始 · Esc 戻る",
        )
    };
    halfblock::centered(
        bar.buffer,
        row(area, area.height.saturating_sub(1)),
        footer,
        Style::new()
            .fg(bar.palette.muted)
            .bg(bar.palette.background),
    );
}

fn render_puzzles(
    bar: &mut ButtonBar<'_>,
    left_box: Rect,
    right_box: Rect,
    view: &WorkshopView<'_>,
) {
    let solved = view.progress.completed_puzzles.len();
    let list_inner = halfblock::draw_titled_box(
        bar.buffer,
        left_box,
        &format!(
            "{} ({solved}/{})",
            pick(
                view.lang,
                "战术残局列表",
                "戰術殘局列表",
                "PUZZLE LIST",
                "パズル一覧"
            ),
            view.puzzles.puzzles.len()
        ),
        BorderStyle::Rounded,
        bar.palette.border,
        bar.palette.gold,
        bar.palette.panel,
    );
    let sel = view
        .state
        .selection
        .min(view.puzzles.puzzles.len().saturating_sub(1));
    let vis = usize::from(list_inner.height);
    let offset = sel.saturating_sub(vis.saturating_sub(2));
    for (vi, (idx, puzzle)) in view
        .puzzles
        .puzzles
        .iter()
        .enumerate()
        .skip(offset)
        .take(vis)
        .enumerate()
    {
        let done = view.progress.completed_puzzles.contains(&puzzle.id);
        let mark = if done {
            pick(view.lang, "[● 已破]", "[● 已破]", "[● Solved]", "[● 解決]")
        } else {
            pick(view.lang, "[▸ 挑战]", "[▸ 挑戰]", "[▸ Play]", "[▸ 挑戦]")
        };
        let label = format!(
            "{:02}. {} {mark}",
            idx + 1,
            tr(view.i18n, view.lang, &puzzle.title_key)
        );
        bar.put_list_row(
            row(list_inner, u16::try_from(vi).unwrap_or(0)),
            Button {
                target: Target::Menu(idx),
                label: &label,
                selected: idx == sel || view.focus == Target::Menu(idx),
                enabled: true,
            },
        );
    }

    let preview_idx = match bar.hover {
        Some(Target::Menu(i)) if i < view.puzzles.puzzles.len() => i,
        _ => sel,
    };
    let right_inner = halfblock::draw_titled_box(
        bar.buffer,
        right_box,
        pick(
            view.lang,
            "残局详情与提示",
            "殘局詳情與提示",
            "PUZZLE BRIEFING",
            "パズル概要",
        ),
        BorderStyle::Rounded,
        bar.palette.border,
        bar.palette.accent,
        bar.palette.panel,
    );
    if let Some(puzzle) = view.puzzles.puzzles.get(preview_idx) {
        let mut y = 1u16;
        halfblock::centered(
            bar.buffer,
            row(right_inner, y),
            &tr(view.i18n, view.lang, &puzzle.title_key),
            Style::new()
                .fg(bar.palette.gold)
                .bg(bar.palette.panel)
                .add_modifier(Modifier::BOLD),
        );
        y += 2;
        let meta = format!(
            "{}: {}   |   {}: {} {}   |   {}",
            pick(view.lang, "回合上限", "回合上限", "Max Rounds", "制限R"),
            puzzle.max_rounds.max(1),
            pick(view.lang, "关键手数", "關鍵手數", "Key Spells", "解手数"),
            puzzle.solution_spell_ids.len(),
            pick(view.lang, "张", "張", "card(s)", "枚"),
            if view.progress.completed_puzzles.contains(&puzzle.id) {
                pick(view.lang, "已破解", "已破解", "Solved", "解決済")
            } else {
                pick(view.lang, "未破解", "未破解", "Unsolved", "未解決")
            }
        );
        halfblock::text(
            bar.buffer,
            row(right_inner, y),
            &meta,
            Style::new().fg(bar.palette.accent).bg(bar.palette.panel),
        );
        y += 2;
        let hint = tr(view.i18n, view.lang, &puzzle.description_key);
        for line in halfblock::wrap_lines(&hint, usize::from(right_inner.width)) {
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
        let btn_h = if right_inner.height >= 12 { 3 } else { 1 };
        let btn_area = Rect::new(
            right_inner.x + 2.min(right_inner.width / 8),
            right_inner.bottom().saturating_sub(btn_h),
            right_inner
                .width
                .saturating_sub(4.min(right_inner.width / 4)),
            btn_h,
        );
        bar.put(
            btn_area,
            Button {
                target: Target::Command(Command::StartBattle),
                label: pick(
                    view.lang,
                    "▸ 启动残局实战挑战",
                    "▸ 啟動殘局實戰挑戰",
                    "▸ Launch Tactical Puzzle",
                    "▸ パズル決闘を開始",
                ),
                selected: true,
                enabled: true,
            },
        );
    }
}

fn render_tutorials(
    bar: &mut ButtonBar<'_>,
    left_box: Rect,
    right_box: Rect,
    view: &WorkshopView<'_>,
) {
    let list_inner = halfblock::draw_titled_box(
        bar.buffer,
        left_box,
        pick(
            view.lang,
            "乌鸦木学院实战课程",
            "烏鴉木學院實戰課程",
            "ACADEMY TUTORIALS",
            "学院チュートリアル",
        ),
        BorderStyle::Rounded,
        bar.palette.border,
        bar.palette.gold,
        bar.palette.panel,
    );
    let sel = view
        .state
        .selection
        .min(view.tutorials.lessons.len().saturating_sub(1));
    for (idx, lesson) in view.tutorials.lessons.iter().enumerate() {
        let done = view.progress.completed_tutorials.contains(&lesson.id);
        let mark = if done {
            pick(
                view.lang,
                "[● 已修完]",
                "[● 已修完]",
                "[● Done]",
                "[● 修了]",
            )
        } else {
            pick(view.lang, "[▸ 演练]", "[▸ 演練]", "[▸ Drill]", "[▸ 演習]")
        };
        let label = format!(
            "{:02}. {} ({}) {mark}",
            idx + 1,
            tr(view.i18n, view.lang, &lesson.title_key),
            lesson.drills.len().max(lesson.drill_ids.len())
        );
        if idx < usize::from(list_inner.height) {
            bar.put_list_row(
                row(list_inner, u16::try_from(idx).unwrap_or(0)),
                Button {
                    target: Target::Menu(idx),
                    label: &label,
                    selected: idx == sel || view.focus == Target::Menu(idx),
                    enabled: true,
                },
            );
        }
    }

    let preview_idx = match bar.hover {
        Some(Target::Menu(i)) if i < view.tutorials.lessons.len() => i,
        _ => sel,
    };
    let right_inner = halfblock::draw_titled_box(
        bar.buffer,
        right_box,
        pick(
            view.lang,
            "课程说明与演练要点",
            "課程說明與演練要點",
            "LESSON GUIDE",
            "講座ガイド",
        ),
        BorderStyle::Rounded,
        bar.palette.border,
        bar.palette.accent,
        bar.palette.panel,
    );
    if let Some(lesson) = view.tutorials.lessons.get(preview_idx) {
        let mut y = 1u16;
        halfblock::centered(
            bar.buffer,
            row(right_inner, y),
            &tr(view.i18n, view.lang, &lesson.title_key),
            Style::new()
                .fg(bar.palette.gold)
                .bg(bar.palette.panel)
                .add_modifier(Modifier::BOLD),
        );
        y += 2;
        if !lesson.description_key.is_empty() {
            let desc = tr(view.i18n, view.lang, &lesson.description_key);
            for line in halfblock::wrap_lines(&desc, usize::from(right_inner.width))
                .into_iter()
                .take(2)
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
            y += 1;
        }
        for (i, drill) in lesson.drills.iter().enumerate() {
            if y >= right_inner.height.saturating_sub(4) {
                break;
            }
            let text = format!(
                "  {}. {}",
                i + 1,
                tr(view.i18n, view.lang, &drill.instruction_key)
            );
            halfblock::text(
                bar.buffer,
                row(right_inner, y),
                &text,
                Style::new().fg(bar.palette.muted).bg(bar.palette.panel),
            );
            y += 1;
        }
        let btn_h = if right_inner.height >= 12 { 3 } else { 1 };
        let btn_area = Rect::new(
            right_inner.x + 2.min(right_inner.width / 8),
            right_inner.bottom().saturating_sub(btn_h),
            right_inner
                .width
                .saturating_sub(4.min(right_inner.width / 4)),
            btn_h,
        );
        bar.put(
            btn_area,
            Button {
                target: Target::Command(Command::StartBattle),
                label: pick(
                    view.lang,
                    "▸ 启动互动实战演练",
                    "▸ 啟動互動實戰演練",
                    "▸ Start Guided Drill",
                    "▸ 実践演習を開始",
                ),
                selected: true,
                enabled: true,
            },
        );
    }
}

fn render_replays(
    bar: &mut ButtonBar<'_>,
    left_box: Rect,
    right_box: Rect,
    view: &WorkshopView<'_>,
) {
    let list_inner = halfblock::draw_titled_box(
        bar.buffer,
        left_box,
        &format!(
            "{} ({})",
            pick(
                view.lang,
                "已存档决斗录像",
                "已存檔決鬥錄像",
                "SAVED REPLAYS",
                "保存リプレイ"
            ),
            view.state.replay_files.len()
        ),
        BorderStyle::Rounded,
        bar.palette.border,
        bar.palette.gold,
        bar.palette.panel,
    );
    if view.state.replay_files.is_empty() {
        halfblock::centered(
            bar.buffer,
            row(list_inner, 2),
            pick(
                view.lang,
                "暂无录像，完成任意一场决斗将自动保存。",
                "暫無錄像，完成任意一場決鬥將自動保存。",
                "No replays yet. Complete any duel to save one.",
                "リプレイはまだありません。決闘後に自動保存されます。",
            ),
            Style::new().fg(bar.palette.muted).bg(bar.palette.panel),
        );
    } else {
        let sel = view
            .state
            .selection
            .min(view.state.replay_files.len().saturating_sub(1));
        let vis = usize::from(list_inner.height);
        let offset = sel.saturating_sub(vis.saturating_sub(2));
        for (vi, (idx, path)) in view
            .state
            .replay_files
            .iter()
            .enumerate()
            .skip(offset)
            .take(vis)
            .enumerate()
        {
            let short = path.strip_prefix("replays/").unwrap_or(path);
            let label = format!("{:02}. {short}", idx + 1);
            bar.put_list_row(
                row(list_inner, u16::try_from(vi).unwrap_or(0)),
                Button {
                    target: Target::Menu(idx),
                    label: &label,
                    selected: idx == sel || view.focus == Target::Menu(idx),
                    enabled: true,
                },
            );
        }
    }

    let right_inner = halfblock::draw_titled_box(
        bar.buffer,
        right_box,
        pick(
            view.lang,
            "逐回合复盘与 AI 教练诊断",
            "逐回合復盤與 AI 教練診斷",
            "REPLAY VIEWER & AI COACH",
            "リプレイ＆AIコーチ診断",
        ),
        BorderStyle::Rounded,
        bar.palette.border,
        bar.palette.accent,
        bar.palette.panel,
    );
    let mut y = 0u16;
    if let Some(record) = &view.state.loaded_replay {
        let total = record.events.len();
        let cur = view.state.replay_cursor.min(total);
        halfblock::text(
            bar.buffer,
            row(right_inner, y),
            &format!(
                "{}: {} {}  ·  {}: {cur}/{total}",
                pick(view.lang, "总计决策", "總計決策", "Plans", "計画"),
                record.plans.len(),
                pick(view.lang, "条", "條", "", "件"),
                pick(
                    view.lang,
                    "当前事件步进",
                    "當前事件步進",
                    "Event Step",
                    "再生位置"
                )
            ),
            Style::new()
                .fg(bar.palette.accent)
                .bg(bar.palette.panel)
                .add_modifier(Modifier::BOLD),
        );
        y += 1;

        let log_rows = right_inner.height.saturating_sub(10).clamp(3, 8);
        let start = cur.saturating_sub(usize::from(log_rows));
        for ev in record.events.iter().skip(start).take(usize::from(log_rows)) {
            if y >= right_inner.height.saturating_sub(7) {
                break;
            }
            let line = format!("  {}", event_text(ev, view.spells, view.i18n, view.lang));
            halfblock::text(
                bar.buffer,
                row(right_inner, y),
                &line,
                Style::new().fg(bar.palette.text).bg(bar.palette.panel),
            );
            y += 1;
        }

        if y < right_inner.height.saturating_sub(5) {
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

        // Coach Status / Report Section
        if view.state.coach_worker.is_some() {
            halfblock::text(
                bar.buffer,
                row(right_inner, y),
                pick(
                    view.lang,
                    "▸ AI 教练正在后台分析全部回合决策…",
                    "▸ AI 教練正在後台分析全部回合決策…",
                    "▸ AI Coach analyzing replay in background…",
                    "▸ AIコーチがバックグラウンドで解析中…",
                ),
                Style::new().fg(bar.palette.gold).bg(bar.palette.panel),
            );
        } else if let Some(report) = &view.state.coach_report {
            let pct = report.plan_accuracy_bp / 100;
            halfblock::text(
                bar.buffer,
                row(right_inner, y),
                &format!(
                    "{}: {}   |   {}: {pct}%   |   {}: {}",
                    pick(view.lang, "教练评级", "教練評級", "Coach Rating", "評価"),
                    coach_rating_label(report.rating, view.lang),
                    pick(view.lang, "执行吻合度", "執行吻合度", "Accuracy", "精度"),
                    pick(view.lang, "审查决策", "審查決策", "Reviewed", "審査数"),
                    report.plans_reviewed
                ),
                Style::new()
                    .fg(bar.palette.gold)
                    .bg(bar.palette.panel)
                    .add_modifier(Modifier::BOLD),
            );
            y += 1;
            if report.tags.is_empty() {
                if y < right_inner.height.saturating_sub(2) {
                    halfblock::text(
                        bar.buffer,
                        row(right_inner, y),
                        pick(
                            view.lang,
                            "● 未检测到 7 类 Wizard101 常见战术失误！",
                            "● 未檢測到 7 類 Wizard101 常見戰術失誤！",
                            "● Zero Wizard101 tactical mistake tags detected!",
                            "● 7種の戦術ミスは検出されませんでした！",
                        ),
                        Style::new().fg(bar.palette.success).bg(bar.palette.panel),
                    );
                }
            } else {
                for tag in &report.tags {
                    if y >= right_inner.height.saturating_sub(2) {
                        break;
                    }
                    halfblock::text(
                        bar.buffer,
                        row(right_inner, y),
                        &format!("  × {}", coach_tag_label(*tag, view.i18n, view.lang)),
                        Style::new().fg(bar.palette.danger).bg(bar.palette.panel),
                    );
                    y += 1;
                }
            }
        } else if let Some(err) = &view.state.coach_error {
            halfblock::text(
                bar.buffer,
                row(right_inner, y),
                &format!("× {err}"),
                Style::new().fg(bar.palette.danger).bg(bar.palette.panel),
            );
        } else {
            halfblock::text(
                bar.buffer,
                row(right_inner, y),
                pick(
                    view.lang,
                    "点击下方「运行AI教练复盘」检测 7 项原版失误标签。",
                    "點擊下方「運行AI教練復盤」檢測 7 項原版失誤標籤。",
                    "Click 'Run AI Coach' to scan all 7 Wizard101 mistake tags.",
                    "下の「AIコーチ分析」で7種の戦術ミスを診断します。",
                ),
                Style::new().fg(bar.palette.muted).bg(bar.palette.panel),
            );
        }

        let btn_area = Rect::new(
            right_inner.x,
            right_inner.bottom().saturating_sub(1),
            right_inner.width,
            1,
        );
        bar.row_equal(
            btn_area,
            &[
                Button {
                    target: Target::Command(Command::PrevStep),
                    label: pick(view.lang, "◄ 上一步", "◄ 上一步", "◄ Prev", "◄ 前へ"),
                    selected: false,
                    enabled: cur > 0,
                },
                Button {
                    target: Target::Command(Command::NextStep),
                    label: pick(view.lang, "下一步 ►", "下一步 ►", "Next ►", "次へ ►"),
                    selected: false,
                    enabled: cur < total,
                },
                Button {
                    target: Target::Command(Command::RunCoach),
                    label: pick(
                        view.lang,
                        "▸ 运行AI教练复盘",
                        "▸ 運行AI教練復盤",
                        "▸ Run AI Coach",
                        "▸ AIコーチ分析",
                    ),
                    selected: true,
                    enabled: view.state.coach_worker.is_none(),
                },
            ],
        );
    } else {
        halfblock::centered(
            bar.buffer,
            row(right_inner, 2),
            pick(
                view.lang,
                "在左侧选择一场决斗录像即可回放与AI复盘。",
                "在左側選擇一場決鬥錄像即可回放與AI復盤。",
                "Select a saved replay on the left to inspect & analyze.",
                "左側からリプレイを選択して再生・解析します。",
            ),
            Style::new().fg(bar.palette.muted).bg(bar.palette.panel),
        );
    }
}
