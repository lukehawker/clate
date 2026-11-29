//! Running the app in the terminal: setting it up, the event loop, handing
//! the terminal to an external editor and back, and putting the terminal
//! back how it was on exit, on error and on panic.

use std::io;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event as TermEvent, KeyEventKind};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};

use crate::app::Action;
use crate::external::{self, External};
use crate::session::Session;
use crate::ui;
use crate::watch::{self, Event};

/// Run the app until it quits.
pub fn run(mut app: Session) -> io::Result<()> {
    // `try_init` also installs a panic hook that restores the terminal.
    let mut terminal = match ratatui::try_init() {
        Ok(terminal) => terminal,
        Err(e) => {
            ratatui::restore();
            return Err(e);
        }
    };
    let result = event_loop(&mut terminal, &mut app);
    ratatui::restore();
    result
}

/// Lets the thread that reads keys be paused, so an external editor gets
/// the keys while it runs.
#[derive(Default)]
struct Input {
    paused: AtomicBool,
    /// Set by the thread once it has stopped reading.
    parked: AtomicBool,
}

impl Input {
    /// Stop reading keys, and wait (briefly) until the thread has.
    fn pause(&self) {
        self.paused.store(true, Ordering::SeqCst);
        let start = Instant::now();
        while !self.parked.load(Ordering::SeqCst) && start.elapsed() < Duration::from_millis(500) {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn resume(&self) {
        self.paused.store(false, Ordering::SeqCst);
    }
}

fn event_loop(terminal: &mut DefaultTerminal, app: &mut Session) -> io::Result<()> {
    let (tx, rx) = mpsc::channel::<Event>();
    let input = Arc::new(Input::default());

    let keys = tx.clone();
    let reader = Arc::clone(&input);
    std::thread::spawn(move || {
        loop {
            if reader.paused.load(Ordering::SeqCst) {
                reader.parked.store(true, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }
            reader.parked.store(false, Ordering::SeqCst);
            // Waiting with a timeout, rather than reading, so a pause is
            // noticed before the next key is taken.
            match event::poll(Duration::from_millis(50)) {
                Ok(true) => {}
                Ok(false) => continue,
                Err(_) => break,
            }
            if reader.paused.load(Ordering::SeqCst) {
                continue;
            }
            let event = match event::read() {
                Ok(TermEvent::Key(key)) if key.kind != KeyEventKind::Release => Event::Key(key),
                Ok(TermEvent::Resize(..)) => Event::Resize,
                Ok(_) => continue,
                Err(_) => break,
            };
            if keys.send(event).is_err() {
                break;
            }
        }
    });

    let start_watching = |app: &Session| {
        watch::watch(
            &app.watched_files(),
            &app.watched_folders(),
            app.reload_delay(),
            watch::file_events(tx.clone()),
        )
        .ok()
    };
    let mut watcher = start_watching(app);
    let mut told_which_editor = false;

    loop {
        terminal.draw(|frame| ui::render_session(app, frame))?;
        let Ok(event) = rx.recv() else {
            break;
        };
        match event {
            Event::Key(key) => {
                if let Some(action) = app.action_for_key(&key) {
                    app.update(action);
                }
            }
            Event::Resize => {}
            Event::Files(paths) => app.update(Action::FilesChanged(paths)),
        }
        if let Some(external) = app.take_external() {
            let settings = app.external_editor();
            input.pause();
            let result = run_editor(terminal, &settings, &external);
            input.resume();
            // An editor that was found, rather than chosen, is said once,
            // with how to choose another.
            let result = result.map(|editor| {
                (!editor.from_environment && !told_which_editor).then(|| {
                    told_which_editor = true;
                    format!("Used {}: set $EDITOR to change it.", editor.program)
                })
            });
            app.external_done(&external, result);
        }
        if app.should_quit() {
            break;
        }
        if app.take_watch_changed() {
            drop(watcher.take());
            watcher = start_watching(app);
        }
    }
    drop(watcher);
    Ok(())
}

/// Hand the terminal to the external editor until it exits, then take it
/// back. Returns the editor that ran, or why it couldn't.
fn run_editor(
    terminal: &mut DefaultTerminal,
    settings: &clate_core::config::ExternalEditor,
    external: &External,
) -> Result<external::EditorCommand, String> {
    let editor = external::command(
        settings,
        |name| std::env::var(name).ok(),
        external::installed,
        external,
    )?;
    let mut stdout = io::stdout();
    // Drawing hides the cursor, and some editors (like nano) don't show it
    // again themselves. The next draw hides it again.
    let _ = terminal.show_cursor();
    let _ = disable_raw_mode();
    let _ = execute!(stdout, LeaveAlternateScreen);
    let status = Command::new(&editor.program).args(&editor.args).status();
    let _ = execute!(stdout, EnterAlternateScreen);
    let _ = enable_raw_mode();
    let _ = terminal.clear();
    let program = &editor.program;
    match status {
        Ok(status) if status.success() => Ok(editor),
        Ok(status) => Err(format!("{program} stopped with {status}")),
        Err(e) => Err(format!("couldn't run {program}: {e}")),
    }
}
