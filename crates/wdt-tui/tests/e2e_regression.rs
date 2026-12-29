// SPDX-License-Identifier: GPL-3.0-only

use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::{Terminal, backend::TestBackend, layout::Position};
use wdt_core::{CastOrPass, RoundPlan, SeatId, TeamSide};
use wdt_model::{
    CareerState, GearCatalog, I18nCatalog, PuzzleCatalog, School, SpellCatalog, SpellSourceKind,
    WorldCatalog,
};
use wdt_tui::{
    app::{
        self, App,
        battle::{self, Battle},
        mouse,
    },
    cli::CliOptions,
    input::{self, InputAction},
    presenter::Speed,
    renderer::{camera3d::Vec3, subpixel::RenderQuality},
    storage::{self, Storage},
    theme::ThemeId,
    widgets::{equal_slots, hitmap::Target},
};

const SIZES: [(u16, u16); 7] = [
    (160, 48),
    (120, 40),
    (96, 28),
    (80, 24),
    (60, 18),
    (121, 41),
    (137, 38),
];
const FIVE_BREAKPOINTS: [(u16, u16); 5] = [(160, 48), (120, 40), (96, 28), (80, 24), (60, 18)];
const LANGUAGES: [&str; 4] = ["zh-CN", "zh-TW", "en", "ja"];

struct TempRoot(PathBuf);

impl TempRoot {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "wdt-e2e-{label}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system clock")
                .as_nanos()
        ));
        fs::create_dir_all(&path).expect("create temporary directory");
        Self(path)
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn render_checked(game: &mut App, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("test terminal");
    terminal
        .draw(|frame| {
            let area = frame.area();
            app::render(frame.buffer_mut(), area, game);
        })
        .expect("headless render");
    let text = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(
        !text.chars().any(is_emoji),
        "found forbidden emoji/dingbat in rendered frame at {width}x{height}"
    );
    for blocked in ['♦', '♠', '♥', '♣', '❖', '✦', '◆', '◈', '★'] {
        assert!(
            !text.contains(blocked),
            "found forbidden symbol {blocked} at {width}x{height}"
        );
    }
    for prefix in [
        "world.",
        "encounter.",
        "spell.",
        "puzzle.",
        "tutorial.",
        "trainer.",
        "tc_shop.",
    ] {
        assert!(
            !contains_raw_key(&text, prefix),
            "raw localization key leak with prefix {prefix} at {width}x{height}"
        );
    }
    for raw in [
        "wizard_city",
        "unicorn_way",
        "Completed false",
        "item wand hit",
    ] {
        assert!(!text.contains(raw), "raw untranslated text leak {raw}");
    }
    text
}

fn contains_rendered_text(frame: &str, expected: &str) -> bool {
    let compact = |text: &str| {
        text.chars()
            .filter(|character| !character.is_whitespace())
            .collect::<String>()
    };
    compact(frame).contains(&compact(expected))
}

fn contains_raw_key(text: &str, prefix: &str) -> bool {
    let mut rest = text;
    while let Some(pos) = rest.find(prefix) {
        let after = &rest[pos + prefix.len()..];
        if after.chars().next().is_some_and(|c| c.is_ascii_lowercase()) {
            return true;
        }
        rest = after;
    }
    false
}

fn is_emoji(character: char) -> bool {
    matches!(
        u32::from(character),
        0x1f000..=0x1faff | 0x2600..=0x27bf | 0x2300..=0x23ff
    )
}

fn act(game: &mut App, action: InputAction) {
    assert!(!game.handle_input(action).expect("route input"));
}

/// Helper: from Title on a fresh save, enter WizardCreate and create a wizard to reach Hub(0).
fn create_wizard_and_enter_hub(game: &mut App) {
    act(game, InputAction::Confirm); // Title -> WizardCreate
    act(game, InputAction::Confirm); // WizardCreate -> Hub(0)
}

/// Helper: from Hub(0), start a Free Duel of size `team_size` (1..=4).
fn start_free_duel_from_hub(game: &mut App, team_size: u8) {
    act(game, InputAction::NextTab); // Hub(0) -> Hub(1) Free Duel
    for _ in 1..team_size {
        act(game, InputAction::Right);
    }
    for _ in 0..5 {
        act(game, InputAction::Down);
    }
    act(game, InputAction::Confirm); // Launch Free Duel
}

#[test]
fn camera_3d_orbits_on_aim_resolution_and_manual_controls() {
    let root = TempRoot::new("cam3d-orbit");
    let mut game = App::new(CliOptions {
        original_art_only: true,
        save_dir: Some(root.0.clone()),
        ..CliOptions::default()
    })
    .expect("create app");
    create_wizard_and_enter_hub(&mut game);
    start_free_duel_from_hub(&mut game, 2);
    render_checked(&mut game, 120, 40);

    let initial_yaw = game.battle().expect("battle").camera.yaw;

    // 1. AimingTarget: select card 0 and aim at off-center enemy B2 -> yaw shifts smoothly
    {
        let b = game.battle_mut().expect("battle");
        b.selected = Some(0);
        let b2 = SeatId {
            team: TeamSide::Enemy,
            slot: 1,
        };
        b.target = Some(b2);
        let p_pos = b.seat_world_pos_for(SeatId {
            team: TeamSide::Player,
            slot: 0,
        });
        let t_pos = b.seat_world_pos_for(b2);
        b.camera.set_aiming_target(p_pos, b2, t_pos);
        for _ in 0..10 {
            b.camera.step(0.05);
        }
    }
    let aim_yaw = game.battle().expect("battle").camera.yaw;
    assert!(
        (aim_yaw - initial_yaw).abs() > 0.05,
        "camera yaw should move smoothly on AimingTarget ({initial_yaw} -> {aim_yaw})"
    );

    // 2. ResolutionCaster: switches to hero 3/4 closeup angle
    {
        let b = game.battle_mut().expect("battle");
        let actor = SeatId {
            team: TeamSide::Enemy,
            slot: 0,
        };
        let pos = b.seat_world_pos_for(actor);
        b.camera.set_resolution_caster(actor, pos);
        for _ in 0..10 {
            b.camera.step(0.05);
        }
    }
    let res_yaw = game.battle().expect("battle").camera.yaw;
    assert!(
        (res_yaw - aim_yaw).abs() > 0.05,
        "camera yaw should shift smoothly on ResolutionCaster ({aim_yaw} -> {res_yaw})"
    );

    // 3. Keyboard [Q] / [E] manual orbit
    act(&mut game, InputAction::CameraOrbitLeft);
    act(&mut game, InputAction::CameraOrbitLeft);
    for _ in 0..10 {
        game.battle_mut().expect("battle").camera.step(0.05);
    }
    let after_q = game.battle().expect("battle").camera.yaw;
    assert!(
        (after_q - res_yaw).abs() > 0.10,
        "Q key must manually orbit camera yaw ({res_yaw} -> {after_q})"
    );

    act(&mut game, InputAction::CameraOrbitRight);
    act(&mut game, InputAction::CameraOrbitRight);
    act(&mut game, InputAction::CameraOrbitRight);
    for _ in 0..10 {
        game.battle_mut().expect("battle").camera.step(0.05);
    }
    let after_e = game.battle().expect("battle").camera.yaw;
    assert!(
        (after_e - after_q).abs() > 0.10,
        "E key must manually orbit camera yaw in opposite direction ({after_q} -> {after_e})"
    );

    // 4. Mouse DragStart -> DragMove -> DragEnd
    act(&mut game, InputAction::DragStart(Position::new(40, 16)));
    act(&mut game, InputAction::DragMove(Position::new(62, 18)));
    act(&mut game, InputAction::DragEnd(Position::new(62, 18)));
    for _ in 0..10 {
        game.battle_mut().expect("battle").camera.step(0.05);
    }
    let after_drag = game.battle().expect("battle").camera.yaw;
    assert!(
        (after_drag - after_e).abs() > 0.15,
        "mouse drag must manually orbit 3D camera yaw ({after_e} -> {after_drag})"
    );

    // 5. CameraReset ([0] / [R]) smoothly returns to automatic choreography
    act(&mut game, InputAction::CameraReset);
    for _ in 0..25 {
        game.battle_mut().expect("battle").camera.step(0.05);
    }
    let cam = &game.battle().expect("battle").camera;
    assert!(
        !cam.manual_override,
        "CameraReset must release manual override"
    );
    assert!(
        cam.yaw.abs() < 0.15,
        "CameraReset must smoothly return yaw near 0.0, got {}",
        cam.yaw
    );
}

#[test]
fn projected_3d_seat_hitboxes_track_rotated_camera() {
    let root = TempRoot::new("hitboxes-3d");
    let mut game = App::new(CliOptions {
        original_art_only: true,
        save_dir: Some(root.0.clone()),
        ..CliOptions::default()
    })
    .expect("create app");
    create_wizard_and_enter_hub(&mut game);
    start_free_duel_from_hub(&mut game, 2);

    // Render at yaw = 0.0
    {
        let cam = &mut game.battle_mut().expect("battle").camera;
        cam.manual_override = true;
        cam.yaw = 0.0;
        cam.target_yaw = 0.0;
        cam.focus = Vec3::new(0.0, 0.95, 0.0);
        cam.target_focus = Vec3::new(0.0, 0.95, 0.0);
    }
    render_checked(&mut game, 120, 40);
    let enemy_0 = game
        .hits()
        .entries()
        .iter()
        .find(|h| h.target == Target::Seat(false, 0))
        .map(|h| h.area)
        .expect("enemy seat hitbox at yaw=0.0");
    let ally_0 = game
        .hits()
        .entries()
        .iter()
        .find(|h| h.target == Target::Seat(true, 0))
        .map(|h| h.area)
        .expect("ally seat hitbox at yaw=0.0");
    assert!(!enemy_0.is_empty() && !ally_0.is_empty());

    // Rotate camera to yaw = 0.75 and re-render
    {
        let cam = &mut game.battle_mut().expect("battle").camera;
        cam.yaw = 0.75;
        cam.target_yaw = 0.75;
    }
    render_checked(&mut game, 120, 40);
    let enemy_rot = game
        .hits()
        .entries()
        .iter()
        .find(|h| h.target == Target::Seat(false, 0))
        .map(|h| h.area)
        .expect("enemy seat hitbox at yaw=0.75");
    let ally_rot = game
        .hits()
        .entries()
        .iter()
        .find(|h| h.target == Target::Seat(true, 0))
        .map(|h| h.area)
        .expect("ally seat hitbox at yaw=0.75");

    assert!(!enemy_rot.is_empty() && !ally_rot.is_empty());
    assert_ne!(
        enemy_rot.x, enemy_0.x,
        "enemy 3D hitbox X must track rotated camera ({} vs {})",
        enemy_0.x, enemy_rot.x
    );
    assert_ne!(
        ally_rot.x, ally_0.x,
        "ally 3D hitbox X must track rotated camera ({} vs {})",
        ally_0.x, ally_rot.x
    );
}

#[test]
fn step_by_step_cinematic_uses_round_trace_snapshots() {
    let spells = SpellCatalog::embedded();
    let gear = GearCatalog::embedded();
    let i18n = I18nCatalog::embedded();
    let mut b = Battle::new(
        battle::DuelConfig {
            size: 1,
            player: School::Fire,
            enemy: School::Death,
            ..battle::DuelConfig::default()
        },
        &spells,
        &gear,
        &i18n,
        "zh-CN",
    )
    .expect("create 1v1 battle");

    // Put guaranteed 100%-accuracy 0-pip wand hit in A1's hand and make A1 go first
    let wand_id = spells
        .spells
        .iter()
        .find(|s| s.slug == "item_wand_hit_fire")
        .expect("fire wand hit")
        .id;
    let player_seat = SeatId {
        team: TeamSide::Player,
        slot: 0,
    };
    let enemy_seat = SeatId {
        team: TeamSide::Enemy,
        slot: 0,
    };
    b.state.first_team = TeamSide::Player;
    if let Some(p) = b
        .state
        .combatants
        .iter_mut()
        .find(|c| c.seat == player_seat)
    {
        p.hand[0] = wand_id;
        p.hand_source[0] = SpellSourceKind::ItemCard;
    }
    let enemy_hp_before = b
        .state
        .combatants
        .iter()
        .find(|c| c.seat == enemy_seat)
        .expect("enemy")
        .hp;

    // Lock player's cast and resolve with traced enemy Pass -> produces multi-step RoundTrace!
    b.selected = Some(0);
    b.target = Some(enemy_seat);
    assert!(b.cast(&spells));
    b.resolve_round_traced(
        vec![RoundPlan {
            seat: enemy_seat,
            discards: Vec::new(),
            draw_tc_count: 0,
            action: CastOrPass::Pass,
        }],
        Speed::Normal,
        &spells,
        &gear,
        &i18n,
        "zh-CN",
    )
    .expect("resolve traced round");

    assert!(
        b.is_resolving_cinematic(),
        "Normal speed resolution must start step-by-step RoundCinematic"
    );
    // Beat 1 (start): enemy still shows pre-impact HP!
    let hp_beat1 = b
        .shown()
        .combatants
        .iter()
        .find(|c| c.seat == enemy_seat)
        .expect("enemy")
        .hp;
    assert_eq!(hp_beat1, enemy_hp_before);

    // Advance into Beat 3 of Step 0 (impact!) -> intermediate snapshot shows damaged enemy,
    // while round has NOT yet reached final post-RoundEnd round number!
    for _ in 0..11 {
        b.advance_visuals(0.09, Speed::Normal, &spells, &i18n, "zh-CN");
    }
    assert!(b.is_resolving_cinematic(), "should still be mid-cinematic");
    let mid_state = b.shown().clone();
    let hp_mid = mid_state
        .combatants
        .iter()
        .find(|c| c.seat == enemy_seat)
        .expect("enemy")
        .hp;
    assert!(
        hp_mid < enemy_hp_before,
        "mid-cinematic snapshot must reflect step-0 hit ({hp_mid} < {enemy_hp_before})"
    );
    assert_ne!(
        mid_state.round, b.state.round,
        "mid-cinematic snapshot must still be in round 1 before RoundEnd finishes (mid={} final={})",
        mid_state.round, b.state.round
    );

    // Advance until cinematic finishes -> shown() equals final state!
    for _ in 0..80 {
        if !b.is_resolving_cinematic() {
            break;
        }
        b.advance_visuals(0.08, Speed::Normal, &spells, &i18n, "zh-CN");
    }
    assert!(!b.is_resolving_cinematic());
    assert_eq!(b.shown(), &b.state);
}

#[test]
fn ally_seat_click_casts_buff_or_heal_on_self_and_companion() {
    let spells = SpellCatalog::embedded();
    let blade_id = spells
        .spells
        .iter()
        .find(|s| s.slug == "fireblade")
        .expect("fireblade SingleAlly spell")
        .id;

    let root = TempRoot::new("ally-click");
    let mut game = App::new(CliOptions {
        original_art_only: true,
        save_dir: Some(root.0.clone()),
        ..CliOptions::default()
    })
    .expect("create app");
    create_wizard_and_enter_hub(&mut game);
    start_free_duel_from_hub(&mut game, 2);

    // Put Fireblade (0-pip SingleAlly buff) in slot 0 of BOTH A1 and A2
    {
        let b = game.battle_mut().expect("battle");
        for slot in [0u8, 1u8] {
            let seat = SeatId {
                team: TeamSide::Player,
                slot,
            };
            if let Some(c) = b.state.combatants.iter_mut().find(|x| x.seat == seat) {
                c.hand[0] = blade_id;
                c.hand_source[0] = SpellSourceKind::Trained;
            }
        }
        b.selected = Some(0);
    }
    render_checked(&mut game, 120, 40);

    // 1. A1 clicks SELF seat Target::Seat(true, 0) -> casts Fireblade on self, advances planning to A2!
    let a1_rect = game
        .hits()
        .entries()
        .iter()
        .find(|h| h.target == Target::Seat(true, 0))
        .map(|h| h.area)
        .expect("A1 3D seat hitbox");
    act(
        &mut game,
        InputAction::Click(Position::new(a1_rect.x + a1_rect.width / 2, a1_rect.y + 1)),
    );
    assert_eq!(
        game.battle().expect("battle").player().map(|p| p.seat),
        Some(SeatId {
            team: TeamSide::Player,
            slot: 1
        }),
        "clicking A1 3D seat must cast SingleAlly buff on self and advance to companion A2"
    );

    // 2. A2 selects card 0 (Fireblade) and clicks companion/A1 seat Target::Seat(true, 1) -> casts!
    game.battle_mut().expect("battle").selected = Some(0);
    render_checked(&mut game, 120, 40);
    let a2_rect = game
        .hits()
        .entries()
        .iter()
        .find(|h| h.target == Target::Seat(true, 1))
        .map(|h| h.area)
        .expect("A2 3D seat hitbox");
    act(
        &mut game,
        InputAction::Click(Position::new(a2_rect.x + a2_rect.width / 2, a2_rect.y + 1)),
    );
    assert!(
        game.battle().expect("battle").player().is_none(),
        "clicking A2 3D seat must lock A2's SingleAlly cast so round planning completes"
    );
}

#[test]
fn both_halfblock_and_quadrant_pass_five_breakpoints_with_zero_forbidden_glyphs() {
    let spells = SpellCatalog::embedded();
    let gear = GearCatalog::embedded();
    let i18n = I18nCatalog::embedded();

    for quality in [RenderQuality::Halfblock, RenderQuality::Quadrant2x2] {
        for &(width, height) in &FIVE_BREAKPOINTS {
            let root = TempRoot::new("dual-mode");
            let mut game = App::new(CliOptions {
                lang: Some("zh-CN".into()),
                original_art_only: true,
                save_dir: Some(root.0.clone()),
                ..CliOptions::default()
            })
            .expect("create app");
            game.set_render_quality(quality);

            // 1. Title (live 3D rotating Ravenwood circle!)
            render_checked(&mut game, width, height);

            // 2. WizardCreate (7 Schools)
            act(&mut game, InputAction::Confirm);
            render_checked(&mut game, width, height);

            // 3. SpiralMap Hub(0)
            act(&mut game, InputAction::Confirm);
            render_checked(&mut game, width, height);

            // 4. Career World Hub
            act(&mut game, InputAction::Confirm);
            render_checked(&mut game, width, height);

            // 5. Gear Vault (via Career button focus: 0..4 -> GearRoom)
            act(&mut game, InputAction::Right); // 0 StartBattle
            act(&mut game, InputAction::Right); // 1 Trainer
            act(&mut game, InputAction::Right); // 2 TcShop
            act(&mut game, InputAction::Right); // 3 Spellbook
            act(&mut game, InputAction::Right); // 4 GearRoom
            act(&mut game, InputAction::Confirm);
            render_checked(&mut game, width, height);
            act(&mut game, InputAction::Back); // back to Career

            // 6. 3D Duel (Planning): cycle Career button focus 4 (Gear) -> 0 (StartBattle)
            act(&mut game, InputAction::Right);
            act(&mut game, InputAction::Confirm); // start Unicorn Way
            assert!(
                game.battle().is_some(),
                "Career StartBattle must launch Unicorn Way duel"
            );
            render_checked(&mut game, width, height);

            // 7. 3D Duel (Active Resolution Cinematic!)
            if let Some(b) = game.battle_mut() {
                let enemy_seat = SeatId {
                    team: TeamSide::Enemy,
                    slot: 0,
                };
                b.lock(CastOrPass::Pass);
                b.resolve_round_traced(
                    vec![RoundPlan {
                        seat: enemy_seat,
                        discards: Vec::new(),
                        draw_tc_count: 0,
                        action: CastOrPass::Pass,
                    }],
                    Speed::Normal,
                    &spells,
                    &gear,
                    &i18n,
                    "zh-CN",
                )
                .expect("start resolution cinematic");
                b.advance_visuals(0.20, Speed::Normal, &spells, &i18n, "zh-CN");
            }
            render_checked(&mut game, width, height);
        }
    }
}

#[test]
fn mouse_capture_and_single_focus_hover_regression() {
    let main_src = include_str!("../src/main.rs");
    assert!(
        main_src.contains("EnableMouseCapture"),
        "main.rs must enable mouse capture on startup"
    );
    assert!(
        main_src.matches("DisableMouseCapture").count() >= 2,
        "main.rs must disable mouse capture in BOTH panic hook and normal exit"
    );

    let root = TempRoot::new("single-focus");
    let mut game = App::new(CliOptions {
        original_art_only: true,
        save_dir: Some(root.0.clone()),
        ..CliOptions::default()
    })
    .expect("create app");
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).expect("test terminal");
    terminal
        .draw(|f| {
            let area = f.area();
            app::render(f.buffer_mut(), area, &mut game);
        })
        .expect("render title");

    // Hover Title Menu(2) and verify strictly ONE menu row uses `select_bg` (no fake dual-focus!)
    let menu2 = game
        .hits()
        .entries()
        .iter()
        .find(|h| h.target == Target::Menu(2))
        .map(|h| h.area)
        .expect("title menu item 2 hitbox");
    act(
        &mut game,
        InputAction::Hover(Position::new(menu2.x + 2, menu2.y)),
    );
    terminal
        .draw(|f| {
            let area = f.area();
            app::render(f.buffer_mut(), area, &mut game);
        })
        .expect("render hovered title");

    let select_bg = ThemeId::default().palette().select_bg;
    let buf = terminal.backend().buffer();
    let highlighted_menu_items = (0..7)
        .filter(|&i| {
            game.hits()
                .entries()
                .iter()
                .find(|h| h.target == Target::Menu(i))
                .is_some_and(|h| buf[(h.area.x + 1, h.area.y)].bg == select_bg)
        })
        .count();
    assert_eq!(
        highlighted_menu_items, 1,
        "hovering a menu item must maintain STRICT single-focus (got {highlighted_menu_items})"
    );
}

#[test]
fn default_language_is_zh_cn_and_localized() {
    let root = TempRoot::new("zh-default");
    let mut game = App::new(CliOptions {
        original_art_only: true,
        save_dir: Some(root.0.clone()),
        ..CliOptions::default()
    })
    .expect("create default app");
    assert_eq!(game.language(), "zh-CN");
    let title = render_checked(&mut game, 120, 40);
    assert!(
        contains_rendered_text(&title, "开始游玩"),
        "default-language title did not render its Chinese start option:\n{title}"
    );
    create_wizard_and_enter_hub(&mut game);
    let map = render_checked(&mut game, 120, 40);
    assert!(contains_rendered_text(&map, "巫师城"));
}

#[test]
fn keyboard_flow_and_all_pages_render_at_all_seven_breakpoints() {
    for (index, (width, height)) in SIZES.into_iter().enumerate() {
        let root = TempRoot::new("flow");
        let mut game = App::new(CliOptions {
            lang: Some(LANGUAGES[index % LANGUAGES.len()].into()),
            theme: Some("monochrome-a11y".into()),
            original_art_only: true,
            save_dir: Some(root.0.clone()),
            ..CliOptions::default()
        })
        .expect("create original-art-only app");

        // Title -> WizardCreate -> Spiral Map -> Career -> Trainers -> TC Shop -> Back
        render_checked(&mut game, width, height);
        act(&mut game, InputAction::Confirm); // WizardCreate
        render_checked(&mut game, width, height);
        act(&mut game, InputAction::Confirm); // Hub(0) Spiral Map
        render_checked(&mut game, width, height);
        act(&mut game, InputAction::Confirm); // Career
        render_checked(&mut game, width, height);

        // Open Trainers via Career bottom button focus
        act(&mut game, InputAction::Right); // StartBattle
        act(&mut game, InputAction::Right); // Trainer
        act(&mut game, InputAction::Confirm);
        render_checked(&mut game, width, height);
        act(&mut game, InputAction::Back);

        // Open TC Shop via Career bottom button focus
        act(&mut game, InputAction::Right); // TcShop
        act(&mut game, InputAction::Confirm);
        render_checked(&mut game, width, height);
        act(&mut game, InputAction::Back);

        // Back to Spiral Map -> Title
        act(&mut game, InputAction::Back);
        act(&mut game, InputAction::Back);

        // Spellbook (2), Gear (3), Records (4), Settings (5)
        act(&mut game, InputAction::Down); // 1 NewWizard
        act(&mut game, InputAction::Down); // 2 Spellbook
        act(&mut game, InputAction::Confirm);
        render_checked(&mut game, width, height);
        act(&mut game, InputAction::Back);

        act(&mut game, InputAction::Down);
        act(&mut game, InputAction::Down);
        act(&mut game, InputAction::Down); // 3 Gear
        act(&mut game, InputAction::Confirm);
        render_checked(&mut game, width, height);
        act(&mut game, InputAction::Back);

        act(&mut game, InputAction::Down);
        act(&mut game, InputAction::Down);
        act(&mut game, InputAction::Down);
        act(&mut game, InputAction::Down); // 4 Records
        act(&mut game, InputAction::Confirm);
        render_checked(&mut game, width, height);
        act(&mut game, InputAction::Back);

        for _ in 0..5 {
            act(&mut game, InputAction::Down); // 5 Settings
        }
        act(&mut game, InputAction::Confirm);
        render_checked(&mut game, width, height);
        act(&mut game, InputAction::Theme);
        act(&mut game, InputAction::Back);

        // Hub -> Workshop (Puzzles, Tutorials, Replays)
        act(&mut game, InputAction::Confirm);
        act(&mut game, InputAction::NextTab);
        act(&mut game, InputAction::NextTab);
        render_checked(&mut game, width, height);
        act(&mut game, InputAction::Right);
        render_checked(&mut game, width, height);
        act(&mut game, InputAction::Right);
        render_checked(&mut game, width, height);
        act(&mut game, InputAction::Back);

        // Hub -> Free Duel 4v4
        act(&mut game, InputAction::Confirm);
        start_free_duel_from_hub(&mut game, 4);
        let duel = render_checked(&mut game, width, height);
        assert!(duel.contains("A4") && duel.contains("B4"));

        // Discard, Draw TC, Pass confirm, Inspect, Log toggle, Quality toggle, Pause modal -> Exit
        act(&mut game, InputAction::Discard);
        act(&mut game, InputAction::Draw);
        act(&mut game, InputAction::Piles);
        render_checked(&mut game, width, height);
        act(&mut game, InputAction::Back);

        act(&mut game, InputAction::Pass);
        render_checked(&mut game, width, height);
        act(&mut game, InputAction::Confirm);
        act(&mut game, InputAction::Inspect);
        act(&mut game, InputAction::ToggleCombatLog);
        act(&mut game, InputAction::ToggleRenderQuality);
        render_checked(&mut game, width, height);

        // Pause modal via Esc -> move to Retreat & Exit -> Confirm
        act(&mut game, InputAction::Back);
        render_checked(&mut game, width, height);
        for _ in 0..3 {
            act(&mut game, InputAction::Down);
        }
        act(&mut game, InputAction::Confirm);
    }
}

#[test]
fn end_screen_three_buttons_work_via_keyboard_on_puzzle_victory() {
    let root = TempRoot::new("end-screen");
    let mut game = App::new(CliOptions {
        lang: Some("zh-CN".into()),
        original_art_only: true,
        save_dir: Some(root.0.clone()),
        ..CliOptions::default()
    })
    .expect("create app");

    // Set Speed::Instant so duel result triggers without delay
    act(&mut game, InputAction::Speed); // Normal -> Fast
    act(&mut game, InputAction::Speed); // Fast -> Instant

    // Title -> WizardCreate -> Hub(0) -> Workshop -> Puzzle #0 (seven_pip_school: 1-turn lethal Orthrus!)
    create_wizard_and_enter_hub(&mut game);
    act(&mut game, InputAction::NextTab);
    act(&mut game, InputAction::NextTab);
    act(&mut game, InputAction::Confirm);
    render_checked(&mut game, 120, 40);

    let deadline = Instant::now() + Duration::from_secs(5);
    let mut saw_result = false;
    let mut last_frame = String::new();
    for _ in 0..20 {
        act(&mut game, InputAction::Confirm);
        while Instant::now() < deadline {
            game.update(Instant::now() + Duration::from_secs(1))
                .expect("tick battle");
            last_frame = render_checked(&mut game, 120, 40);
            if contains_rendered_text(&last_frame, "下一题")
                && contains_rendered_text(&last_frame, "再来一战")
                && contains_rendered_text(&last_frame, "赛后AI复盘")
                && contains_rendered_text(&last_frame, "返回")
            {
                saw_result = true;
                break;
            }
            if !contains_rendered_text(&last_frame, "敌方思考中")
                && !contains_rendered_text(&last_frame, "3D施法演出")
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        if saw_result {
            break;
        }
    }
    assert!(
        saw_result,
        "DuelResult modal with 4 buttons (Next Puzzle + 3 standard) must appear on puzzle 0 win; last frame:\n{last_frame}"
    );
    assert!(
        contains_rendered_text(&last_frame, "A1") && contains_rendered_text(&last_frame, "HP"),
        "bottom-left Red Health Globe must stay illuminated behind Victory modal:\n{last_frame}"
    );

    act(&mut game, InputAction::Right); // NextStage -> PlayAgain
    act(&mut game, InputAction::Right); // PlayAgain -> CoachReview
    act(&mut game, InputAction::Right); // CoachReview -> Return
    act(&mut game, InputAction::Left); // Return -> CoachReview
    act(&mut game, InputAction::Confirm); // Opens Replays & AI Coach!
    let coach_frame = render_checked(&mut game, 120, 40);
    assert!(coach_frame.contains("复盘") || coach_frame.contains("AI"));
}

#[test]
fn career_encounter_spawns_real_enemies_and_lv1_player_deck() {
    let worlds = WorldCatalog::embedded();
    let spells = SpellCatalog::embedded();
    let gear = GearCatalog::embedded();
    let i18n = I18nCatalog::embedded();
    let mut career = CareerState::default();
    battle::normalize_career(&mut career, &spells);
    let deck = battle::build_starter_deck(
        career.wizard.school,
        career.wizard.level,
        &spells,
        &gear,
        Some(&career.wizard.learned_spells),
    );
    let unicorn = worlds
        .encounters
        .iter()
        .find(|e| e.id == "unicorn_way")
        .expect("unicorn_way encounter");
    let b = Battle::new_encounter(
        unicorn, &career, &deck, &spells, &gear, None, &i18n, "zh-CN",
    )
    .expect("spawn unicorn_way encounter");
    let enemy = b
        .state
        .combatants
        .iter()
        .find(|c| c.seat.team == wdt_core::TeamSide::Enemy)
        .expect("enemy combatant");
    assert_eq!(enemy.hp, unicorn.enemies[0].hp);
    assert_eq!(enemy.school, unicorn.enemies[0].school);

    let player = b
        .state
        .combatants
        .iter()
        .find(|c| c.seat.team == wdt_core::TeamSide::Player)
        .expect("player combatant");
    assert_eq!(player.school, School::Fire);
    assert!(
        player
            .hand
            .iter()
            .chain(&player.draw_pile)
            .all(|id| spells.get(*id).is_some_and(|s| s.slug != "frost_giant")),
        "Lv 1 Fire wizard must never spawn with Frost Giant"
    );
}

#[test]
fn all_twenty_puzzles_launch_without_error() {
    let puzzles = PuzzleCatalog::embedded();
    let spells = SpellCatalog::embedded();
    let gear = GearCatalog::embedded();
    let i18n = I18nCatalog::embedded();
    assert_eq!(puzzles.puzzles.len(), 20);
    for puzzle in &puzzles.puzzles {
        Battle::new_puzzle(puzzle, &spells, &gear, &i18n, "zh-CN")
            .unwrap_or_else(|e| panic!("puzzle {} failed to build: {e}", puzzle.id));
    }
}

#[test]
fn mouse_events_map_hover_left_right_drag_and_scroll() {
    let mk = |kind| MouseEvent {
        kind,
        column: 12,
        row: 8,
        modifiers: KeyModifiers::NONE,
    };
    assert_eq!(
        mouse::action(mk(MouseEventKind::Moved)),
        Some(InputAction::Hover(Position::new(12, 8)))
    );
    assert_eq!(
        mouse::action(mk(MouseEventKind::Down(MouseButton::Left))),
        Some(InputAction::Click(Position::new(12, 8)))
    );
    assert_eq!(
        mouse::action(mk(MouseEventKind::Down(MouseButton::Right))),
        Some(InputAction::RightClick(Position::new(12, 8)))
    );
    assert_eq!(
        mouse::action(mk(MouseEventKind::Drag(MouseButton::Left))),
        Some(InputAction::DragMove(Position::new(12, 8)))
    );
    assert_eq!(
        mouse::action(mk(MouseEventKind::Up(MouseButton::Left))),
        Some(InputAction::DragEnd(Position::new(12, 8)))
    );
    assert_eq!(
        mouse::action(mk(MouseEventKind::ScrollUp)),
        Some(InputAction::ScrollUp(Position::new(12, 8)))
    );
    assert_eq!(
        mouse::action(mk(MouseEventKind::ScrollDown)),
        Some(InputAction::ScrollDown(Position::new(12, 8)))
    );
}

#[test]
fn preview_mode_and_camera_keyboard_bindings_are_available() {
    for (width, height) in SIZES {
        let root = TempRoot::new("preview");
        let mut game = App::new(CliOptions {
            preview: true,
            original_art_only: true,
            save_dir: Some(root.0.clone()),
            ..CliOptions::default()
        })
        .expect("create preview app");
        render_checked(&mut game, width, height);
    }
    assert_eq!(
        input::keyboard_action(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)),
        Some(InputAction::NextTab)
    );
    assert_eq!(
        input::keyboard_action(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT)),
        Some(InputAction::PreviousTab)
    );
    assert_eq!(
        input::keyboard_action(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE)),
        Some(InputAction::CameraOrbitLeft)
    );
    assert_eq!(
        input::keyboard_action(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE)),
        Some(InputAction::CameraOrbitRight)
    );
    assert_eq!(
        input::keyboard_action(KeyEvent::new(KeyCode::Char('0'), KeyModifiers::NONE)),
        Some(InputAction::CameraReset)
    );
    assert_eq!(
        input::keyboard_action(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::NONE)),
        Some(InputAction::ToggleRenderQuality)
    );
    assert_eq!(
        input::keyboard_action(KeyEvent::new(KeyCode::Char('l'), KeyModifiers::NONE)),
        Some(InputAction::ToggleCombatLog)
    );
}

#[test]
fn seat_geometry_remains_integer_and_equal_for_all_team_sizes() {
    for (width, height) in SIZES {
        for count in 1..=4 {
            let slots = equal_slots(ratatui::layout::Rect::new(0, 0, width, height), count);
            assert_eq!(slots.len(), usize::from(count));
            assert!(slots.windows(2).all(|pair| {
                pair[0].width == pair[1].width && pair[0].height == pair[1].height
            }));
        }
    }
}

#[test]
fn corrupt_saves_are_preserved_and_defaulted() {
    let root = TempRoot::new("corrupt");
    fs::write(root.0.join(storage::SETTINGS), b"{broken").expect("write corrupt settings");
    let store = Storage::new(root.0.clone());
    let loaded = store.load().expect("recover corrupt records");
    assert_eq!(loaded.recovered.len(), 1);
    assert_eq!(loaded.settings.theme, Default::default());
    assert_eq!(loaded.settings.lang, "zh-CN");
    assert_eq!(loaded.settings.render_quality, RenderQuality::Quadrant2x2);
    let entries = fs::read_dir(&root.0)
        .expect("read save directory")
        .map(|entry| {
            entry
                .expect("save entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect::<Vec<_>>();
    assert!(
        entries
            .iter()
            .any(|name| name.starts_with("settings.corrupt."))
    );
}

#[test]
fn title_screen_renders_giant_block_logo_and_free_duel_backdrop_selector_works() {
    for &(width, height) in &SIZES {
        let root = TempRoot::new("royal-title");
        let mut game = App::new(CliOptions {
            lang: Some("zh-CN".into()),
            original_art_only: true,
            save_dir: Some(root.0.clone()),
            ..CliOptions::default()
        })
        .expect("create app");
        let frame = render_checked(&mut game, width, height);
        let block_glyphs = frame
            .chars()
            .filter(|c| matches!(c, '█' | '▄' | '▀'))
            .count();
        if width >= 96 {
            assert!(
                block_glyphs >= 60,
                "wide Title screen ({width}x{height}) must render giant solid-block WIZARD 101 logo (got {block_glyphs} block glyphs)"
            );
        } else {
            assert!(
                block_glyphs >= 24,
                "compact Title screen ({width}x{height}) must still render compact block logo (got {block_glyphs} block glyphs)"
            );
        }
    }

    // Verify top-rail [L] language cycle on Title + Free Duel 5th row (World Backdrop selector)
    let root = TempRoot::new("free-duel-studio");
    let mut game = App::new(CliOptions {
        lang: Some("zh-CN".into()),
        original_art_only: true,
        save_dir: Some(root.0.clone()),
        ..CliOptions::default()
    })
    .expect("create app");
    assert_eq!(game.language(), "zh-CN");
    act(&mut game, InputAction::ToggleCombatLog); // [L] cycles language on Title
    assert_eq!(game.language(), "zh-TW");
    act(&mut game, InputAction::ToggleCombatLog);
    act(&mut game, InputAction::ToggleCombatLog);
    act(&mut game, InputAction::ToggleCombatLog);
    assert_eq!(game.language(), "zh-CN");

    create_wizard_and_enter_hub(&mut game);
    act(&mut game, InputAction::NextTab); // Hub(1) Free Duel
    let frame_wc = render_checked(&mut game, 120, 40);
    assert!(contains_rendered_text(&frame_wc, "巫师城"));

    // Navigate down 4 times to row 4 (World Backdrop) and press Right -> Krokotopia
    for _ in 0..4 {
        act(&mut game, InputAction::Down);
    }
    act(&mut game, InputAction::Right);
    let frame_krok = render_checked(&mut game, 120, 40);
    assert!(
        contains_rendered_text(&frame_krok, "克罗科托皮亚"),
        "Free Duel row 4 must cycle 3D World Backdrop to Krokotopia:\n{frame_krok}"
    );
}

#[test]
fn duel_two_step_keyboard_aiming_cycles_only_legal_targets_and_esc_cancels_aim() {
    let spells = SpellCatalog::embedded();
    let fire_cat_id = spells
        .spells
        .iter()
        .find(|s| s.slug == "fire_cat")
        .expect("fire_cat SingleEnemy spell")
        .id;

    let root = TempRoot::new("two-step-aim");
    let mut game = App::new(CliOptions {
        lang: Some("zh-CN".into()),
        original_art_only: true,
        save_dir: Some(root.0.clone()),
        ..CliOptions::default()
    })
    .expect("create app");
    create_wizard_and_enter_hub(&mut game);
    start_free_duel_from_hub(&mut game, 2);

    // Ensure slot 0 of A1 is Fire Cat (1-pip SingleEnemy) and A1 has >= 1 pip
    {
        let b = game.battle_mut().expect("battle");
        if let Some(a1) = b.state.combatants.iter_mut().find(|c| {
            c.seat
                == SeatId {
                    team: TeamSide::Player,
                    slot: 0,
                }
        }) {
            a1.hand[0] = fire_cat_id;
            a1.hand_source[0] = SpellSourceKind::Trained;
            if a1.white_pips == 0 && a1.power_pips == 0 {
                a1.white_pips = 1;
            }
        }
        b.selected = Some(0);
        b.snap_target_to_legal(&spells);
    }

    // 1. First Enter on multi-enemy SingleEnemy spell enters Aiming State (does NOT cast yet!)
    act(&mut game, InputAction::Confirm);
    let aim_frame = render_checked(&mut game, 120, 40);
    assert!(
        contains_rendered_text(&aim_frame, "瞄准"),
        "entering aiming state must display aiming banner:\n{aim_frame}"
    );
    assert_eq!(
        game.battle().expect("battle").player().map(|p| p.seat),
        Some(SeatId {
            team: TeamSide::Player,
            slot: 0
        }),
        "first Enter on 2-enemy single target must enter Aiming State instead of casting blindly"
    );
    assert_eq!(
        game.battle().expect("battle").target,
        Some(SeatId {
            team: TeamSide::Enemy,
            slot: 0
        })
    );

    // 2. Right cycles strictly among legal enemies (B1 -> B2 -> B1), NEVER jumping to allies A1/A2!
    act(&mut game, InputAction::Right);
    assert_eq!(
        game.battle().expect("battle").target,
        Some(SeatId {
            team: TeamSide::Enemy,
            slot: 1
        })
    );
    act(&mut game, InputAction::Right);
    assert_eq!(
        game.battle().expect("battle").target,
        Some(SeatId {
            team: TeamSide::Enemy,
            slot: 0
        }),
        "Right in Aiming State must wrap strictly within legal enemy seats"
    );

    // 3. Esc during Aiming State cancels aiming back to Hand Selection WITHOUT opening Pause modal!
    act(&mut game, InputAction::Back);
    let hand_frame = render_checked(&mut game, 120, 40);
    assert!(
        !contains_rendered_text(&hand_frame, "决斗暂停"),
        "Esc in Aiming State must cancel aim instead of opening Pause modal:\n{hand_frame}"
    );
    assert!(
        !contains_rendered_text(&hand_frame, "瞄准"),
        "Esc in Aiming State must return to Card Selection state:\n{hand_frame}"
    );

    // 4. Enter -> Right (B2) -> Enter casts Fire Cat on B2 and advances planning to A2!
    act(&mut game, InputAction::Confirm);
    act(&mut game, InputAction::Right);
    act(&mut game, InputAction::Confirm);
    assert_eq!(
        game.battle().expect("battle").player().map(|p| p.seat),
        Some(SeatId {
            team: TeamSide::Player,
            slot: 1
        }),
        "second Enter in Aiming State must lock cast and advance to companion A2"
    );
}

#[test]
fn workshop_replay_subtab_left_right_never_traps_keyboard() {
    let root = TempRoot::new("workshop-replay-nav");
    // Seed a real saved replay so Workshop Replay sub-tab loads `loaded_replay = Some(...)`
    let puzzles = PuzzleCatalog::embedded();
    let spells = SpellCatalog::embedded();
    let gear = GearCatalog::embedded();
    let i18n = I18nCatalog::embedded();
    let seeded = Battle::new_puzzle(&puzzles.puzzles[0], &spells, &gear, &i18n, "zh-CN")
        .expect("seed puzzle battle");
    Storage::new(root.0.clone())
        .save_replay(seeded.replay())
        .expect("save seeded replay");

    let mut game = App::new(CliOptions {
        lang: Some("zh-CN".into()),
        original_art_only: true,
        save_dir: Some(root.0.clone()),
        ..CliOptions::default()
    })
    .expect("create app");
    create_wizard_and_enter_hub(&mut game);
    act(&mut game, InputAction::NextTab); // Free Duel
    act(&mut game, InputAction::NextTab); // Workshop: sub_tab 0 (Puzzles)
    act(&mut game, InputAction::Right); // sub_tab 1 (Tutorials)
    act(&mut game, InputAction::Right); // sub_tab 2 (Replays — loaded!)
    let replay_frame = render_checked(&mut game, 120, 40);
    assert!(
        contains_rendered_text(&replay_frame, "步进回放")
            || contains_rendered_text(&replay_frame, "复盘"),
        "expected Workshop Replay sub-tab:\n{replay_frame}"
    );

    // Step replay with `[` / `]` without trapping Left/Right
    act(&mut game, InputAction::StepPrev);
    act(&mut game, InputAction::StepNext);

    // Pressing Left MUST immediately leave Replays back to Tutorials (zero keyboard trap!)
    act(&mut game, InputAction::Left);
    let tut_frame = render_checked(&mut game, 120, 40);
    assert!(
        contains_rendered_text(&tut_frame, "教学") || contains_rendered_text(&tut_frame, "课程"),
        "pressing Left from loaded Replay sub-tab must return to Tutorials:\n{tut_frame}"
    );
}

#[test]
fn title_lowercase_t_cycles_theme_immediately() {
    let root = TempRoot::new("title-t-theme");
    let mut game = App::new(CliOptions {
        lang: Some("zh-CN".into()),
        original_art_only: true,
        save_dir: Some(root.0.clone()),
        ..CliOptions::default()
    })
    .expect("create app");
    let before = game.theme();
    let action = input::keyboard_action(KeyEvent::new(KeyCode::Char('t'), KeyModifiers::NONE))
        .expect("lowercase t action");
    act(&mut game, action);
    assert_eq!(
        game.theme(),
        before.next(),
        "lowercase 't' on Title screen must immediately cycle theme"
    );
}

#[test]
fn career_world_map_view_and_list_toggle_render_cleanly() {
    let root = TempRoot::new("career-map-toggle");
    let mut game = App::new(CliOptions {
        lang: Some("zh-CN".into()),
        original_art_only: true,
        save_dir: Some(root.0.clone()),
        ..CliOptions::default()
    })
    .expect("create app");
    create_wizard_and_enter_hub(&mut game);
    act(&mut game, InputAction::Confirm); // Enter Wizard City Career hub

    // Default map_view = true: 120x40 renders HD Zone Map, 80x24 gracefully falls back to list
    let map_120 = render_checked(&mut game, 120, 40);
    assert!(
        contains_rendered_text(&map_120, "区域地图"),
        "Wizard City Career hub at 120x40 must render Zone Map view by default:\n{map_120}"
    );
    assert!(
        contains_rendered_text(&map_120, "独角兽大道"),
        "Wizard City Career hub at 120x40 must show Unicorn Way:\n{map_120}"
    );
    let compact_80 = render_checked(&mut game, 80, 24);
    assert!(
        contains_rendered_text(&compact_80, "独角兽大道"),
        "Wizard City Career hub at 80x24 must show Unicorn Way:\n{compact_80}"
    );

    // Toggle [M] to list view and back to map view
    let toggle = input::keyboard_action(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE))
        .expect("m toggle action");
    assert_eq!(toggle, InputAction::ToggleMapView);
    act(&mut game, toggle);
    let list_frame = render_checked(&mut game, 120, 40);
    assert!(contains_rendered_text(&list_frame, "主线关卡列表"));

    act(&mut game, toggle);
    let map_back = render_checked(&mut game, 120, 40);
    assert!(contains_rendered_text(&map_back, "区域地图"));
    assert!(contains_rendered_text(&map_back, "独角兽大道"));
}

#[test]
fn victory_modal_offers_next_stage_and_advances_cleanly() {
    use wdt_core::DuelOutcome;
    use wdt_tui::app::modals::DuelResultState;
    use wdt_tui::widgets::hitmap::Command;

    // 1. Unit-verify 4-button (Victory + has_next_stage) vs 3-button (Defeat / Final Stage) routing
    let mut win_next = DuelResultState {
        outcome: DuelOutcome::PlayerWin,
        mode_title: "Stage 1".into(),
        first_clear: true,
        xp_gained: 25,
        gold_gained: 10,
        old_level: 1,
        new_level: 1,
        tp_gained: 0,
        unlocked_spells: Vec::new(),
        summary_note: None,
        has_next_stage: true,
        next_label: Some("▸ 下一关".into()),
        button_focus: 0,
    };
    assert_eq!(win_next.button_count(), 4);
    assert_eq!(win_next.selected_command(), Command::NextStage);
    win_next.button_focus = 1;
    assert_eq!(win_next.selected_command(), Command::PlayAgain);
    win_next.button_focus = 2;
    assert_eq!(win_next.selected_command(), Command::CoachReview);
    win_next.button_focus = 3;
    assert_eq!(win_next.selected_command(), Command::Back);

    let mut defeat_state = win_next.clone();
    defeat_state.outcome = DuelOutcome::EnemyWin;
    defeat_state.button_focus = 0;
    assert_eq!(defeat_state.button_count(), 3);
    assert_eq!(defeat_state.selected_command(), Command::PlayAgain);

    let mut final_win = win_next;
    final_win.has_next_stage = false;
    final_win.button_focus = 0;
    assert_eq!(final_win.button_count(), 3);
    assert_eq!(final_win.selected_command(), Command::PlayAgain);

    // 2. End-to-end: beat Puzzle #0 -> default focus is NextStage ("下一题") -> Enter launches Puzzle #1!
    let root = TempRoot::new("next-stage-e2e");
    let mut game = App::new(CliOptions {
        lang: Some("zh-CN".into()),
        original_art_only: true,
        save_dir: Some(root.0.clone()),
        ..CliOptions::default()
    })
    .expect("create app");
    act(&mut game, InputAction::Speed); // Fast
    act(&mut game, InputAction::Speed); // Instant

    create_wizard_and_enter_hub(&mut game);
    act(&mut game, InputAction::NextTab);
    act(&mut game, InputAction::NextTab);
    act(&mut game, InputAction::Confirm); // Puzzle #0
    let first_title = game.battle().expect("puzzle 0 battle").title.clone();

    let deadline = Instant::now() + Duration::from_secs(5);
    let mut saw_next = false;
    let mut last_frame = String::new();
    for _ in 0..20 {
        act(&mut game, InputAction::Confirm);
        while Instant::now() < deadline {
            game.update(Instant::now() + Duration::from_secs(1))
                .expect("tick battle");
            last_frame = render_checked(&mut game, 120, 40);
            if contains_rendered_text(&last_frame, "下一题") {
                saw_next = true;
                break;
            }
            if !contains_rendered_text(&last_frame, "敌方思考中")
                && !contains_rendered_text(&last_frame, "3D施法演出")
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        if saw_next {
            break;
        }
    }
    assert!(
        saw_next,
        "Puzzle #0 victory modal must display Next Puzzle button:\n{last_frame}"
    );

    // Press Enter on default focus (0 = NextStage) -> seamlessly enters Puzzle #1!
    act(&mut game, InputAction::Confirm);
    let second_title = game
        .battle()
        .expect("NextStage must launch Puzzle #1 directly")
        .title
        .clone();
    assert_ne!(
        first_title, second_title,
        "pressing Enter on NextStage must advance from Puzzle #0 ({first_title}) to Puzzle #1 ({second_title})"
    );
    render_checked(&mut game, 120, 40);
}
