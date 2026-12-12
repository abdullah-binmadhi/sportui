mod app;
mod diagnostics;
mod domain;
mod mock;
mod playback;
mod providers;
mod service;
mod storage;
mod ui;
mod updates;

use std::{
    io::{self, Stdout},
    panic,
};

use anyhow::{Context, Result};
use crossterm::{
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{Terminal, backend::CrosstermBackend};

type Tui = Terminal<CrosstermBackend<Stdout>>;

struct TerminalGuard {
    terminal: Tui,
}

impl TerminalGuard {
    fn new() -> Result<Self> {
        enable_raw_mode().context("enabling terminal raw mode")?;
        let mut stdout = io::stdout();
        if let Err(error) = execute!(
            stdout,
            EnterAlternateScreen,
            crossterm::event::EnableMouseCapture
        ) {
            let _ = disable_raw_mode();
            let _ = execute!(
                io::stdout(),
                crossterm::event::DisableMouseCapture,
                LeaveAlternateScreen
            );
            return Err(error).context("entering terminal UI mode");
        }

        match Terminal::new(CrosstermBackend::new(stdout)) {
            Ok(terminal) => Ok(Self { terminal }),
            Err(error) => {
                let _ = disable_raw_mode();
                let _ = execute!(io::stdout(), LeaveAlternateScreen);
                Err(error).context("creating terminal backend")
            }
        }
    }

    fn terminal(&mut self) -> &mut Tui {
        &mut self.terminal
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(
            self.terminal.backend_mut(),
            crossterm::event::DisableMouseCapture,
            LeaveAlternateScreen
        );
        let _ = self.terminal.show_cursor();
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let arguments = std::env::args().skip(1).collect::<Vec<_>>();
    if arguments.iter().any(|argument| argument == "--version") {
        let target = option_env!("SPORTUI_TARGET")
            .map(str::to_owned)
            .unwrap_or_else(|| format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH));
        println!(
            "sportui {} ({}; {}; {}; {})",
            env!("CARGO_PKG_VERSION"),
            option_env!("SPORTUI_BUILD_CHANNEL").unwrap_or("source"),
            option_env!("SPORTUI_COMMIT_SHA").unwrap_or("unknown commit"),
            option_env!("SPORTUI_BUILD_DATE").unwrap_or("unknown build date"),
            target
        );
        return Ok(());
    }

    if arguments.iter().any(|argument| argument == "--diagnose") {
        return diagnostics::run().await;
    }

    install_panic_hook();
    let mut terminal = TerminalGuard::new()?;
    app::App::default().run(terminal.terminal()).await
}

fn install_panic_hook() {
    let previous_hook = panic::take_hook();
    panic::set_hook(Box::new(move |panic_info| {
        let _ = disable_raw_mode();
        let _ = execute!(
            io::stdout(),
            crossterm::event::DisableMouseCapture,
            LeaveAlternateScreen
        );
        previous_hook(panic_info);
    }));
}
