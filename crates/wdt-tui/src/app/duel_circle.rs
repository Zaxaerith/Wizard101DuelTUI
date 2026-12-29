// SPDX-License-Identifier: GPL-3.0-only

use std::collections::HashSet;

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
};
use wdt_core::{
    CombatantState, DedupKey, HangingEffect, HangingEffectKind, SeatId, TargetChoice, TeamSide,
};
use wdt_model::{I18nCatalog, School, SpellCatalog};

use crate::{
    loc::{global_banner, pick, render_quality_label, school_short, seat_code},
    renderer::{
        circle3d::{
            Circle3DScene, LegalPadHighlight, ProjectedSeat, SceneCombatant, render_circle3d,
        },
        halfblock,
        subpixel::{RenderQuality, SubpixelCanvas, color_to_rgb},
    },
    sprites::SpriteStore,
    theme::{Palette, school_color},
    widgets::{
        button_bar::{Button, ButtonBar},
        equal_slots,
        hand_dock::{self, HandDockView},
        hitmap::{Command, Target, UiHitMap},
        inspector, row, seat_card,
    },
};

use super::battle::{Battle, BattleMode};

pub struct View<'a> {
    pub battle: &'a Battle,
    pub spells: &'a SpellCatalog,
    pub i18n: &'a I18nCatalog,
    pub lang: &'a str,
    pub sprites: &'a SpriteStore,
    pub hover: Option<Target>,
    pub quality: RenderQuality,
    pub aiming: bool,
}

/// Fullscreen Wizard101 v2.0 3D Duel Circle HUD:
/// - Row 0: 1-line minimalist top ribbon (encounter, round, turn order, active global, camera/HD hints)
/// - Middle 85–92%: True perspective rotating 3D Duel Circle with 360° world skybox, depth-sorted
///   sprites, orbiting hanging-effect halos, 3D spell VFX & floating damage text, compact 2-row
///   floating nameplates, and context-sensitive floating Spell/LIFO card!
/// - Bottom: Wizard101 planning bar (`[Pass/Piles]` + 7 mini-art localized cards + `[Draw TC]`),
///   which automatically collapses into a 2-row cinema subtitle strip during 3D spell resolution!
pub fn render(
    buffer: &mut Buffer,
    area: Rect,
    hits: &mut UiHitMap,
    palette: Palette,
    view: View<'_>,
) {
    if area.width < 12 || area.height < 6 {
        return;
    }
    let battle = view.battle;
    let state = battle.shown();
    let active = battle.player().map(|c| c.seat);
    let resolving = battle.is_resolving_cinematic();

    // 1. Top 1-Line Minimalist Ribbon
    let top_row = row(area, 0);
    render_top_ribbon(buffer, top_row, palette, &view, active);

    // 2. Compute Fullscreen 3D Viewport vs Bottom Planning / Cinema Strip
    let (arena_area, dock_area, buttons_area) = if resolving {
        let sub_h: u16 = 2.min(area.height.saturating_sub(2));
        let arena_h = area.height.saturating_sub(1 + sub_h);
        (
            Rect::new(area.x, area.y + 1, area.width, arena_h),
            Rect::new(area.x, area.y + 1 + arena_h, area.width, sub_h),
            Rect::default(),
        )
    } else {
        let buttons_h: u16 = 1;
        let dock_h: u16 = if area.height >= 38 {
            9
        } else if area.height >= 28 {
            8
        } else if area.height >= 22 {
            6
        } else if area.height >= 16 {
            5
        } else {
            4
        };
        let arena_h = area.height.saturating_sub(1 + dock_h + buttons_h);
        let dock_y = area.y + 1 + arena_h;
        (
            Rect::new(area.x, area.y + 1, area.width, arena_h),
            Rect::new(area.x, dock_y, area.width, dock_h),
            Rect::new(area.x, dock_y + dock_h, area.width, buttons_h),
        )
    };

    // Keep the bottom-left Wizard101 Red Health Globe illuminated even after the duel finishes!
    let globe_seat = battle.player().or_else(|| {
        state.combatants.iter().find(|c| {
            c.seat
                == SeatId {
                    team: TeamSide::Player,
                    slot: 0,
                }
        })
    });
    // Hide `[A1]`'s floating 3D head-box whenever the authentic Wizard101 bottom-left Red Health Globe is shown!
    let hide_seat = if !resolving && dock_area.width >= 84 && dock_area.height >= 6 {
        globe_seat.map(|p| p.seat)
    } else {
        None
    };

    // 3. Render 5-Layer Software 3D Rotating Duel Circle
    if !arena_area.is_empty() {
        hits.add(Target::Arena, arena_area);

        let hover_seat = match view.hover {
            Some(Target::Seat(is_player, slot)) => Some(SeatId {
                team: if is_player {
                    TeamSide::Player
                } else {
                    TeamSide::Enemy
                },
                slot,
            }),
            _ => None,
        };
        let aimed_seat = hover_seat.or(battle.target);

        let legal_choices: Vec<TargetChoice> = battle
            .selected
            .map(|sel| battle.available(sel, view.spells))
            .unwrap_or_default();
        let has_aoe_enemy = legal_choices.contains(&TargetChoice::AllEnemies);
        let has_aoe_ally = legal_choices.contains(&TargetChoice::AllAllies);
        let has_global = legal_choices.contains(&TargetChoice::Global);
        let has_self = legal_choices.contains(&TargetChoice::SelfSeat);

        let global_rgb = state
            .globals
            .last()
            .map(|g| color_to_rgb(school_color(g.school)));
        let aoe_wave_color = if has_aoe_enemy || has_global {
            Some([250, 206, 86])
        } else if has_aoe_ally {
            Some([92, 232, 138])
        } else {
            None
        };

        let mut scene_combatants = Vec::with_capacity(state.combatants.len());
        for c in &state.combatants {
            let world_pos = battle.seat_world_pos_for(c.seat);
            let is_legal = if !c.is_alive() || legal_choices.is_empty() {
                None
            } else if has_global || (has_aoe_enemy && c.seat.team == TeamSide::Enemy) {
                Some(LegalPadHighlight::AoeGold)
            } else if (has_aoe_ally && c.seat.team == TeamSide::Player)
                || (has_self && active == Some(c.seat))
            {
                Some(LegalPadHighlight::AllyEmerald)
            } else if legal_choices.contains(&TargetChoice::Seat(c.seat)) {
                if c.seat.team == TeamSide::Enemy {
                    Some(LegalPadHighlight::EnemyRedGold)
                } else {
                    Some(LegalPadHighlight::AllyEmerald)
                }
            } else {
                None
            };

            let sprite_path = battle.combatant_sprite_path(c.seat);
            let raster = view
                .sprites
                .with_fallback(&sprite_path, c.school, (32, 40))
                .or_else(|| view.sprites.with_fallback(&sprite_path, c.school, (16, 20)));
            let hit_flash = battle.vfx.hit_flashes.get(&c.seat).copied().unwrap_or(0.0);
            let cast_glow = battle
                .vfx
                .cast_glow
                .filter(|(s, _, _)| *s == c.seat)
                .map_or(0.0, |(_, _, g)| g);

            scene_combatants.push(SceneCombatant {
                seat: c.seat,
                school: c.school,
                world_pos,
                alive: c.is_alive(),
                active: active == Some(c.seat),
                aimed: aimed_seat == Some(c.seat) && c.is_alive(),
                legal_highlight: is_legal,
                hit_flash,
                cast_glow,
                orbit_colors: hanging_orbit_colors(c),
                raster,
            });
        }

        // 3D Parabolic Aiming Energy Arc when a card is selected & aimed at a seat
        let aim_arc = if !resolving
            && let Some(caster_seat) = active
            && let Some(sel) = battle.selected
            && let Some(tgt_seat) = aimed_seat
            && tgt_seat != caster_seat
            && !legal_choices.is_empty()
        {
            let arc_col = battle
                .player()
                .and_then(|p| p.hand.get(sel))
                .and_then(|id| view.spells.get(*id))
                .map_or([250, 212, 92], |sp| color_to_rgb(school_color(sp.school)));
            Some((
                battle.seat_world_pos_for(caster_seat),
                battle.seat_world_pos_for(tgt_seat),
                arc_col,
            ))
        } else {
            None
        };

        let effective_quality = if arena_area.width < 68 || arena_area.height < 10 {
            RenderQuality::Halfblock
        } else {
            view.quality
        };
        let mut canvas = SubpixelCanvas::new(arena_area, effective_quality);
        let scene = Circle3DScene {
            backdrop: battle.backdrop,
            camera: &battle.camera,
            global_color: global_rgb,
            combatants: scene_combatants,
            aim_arc,
            aoe_wave_color,
            vfx: Some(&battle.vfx),
            time: battle.camera.time_acc,
        };
        let projected = render_circle3d(&mut canvas, arena_area, buffer, &scene);

        // Register dynamic 3D sprite hitboxes into UiHitMap!
        for ps in &projected {
            hits.add(
                Target::Seat(ps.seat.team == TeamSide::Player, ps.seat.slot),
                ps.sprite_rect,
            );
        }

        let plate_h: u16 = if arena_area.height >= 12 { 2 } else { 1 };
        let mid_top = arena_area.top().saturating_add(plate_h + 1);
        let mid_avail_h = arena_area.height.saturating_sub(plate_h * 2 + 2);
        let mut avoid_rects: Vec<Rect> = Vec::new();

        // 4. Context-Sensitive Floating Spell & LIFO Card (ONLY when hovering/selecting card or [I] inspect!)
        // Placed strictly inside the middle band so top enemy & bottom ally nameplates are NEVER occluded.
        let hovering_card = matches!(view.hover, Some(Target::Card(_)));
        let show_floating_card =
            !resolving && (hovering_card || battle.selected.is_some() || battle.inspect);
        if show_floating_card && arena_area.width >= 68 && mid_avail_h >= 10 {
            let card_w = (arena_area.width / 3 + 6).clamp(24, 32);
            let card_h = 17u16.min(mid_avail_h);
            let card_rect = Rect::new(
                arena_area.right().saturating_sub(card_w + 1),
                mid_top,
                card_w,
                card_h,
            );
            avoid_rects.push(card_rect);
            inspector::draw_floating_card(
                buffer,
                card_rect,
                palette,
                inspector::Preview {
                    battle,
                    spells: view.spells,
                    i18n: view.i18n,
                    lang: view.lang,
                    sprites: view.sprites,
                    hover: view.hover,
                },
            );
        }

        // 5. On-Demand `[L]` Floating Combat Log Drawer (middle-left of 3D viewport)
        if battle.show_log && arena_area.width >= 48 && mid_avail_h >= 6 {
            let log_w = 36u16.min(arena_area.width / 2);
            let log_h = 10u16.min(mid_avail_h);
            let log_rect = Rect::new(arena_area.left() + 1, mid_top, log_w, log_h);
            avoid_rects.push(log_rect);
            inspector::draw_floating_log(
                buffer,
                log_rect,
                palette,
                inspector::Preview {
                    battle,
                    spells: view.spells,
                    i18n: view.i18n,
                    lang: view.lang,
                    sprites: view.sprites,
                    hover: view.hover,
                },
            );
        }

        // 6. Compact 2-Row Floating 3D Nameplates (Direct Buffer Write — ZERO overlap & ZERO HP truncation!)
        render_floating_nameplates(
            buffer,
            arena_area,
            hits,
            palette,
            &projected,
            &avoid_rects,
            state,
            battle,
            active,
            aimed_seat,
            hide_seat,
            &legal_choices,
            view.lang,
        );

        // 7. Tutorial / Error Micro-Banner (centered below top nameplate band when needed)
        if let Some(err) = battle.error.as_deref() {
            draw_micro_banner(
                buffer,
                arena_area,
                mid_top.min(arena_area.bottom().saturating_sub(1)),
                &format!(" ! {err} "),
                palette.danger,
                palette.panel,
            );
        } else if let BattleMode::Tutorial { instruction, .. } = &battle.mode
            && !resolving
        {
            draw_micro_banner(
                buffer,
                arena_area,
                mid_top.min(arena_area.bottom().saturating_sub(1)),
                &format!(" ▸ {instruction} "),
                palette.gold,
                palette.panel,
            );
        }
    }

    // 8. Bottom Cinema Subtitle Strip (during resolution) OR Wizard101 Hand Planning Bar!
    if resolving {
        render_cinematic_bar(buffer, dock_area, hits, palette, &view);
    } else {
        let mut bar = ButtonBar {
            buffer,
            hits,
            palette,
            hover: view.hover,
        };
        hand_dock::draw(
            &mut bar,
            dock_area,
            HandDockView {
                seat: battle.player(),
                globe_seat,
                selected: battle.selected,
                spells: view.spells,
                sprites: view.sprites,
                i18n: view.i18n,
                lang: view.lang,
                time: battle.camera.time_acc,
            },
        );
        render_bottom_hotkeys(&mut bar, buttons_area, battle, view.lang, view.quality);
    }
}

fn render_top_ribbon(
    buffer: &mut Buffer,
    area: Rect,
    palette: Palette,
    view: &View<'_>,
    active: Option<SeatId>,
) {
    let state = view.battle.shown();
    let global_bg = state.globals.last().map(|g| school_color(g.school));
    let bg = palette.panel;
    halfblock::fill(buffer, area, bg);

    let round_str = match &view.battle.mode {
        BattleMode::Puzzle { puzzle } if puzzle.max_rounds > 0 => format!(
            "{} {}/{}",
            pick(view.lang, "回合", "回合", "R", "R"),
            state.round,
            puzzle.max_rounds
        ),
        _ => {
            if crate::loc::is_cjk(view.lang) {
                format!("第{}回合", state.round)
            } else {
                format!("R{}", state.round)
            }
        }
    };
    let first_str = if state.first_team == TeamSide::Player {
        pick(view.lang, "我先手", "我先手", "A-1st", "味方先")
    } else {
        pick(view.lang, "敌先手", "敵先手", "B-1st", "敵先")
    };
    let status_str = if view.battle.waiting() {
        pick(view.lang, "敌方思考中…", "敵方思考中…", "AI…", "敵思考中…").to_owned()
    } else if view.battle.is_resolving_cinematic() {
        pick(view.lang, "3D施法演出", "3D施法演出", "RESOLVING", "演出中").to_owned()
    } else if view.aiming {
        let tgt_tag = view
            .battle
            .target
            .map(seat_code)
            .unwrap_or_else(|| "?".to_owned());
        format!(
            "{} {tgt_tag} · {}",
            pick(view.lang, "瞄准", "瞄準", "AIM", "照準"),
            pick(
                view.lang,
                "←/→ 选目标 · Enter 施放 · Esc 返回手牌",
                "←/→ 選目標 · Enter 施放 · Esc 返回手牌",
                "Left/Right: Target · Enter: Cast · Esc: Hand",
                "←/→ 目標 · Enter 詠唱 · Esc 手札へ"
            )
        )
    } else if let Some(seat) = active {
        format!(
            "{} {}",
            pick(view.lang, "规划", "規劃", "PLAN", "計画"),
            seat_code(seat)
        )
    } else {
        pick(view.lang, "决斗结束", "決鬥結束", "DONE", "終了").to_owned()
    };

    let left_text = if let Some(global) = state.globals.last() {
        format!(
            " ▸ {} · {} · {} · [{}] · {}",
            view.battle.title,
            round_str,
            first_str,
            status_str,
            global_banner(global, view.lang)
        )
    } else {
        format!(
            " ▸ {} · {} · {} · [{}]",
            view.battle.title, round_str, first_str, status_str
        )
    };
    let q_tag = match view.quality {
        RenderQuality::Halfblock => "1×2",
        RenderQuality::Quadrant2x2 => "HD2×2",
    };
    let right_hint = format!(
        "[Q/E]{} [0]{} [G]{q_tag} [L]{} ",
        pick(view.lang, "旋镜", "旋鏡", "Orbit", "回転"),
        pick(view.lang, "回正", "回正", "Reset", "戻す"),
        pick(view.lang, "战报", "戰報", "Log", "ログ"),
    );
    let hint_w = if area.width >= 96 {
        u16::try_from(unicode_width::UnicodeWidthStr::width(right_hint.as_str())).unwrap_or(28)
    } else {
        0
    };
    let left_rect = Rect::new(area.x, area.y, area.width.saturating_sub(hint_w), 1);
    let left_fg = if view.aiming && !view.battle.is_resolving_cinematic() {
        palette.gold
    } else {
        global_bg.unwrap_or(palette.accent)
    };
    halfblock::text(
        buffer,
        left_rect,
        &left_text,
        Style::new().fg(left_fg).bg(bg).add_modifier(Modifier::BOLD),
    );
    if hint_w > 0 {
        let right_rect = Rect::new(area.right().saturating_sub(hint_w), area.y, hint_w, 1);
        halfblock::right_aligned(
            buffer,
            right_rect,
            &right_hint,
            Style::new().fg(palette.muted).bg(bg),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn render_floating_nameplates(
    buffer: &mut Buffer,
    arena: Rect,
    hits: &mut UiHitMap,
    palette: Palette,
    projected: &[ProjectedSeat],
    avoid_rects: &[Rect],
    state: &wdt_core::DuelState,
    battle: &Battle,
    active: Option<SeatId>,
    aimed: Option<SeatId>,
    hide_seat: Option<SeatId>,
    legal_choices: &[TargetChoice],
    lang: &str,
) {
    if arena.is_empty() {
        return;
    }
    let plate_h: u16 = if arena.height >= 12 { 2 } else { 1 };
    let mut alive_enemies: Vec<&CombatantState> = state
        .combatants
        .iter()
        .filter(|c| c.seat.team == TeamSide::Enemy && c.is_alive())
        .collect();
    alive_enemies.sort_by_key(|c| c.seat.slot);
    let mut alive_allies: Vec<&CombatantState> = state
        .combatants
        .iter()
        .filter(|c| c.seat.team == TeamSide::Player && c.is_alive() && hide_seat != Some(c.seat))
        .collect();
    alive_allies.sort_by_key(|c| c.seat.slot);

    let max_side = u16::try_from(alive_enemies.len().max(alive_allies.len()).max(1)).unwrap_or(1);
    let use_band_layout = max_side >= 3 || arena.width < 96 || arena.height < 14;

    let mut placements: Vec<(&CombatantState, Rect)> = Vec::new();
    if use_band_layout {
        // Equal-width horizontal bands along top (enemies) and bottom (allies) so 3v3/4v4 and
        // compact terminals (60x18, 80x24) display all A1..A4 / B1..B4 with ZERO overlap!
        let max_plate_w = if max_side >= 3 {
            (arena.width.saturating_sub(max_side.saturating_sub(1)) / max_side).clamp(11, 26)
        } else {
            28
        };
        let enemy_band = Rect::new(arena.left(), arena.top(), arena.width, plate_h);
        let ally_y = arena
            .bottom()
            .saturating_sub(plate_h)
            .max(arena.top().saturating_add(plate_h));
        let ally_band = Rect::new(
            arena.left(),
            ally_y.min(arena.bottom().saturating_sub(1)),
            arena.width,
            plate_h.min(arena.bottom().saturating_sub(ally_y)),
        );
        for (team_seats, band) in [(&alive_enemies, enemy_band), (&alive_allies, ally_band)] {
            if team_seats.is_empty() || band.is_empty() {
                continue;
            }
            let slots = equal_slots(band, u16::try_from(team_seats.len()).unwrap_or(1));
            for (&seat, slot) in team_seats.iter().zip(slots) {
                let inner_w = if slot.width >= 10 {
                    slot.width.saturating_sub(1).min(max_plate_w)
                } else {
                    slot.width
                };
                let x0 = slot.x + slot.width.saturating_sub(inner_w) / 2;
                placements.push((seat, Rect::new(x0, slot.y, inner_w.max(1), slot.height)));
            }
        }
    } else {
        // Spacious 1v1 / 2v2: anchor cleanly ABOVE enemy/ally heads with full un-truncated HP!
        let plate_w: u16 = if arena.width >= 110 { 28 } else { 22 };
        let mut occupied_rects: Vec<Rect> = avoid_rects.to_vec();

        let mut ordered: Vec<(&CombatantState, (u16, u16), f32)> = Vec::new();
        for (team_seats, is_enemy) in [(&alive_enemies, true), (&alive_allies, false)] {
            let fallback_slots = equal_slots(
                Rect::new(
                    arena.left(),
                    if is_enemy {
                        arena.top()
                    } else {
                        arena.bottom().saturating_sub(plate_h)
                    },
                    arena.width,
                    plate_h,
                ),
                u16::try_from(team_seats.len().max(1)).unwrap_or(1),
            );
            for (idx, &seat) in team_seats.iter().enumerate() {
                if let Some(ps) = projected.iter().find(|p| p.seat == seat.seat) {
                    ordered.push((seat, ps.nameplate_anchor, ps.depth_z));
                } else {
                    let fb = fallback_slots.get(idx).copied().unwrap_or(arena);
                    ordered.push((seat, (fb.x + fb.width / 2, fb.y), 99.0));
                }
            }
        }
        ordered.sort_by(|a, b| a.2.total_cmp(&b.2));

        let step_x = (plate_w / 2).max(6) as i32;
        let nudges: [(i32, i32); 11] = [
            (0, 0),
            (0, -1),
            (0, 1),
            (0, -2),
            (0, 2),
            (-step_x, 0),
            (step_x, 0),
            (-step_x, -1),
            (step_x, -1),
            (0, -3),
            (0, 3),
        ];

        for (seat, (ax, ay), _) in ordered {
            let w = plate_w.min(arena.width);
            let base_x = ax
                .saturating_sub(w / 2)
                .max(arena.left())
                .min(arena.right().saturating_sub(w));
            let base_y = ay
                .max(arena.top())
                .min(arena.bottom().saturating_sub(plate_h));
            let mut chosen = Rect::new(base_x, base_y, w, plate_h);
            for (dx, dy) in nudges {
                let cx = (i32::from(base_x) + dx).clamp(
                    i32::from(arena.left()),
                    i32::from(arena.right().saturating_sub(w)),
                ) as u16;
                let cy = (i32::from(base_y) + dy).clamp(
                    i32::from(arena.top()),
                    i32::from(arena.bottom().saturating_sub(plate_h)),
                ) as u16;
                let candidate = Rect::new(cx, cy, w, plate_h);
                if !occupied_rects
                    .iter()
                    .any(|other| rects_overlap(candidate, *other))
                {
                    chosen = candidate;
                    break;
                }
            }
            occupied_rects.push(chosen);
            placements.push((seat, chosen));
        }
    }

    for (seat, rect) in placements {
        hits.add(
            Target::Seat(seat.seat.team == TeamSide::Player, seat.seat.slot),
            rect,
        );

        let is_legal = legal_choices.contains(&TargetChoice::Seat(seat.seat))
            || (legal_choices.contains(&TargetChoice::AllEnemies)
                && seat.seat.team == TeamSide::Enemy)
            || (legal_choices.contains(&TargetChoice::AllAllies)
                && seat.seat.team == TeamSide::Player)
            || (legal_choices.contains(&TargetChoice::SelfSeat) && active == Some(seat.seat))
            || legal_choices.contains(&TargetChoice::Global);
        let is_aimed = aimed == Some(seat.seat);
        let is_active = active == Some(seat.seat);

        let bg = if is_aimed {
            Color::Rgb(42, 24, 30)
        } else if is_legal && seat.seat.team == TeamSide::Player {
            Color::Rgb(18, 40, 28)
        } else if is_legal {
            Color::Rgb(42, 26, 22)
        } else {
            Color::Rgb(18, 17, 28)
        };
        halfblock::fill(buffer, rect, bg);

        let sc_col = school_color(seat.school);
        let name_fg = if is_aimed {
            palette.gold
        } else if is_legal && seat.seat.team == TeamSide::Player {
            palette.success
        } else if is_legal {
            palette.danger
        } else if is_active {
            palette.gold
        } else {
            sc_col
        };

        // Row 0: Prioritize `[Code]` AND full `HP/MaxHP` — ONLY truncate the middle name!
        let row0 = row(rect, 0);
        let code = seat_code(seat.seat);
        let prefix = format!("[{code}]");
        let hp_str = format!("{}/{}", seat.hp, seat.max_hp);
        let hp_ratio = u32::from(seat.hp) * 100 / u32::from(seat.max_hp.max(1));
        let hp_col = if hp_ratio > 50 {
            palette.hp_high
        } else if hp_ratio > 25 {
            palette.hp_mid
        } else {
            palette.hp_low
        };
        let row_w = usize::from(row0.width);
        let bar_w: u16 = if row0.width >= 24 { 5 } else { 0 };
        let text_w = row_w.saturating_sub(usize::from(bar_w) + usize::from(bar_w > 0));
        let min_with_full_hp = prefix.len() + 1 + hp_str.len();
        let line = if text_w >= min_with_full_hp + 3 {
            let name_budget = text_w - min_with_full_hp - 1;
            let raw_name = battle.seat_name(seat.seat);
            let clipped_name = halfblock::truncate_width(&raw_name, name_budget);
            format!("{prefix} {clipped_name} {hp_str}")
        } else if text_w >= min_with_full_hp {
            format!("{prefix} {hp_str}")
        } else {
            format!("{prefix} {}", seat.hp)
        };
        halfblock::text(
            buffer,
            Rect::new(row0.x, row0.y, text_w as u16, 1),
            &line,
            Style::new().fg(name_fg).bg(bg).add_modifier(Modifier::BOLD),
        );
        if bar_w > 0 {
            halfblock::draw_bar(
                buffer,
                Rect::new(row0.right().saturating_sub(bar_w), row0.y, bar_w, 1),
                u32::from(seat.hp),
                u32::from(seat.max_hp),
                hp_col,
                palette.border,
                bg,
            );
        }

        // Row 1: 7 Pip dots (● gold / ○ white / · empty) + compact LIFO badges!
        if rect.height >= 2 {
            let row1 = row(rect, 1);
            let pips_w = row1.width.min(7);
            for i in 0..pips_w {
                let (sym, fg) = if i < u16::from(seat.power_pips) {
                    ('●', palette.gold)
                } else if i < u16::from(seat.power_pips) + u16::from(seat.white_pips) {
                    ('○', Color::White)
                } else {
                    ('·', palette.muted)
                };
                halfblock::set_cell(buffer, row1.x + i, row1.y, sym, fg, bg);
            }
            let after = pips_w.saturating_add(1);
            if after < row1.width {
                let lifo_tags = compact_lifo_badges(seat, lang);
                let tag_text = if !lifo_tags.is_empty() {
                    lifo_tags
                } else {
                    let st = seat_card::statuses(seat, lang);
                    if !st.is_empty() {
                        st
                    } else {
                        format!(
                            "{} {}",
                            school_short(seat.school, lang),
                            u16::from(seat.white_pips) + u16::from(seat.power_pips) * 2
                        )
                    }
                };
                let tag_fg = if seat.stun_rounds > 0 {
                    palette.danger
                } else if !seat.wards.is_empty() {
                    palette.gold
                } else if !seat.charms.is_empty() {
                    palette.success
                } else {
                    palette.muted
                };
                halfblock::text(
                    buffer,
                    Rect::new(row1.x + after, row1.y, row1.width - after, 1),
                    &tag_text,
                    Style::new().fg(tag_fg).bg(bg),
                );
            }
        }
    }
}

fn compact_lifo_badges(seat: &CombatantState, lang: &str) -> String {
    let mut parts = Vec::new();
    let mut seen = HashSet::new();
    let mut idx = 0usize;
    for ef in seat.charms.iter().rev().chain(seat.wards.iter().rev()) {
        let key = DedupKey {
            spell_id: ef.spell_id,
            source_kind: ef.source_kind,
            value_bp: ef.value_bp,
        };
        if matches!(
            ef.kind,
            HangingEffectKind::Charm | HangingEffectKind::Trap | HangingEffectKind::Shield
        ) && !seen.insert(key)
        {
            continue;
        }
        idx += 1;
        parts.push(format!("[{idx}]{}", short_hanging_badge(ef, lang)));
        if parts.len() >= 3 {
            break;
        }
    }
    parts.join(" ")
}

fn short_hanging_badge(ef: &HangingEffect, lang: &str) -> String {
    match ef.kind {
        HangingEffectKind::Prism => format!(
            "{}{}→{}",
            pick(lang, "棱", "稜", "P", "稜"),
            school_short(ef.school, lang),
            school_short(ef.prism_to.unwrap_or(School::Universal), lang)
        ),
        HangingEffectKind::Absorb => {
            format!(
                "{}{}",
                pick(lang, "吸", "吸", "A", "吸"),
                ef.remaining.unwrap_or_default()
            )
        }
        HangingEffectKind::Dispel => {
            format!(
                "{}{}",
                pick(lang, "驱", "驅", "D", "消"),
                school_short(ef.school, lang)
            )
        }
        HangingEffectKind::StunBlock => format!("SB{}", ef.charges),
        HangingEffectKind::Trap if ef.value_bp >= 7000 => {
            format!(
                "{}{}",
                pick(lang, "佯", "佯", "F", "偽"),
                seat_card::percent(ef.value_bp)
            )
        }
        HangingEffectKind::Shield => {
            format!(
                "{}{}",
                pick(lang, "盾", "盾", "S", "盾"),
                seat_card::percent(ef.value_bp)
            )
        }
        _ => format!(
            "{}{}",
            school_short(ef.school, lang),
            seat_card::percent(ef.value_bp)
        ),
    }
}

fn hanging_orbit_colors(seat: &CombatantState) -> Vec<[u8; 3]> {
    let mut out = Vec::new();
    for ef in seat.charms.iter().chain(&seat.wards).take(8) {
        let col = match ef.kind {
            HangingEffectKind::Trap if ef.value_bp >= 7000 => Color::Rgb(255, 208, 72),
            HangingEffectKind::Shield => Color::Rgb(110, 186, 255),
            HangingEffectKind::Prism => Color::Rgb(220, 128, 255),
            HangingEffectKind::Absorb => Color::Rgb(124, 240, 168),
            HangingEffectKind::Dispel => Color::Rgb(245, 96, 112),
            _ => school_color(ef.school),
        };
        out.push(color_to_rgb(col));
    }
    out
}

fn render_cinematic_bar(
    buffer: &mut Buffer,
    area: Rect,
    hits: &mut UiHitMap,
    palette: Palette,
    view: &View<'_>,
) {
    if area.is_empty() {
        return;
    }
    hits.add(Target::Command(Command::SkipCinematic), area);
    halfblock::fill(buffer, area, palette.panel);
    let caption = view
        .battle
        .current_cinematic_caption(view.spells, view.i18n, view.lang)
        .unwrap_or_else(|| view.battle.spotlight.clone());
    halfblock::centered(
        buffer,
        row(area, 0),
        &format!(" ▸ {caption} "),
        Style::new()
            .fg(palette.gold)
            .bg(palette.panel)
            .add_modifier(Modifier::BOLD),
    );
    if area.height >= 2 {
        halfblock::centered(
            buffer,
            row(area, 1),
            pick(
                view.lang,
                "[Space / 点击] 快进当前节拍  ·  [Q/E/拖拽] 360° 旋镜  ·  [G] 切换画质",
                "[Space / 點擊] 快進當前節拍  ·  [Q/E/拖拽] 360° 旋鏡  ·  [G] 切換畫質",
                "[Space / Click] Fast-forward beat  ·  [Q/E/Drag] Orbit 360°  ·  [G] Quality",
                "[Space/クリック] 早送り  ·  [Q/E/ドラッグ] 360°回転  ·  [G] 画質切替",
            ),
            Style::new().fg(palette.muted).bg(palette.panel),
        );
    }
}

fn render_bottom_hotkeys(
    bar: &mut ButtonBar<'_>,
    area: Rect,
    battle: &Battle,
    lang: &str,
    quality: RenderQuality,
) {
    let ready = battle.player();
    let button = |command, label, enabled| Button {
        target: Target::Command(command),
        label,
        selected: false,
        enabled,
    };
    let tc_ready = ready.is_some_and(|c| c.hand.len() < 7 && !c.sideboard.is_empty());
    let quality_lbl = format!("[G] {}", render_quality_label(quality, lang));
    bar.row(
        area,
        &[
            button(
                Command::Cast,
                pick(
                    lang,
                    "[Enter] 施法",
                    "[Enter] 施法",
                    "[Enter] Cast",
                    "[Enter] 詠唱",
                ),
                ready.is_some() && battle.selected.is_some(),
            ),
            button(
                Command::Discard,
                pick(
                    lang,
                    "[D/右] 弃牌",
                    "[D/右] 棄牌",
                    "[D/RClick] Discard",
                    "[D] 捨",
                ),
                ready.is_some() && battle.selected.is_some(),
            ),
            button(
                Command::Draw,
                pick(lang, "[T] 抽TC", "[T] 抽TC", "[T] Draw TC", "[T] TC"),
                tc_ready,
            ),
            button(
                Command::Pass,
                pick(lang, "[P] 跳过", "[P] 跳過", "[P] Pass", "[P] パス"),
                ready.is_some(),
            ),
            button(Command::ToggleQuality, &quality_lbl, true),
            button(
                Command::ToggleLog,
                pick(lang, "[L] 战报", "[L] 戰報", "[L] Log", "[L] ログ"),
                true,
            ),
            button(
                Command::Back,
                pick(
                    lang,
                    "[Esc] 暂停",
                    "[Esc] 暫停",
                    "[Esc] Pause",
                    "[Esc] 停止",
                ),
                true,
            ),
        ],
    );
}

fn draw_micro_banner(buffer: &mut Buffer, arena: Rect, y: u16, text: &str, fg: Color, bg: Color) {
    let w = u16::try_from(unicode_width::UnicodeWidthStr::width(text) + 2)
        .unwrap_or(arena.width)
        .min(arena.width.saturating_sub(2));
    if w < 6 {
        return;
    }
    let x = arena.x + arena.width.saturating_sub(w) / 2;
    let rect = Rect::new(x, y, w, 1);
    halfblock::fill(buffer, rect, bg);
    halfblock::centered(
        buffer,
        rect,
        text,
        Style::new().fg(fg).bg(bg).add_modifier(Modifier::BOLD),
    );
}

#[inline]
fn rects_overlap(a: Rect, b: Rect) -> bool {
    a.left() < b.right() && a.right() > b.left() && a.top() < b.bottom() && a.bottom() > b.top()
}
