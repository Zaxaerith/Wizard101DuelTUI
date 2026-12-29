// SPDX-License-Identifier: GPL-3.0-only

use std::{
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use ratatui::{
    Terminal,
    backend::TestBackend,
    layout::{Position, Rect},
};

use wdt_tui::{
    app::{self, App},
    cli::CliOptions,
    input::InputAction,
    storage::{self, Storage},
    widgets::{
        equal_slots,
        hitmap::{Target, UiHitMap},
    },
};

fn temp_root(label: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "wdt-{label}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos()
    ))
}

fn contains_rendered_text(frame: &str, expected: &str) -> bool {
    let compact = |text: &str| {
        text.chars()
            .filter(|character| !character.is_whitespace())
            .collect::<String>()
    };
    compact(frame).contains(&compact(expected))
}

#[test]
fn spiral_map_and_career_render_at_all_contract_sizes() {
    for (width, height) in [
        (60, 18),
        (80, 24),
        (96, 28),
        (120, 40),
        (160, 48),
        (121, 41),
        (137, 38),
    ] {
        let root = temp_root("career");
        fs::create_dir_all(&root).expect("create career save directory");
        let mut app = App::new(CliOptions {
            lang: Some("en".into()),
            save_dir: Some(root.clone()),
            ..CliOptions::default()
        })
        .expect("create career app");
        let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("test terminal");
        terminal
            .draw(|frame| {
                let area = frame.area();
                app::render(frame.buffer_mut(), area, &mut app)
            })
            .expect("render title");
        // First-time Play enters WizardCreate -> Confirm creates wizard & opens Spiral Map
        app.handle_input(InputAction::Confirm)
            .expect("open wizard create");
        app.handle_input(InputAction::Confirm)
            .expect("create wizard and open play hub");
        terminal
            .draw(|frame| {
                let area = frame.area();
                app::render(frame.buffer_mut(), area, &mut app)
            })
            .expect("render spiral map");
        app.handle_input(InputAction::Confirm)
            .expect("open selected world");
        terminal
            .draw(|frame| {
                let area = frame.area();
                app::render(frame.buffer_mut(), area, &mut app)
            })
            .expect("render career encounters");
        let text = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(text.to_ascii_lowercase().contains("unicorn"));
        assert!(!text.contains("Completed false"));
        for blocked in ['♦', '♠', '♥', '♣', '❖', '✦', '◆', '◈', '★'] {
            assert!(!text.contains(blocked));
        }
        fs::remove_dir_all(root).expect("remove career save directory");
    }
}

#[test]
fn integer_seat_geometry_and_title_render_at_all_contract_sizes() {
    for (width, height) in [
        (60, 18),
        (80, 24),
        (96, 28),
        (120, 40),
        (160, 48),
        (121, 41),
        (137, 38),
    ] {
        let area = Rect::new(0, 0, width, height);
        let slots = equal_slots(area, 4);
        assert_eq!(slots.len(), 4);
        assert!(
            slots
                .windows(2)
                .all(|pair| pair[0].width == pair[1].width && pair[0].height == pair[1].height)
        );

        let root = temp_root("render");
        fs::create_dir_all(&root).expect("create render save directory");
        let options = CliOptions {
            save_dir: Some(root.clone()),
            ..CliOptions::default()
        };
        let mut app = App::new(options).expect("create UI app");
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).expect("test terminal");
        terminal
            .draw(|frame| {
                let area = frame.area();
                app::render(frame.buffer_mut(), area, &mut app)
            })
            .expect("render title");
        let text = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        for blocked in ['♦', '♠', '♥', '♣', '❖', '✦', '◆', '◈', '★'] {
            assert!(!text.contains(blocked));
        }
        fs::remove_dir_all(root).expect("remove render save directory");
    }
}

#[test]
fn hover_and_right_click_mouse_actions_work_without_casting() {
    let mut hits = UiHitMap::default();
    hits.add(Target::Card(3), Rect::new(4, 5, 12, 4));
    assert_eq!(hits.hit(Position::new(5, 6)), Some(Target::Card(3)));
    assert_eq!(hits.hit(Position::new(3, 6)), None);

    let hover = wdt_tui::app::mouse::action(crossterm::event::MouseEvent {
        kind: crossterm::event::MouseEventKind::Moved,
        column: 5,
        row: 6,
        modifiers: crossterm::event::KeyModifiers::empty(),
    })
    .expect("hover action");
    assert_eq!(hover, InputAction::Hover(Position::new(5, 6)));

    let rclick = wdt_tui::app::mouse::action(crossterm::event::MouseEvent {
        kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Right),
        column: 5,
        row: 6,
        modifiers: crossterm::event::KeyModifiers::empty(),
    })
    .expect("right click action");
    assert_eq!(rclick, InputAction::RightClick(Position::new(5, 6)));
}

#[test]
fn mouse_click_hover_and_right_click_flow_in_live_duel() {
    let root = temp_root("mouse-duel");
    fs::create_dir_all(&root).expect("create mouse duel save dir");
    let mut app = App::new(CliOptions {
        save_dir: Some(root.clone()),
        ..CliOptions::default()
    })
    .expect("create app");
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).expect("test terminal");
    terminal
        .draw(|f| {
            let area = f.area();
            app::render(f.buffer_mut(), area, &mut app);
        })
        .expect("render title");

    // Title -> WizardCreate -> Spiral Map -> Career -> Unicorn Way duel
    app.handle_input(InputAction::Confirm)
        .expect("open wizard create");
    app.handle_input(InputAction::Confirm)
        .expect("create wizard & open hub");
    app.handle_input(InputAction::Confirm).expect("open career");
    app.handle_input(InputAction::Confirm)
        .expect("start unicorn_way");
    terminal
        .draw(|f| {
            let area = f.area();
            app::render(f.buffer_mut(), area, &mut app);
        })
        .expect("render duel circle");

    // Hover and right-click card slot 0 via live hitbox, then right-click arena for Pause
    let card_pos = app
        .hits()
        .entries()
        .iter()
        .find(|h| h.target == Target::Card(0))
        .map(|h| Position::new(h.area.x + 1, h.area.y + 1))
        .unwrap_or(Position::new(16, 35));
    app.handle_input(InputAction::Hover(card_pos))
        .expect("hover card");
    app.handle_input(InputAction::RightClick(card_pos))
        .expect("right click discard card");
    terminal
        .draw(|f| {
            let area = f.area();
            app::render(f.buffer_mut(), area, &mut app);
        })
        .expect("render after right click");
    app.handle_input(InputAction::RightClick(Position::new(40, 14)))
        .expect("right click open pause");
    let text = terminal
        .draw(|f| {
            let area = f.area();
            app::render(f.buffer_mut(), area, &mut app);
        })
        .expect("render pause")
        .buffer
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(
        contains_rendered_text(&text, "决斗暂停") || contains_rendered_text(&text, "PAUSED"),
        "right-clicking the arena did not open the pause modal:\n{text}"
    );
    fs::remove_dir_all(root).expect("remove mouse duel save dir");
}

#[test]
fn corrupt_records_are_backed_up_and_defaulted() {
    let root = temp_root("corrupt");
    fs::create_dir_all(&root).expect("create temp save directory");
    fs::write(root.join(storage::SETTINGS), b"{broken").expect("write corrupt record");
    let store = Storage::new(root.clone());
    let (record, backup) = store
        .read::<serde_json::Value>(storage::SETTINGS)
        .expect("recover corrupt record");
    assert!(record.is_none());
    let backup = backup.expect("corrupt backup");
    assert!(
        backup
            .file_name()
            .expect("backup name")
            .to_string_lossy()
            .contains(".corrupt.")
    );
    let loaded = store.load().expect("load defaults");
    assert_eq!(loaded.career, Default::default());
    assert_eq!(loaded.career.wizard.level, 1);
    assert_eq!(loaded.settings.lang, "zh-CN");
    fs::remove_dir_all(root).expect("remove temp save directory");
}
