// SPDX-License-Identifier: GPL-3.0-only

use std::io::{self, stdout};

use crossterm::{
    event::{
        self, DisableFocusChange, DisableMouseCapture, EnableFocusChange, EnableMouseCapture, Event,
    },
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{Terminal, backend::CrosstermBackend};
use wdt_tui::{app, cli, input, presenter};

fn main() -> io::Result<()> {
    let options = match cli::parse(std::env::args().skip(1)) {
        Ok(cli::ParseResult::Run(options)) => options,
        Ok(cli::ParseResult::Print(text)) => {
            println!("{text}");
            return Ok(());
        }
        Err(error) => {
            eprintln!("{error}\n\n{}", cli::usage());
            std::process::exit(2);
        }
    };

    std::panic::set_hook(Box::new(|info| {
        let _ = disable_raw_mode();
        let _ = execute!(
            stdout(),
            DisableMouseCapture,
            DisableFocusChange,
            LeaveAlternateScreen
        );
        eprintln!("{info}");
    }));

    enable_raw_mode()?;
    execute!(
        stdout(),
        EnterAlternateScreen,
        EnableMouseCapture,
        EnableFocusChange
    )?;
    let backend = CrosstermBackend::new(stdout());
    let result = (|| {
        let mut terminal = Terminal::new(backend)?;
        let mut state = app::App::new(options)?;
        let mut running = true;
        while running {
            let now = std::time::Instant::now();
            terminal.draw(|frame| {
                let area = frame.area();
                app::render(frame.buffer_mut(), area, &mut state);
            })?;
            let elapsed = now.elapsed();
            if elapsed < presenter::FRAME {
                let timeout = presenter::FRAME - elapsed;
                if event::poll(timeout)? {
                    match event::read()? {
                        Event::Key(key) => {
                            if let Some(action) = input::keyboard_action(key) {
                                running = !state.handle_input(action)?;
                            }
                        }
                        Event::Mouse(mouse) => {
                            if let Some(action) = app::mouse::action(mouse) {
                                running = !state.handle_input(action)?;
                            }
                        }
                        Event::FocusLost => state.input_focus(false),
                        Event::FocusGained => state.input_focus(true),
                        _ => {}
                    }
                }
            }
            state.update(std::time::Instant::now())?;
        }
        Ok::<_, io::Error>(())
    })();
    disable_raw_mode()?;
    execute!(
        stdout(),
        DisableMouseCapture,
        DisableFocusChange,
        LeaveAlternateScreen
    )?;
    result
}
