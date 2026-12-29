#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod fetch;
mod platform;
mod store;
mod update;

use reset_bell_core::messages;
use reset_bell_core::model::{Provider, State};
use std::io::Write;
use std::{fs, path::PathBuf, process::ExitCode};

const HELP: &str = "\
Reset Bell: notifications when Claude Code, Codex or Antigravity limits are reset

Usage: reset-bell [option]
  (no option)           run in the system tray or menu bar
  --check               print the latest resets and the state of each tracker
  --test-notification   show a sample notification
  --uninstall           remove settings, start at login and the Windows registration
  --licenses            print the licenses of the software that this app contains
  --version             print the version";

pub const FROM_NOTIFICATION: &str = "--from-notification";
pub const UPDATED: &str = "--updated";

fn main() -> ExitCode {
    // The Store version is started like this by a click on a notification without a link.
    let first = std::env::args().nth(1);
    let from_notification = first.as_deref() == Some(FROM_NOTIFICATION);
    let updated = first.as_deref() == Some(UPDATED);
    let argument = first.filter(|_| !from_notification && !updated);
    if argument.is_some() {
        platform::attach_console();
    }
    let result = match argument.as_deref() {
        None => data_dir().and_then(|dir| app::run(dir, from_notification, updated)),
        Some("--check") => check(),
        Some("--test-notification") => data_dir().and_then(|dir| {
            platform::register_app(&dir)?;
            platform::show(messages::sample())?;
            platform::finish()?;
            println!("Notification sent.");
            Ok(())
        }),
        Some("--uninstall") => uninstall(),
        Some("--licenses") => {
            let text = include_str!("../THIRD-PARTY-LICENSES.txt");
            // Not an error: a reader such as `more` may quit before the end.
            let _ = std::io::stdout().write_all(text.as_bytes());
            Ok(())
        }
        Some("--version") => {
            println!("reset-bell {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("--help" | "-h") => {
            println!("{HELP}");
            Ok(())
        }
        Some(other) => Err(format!("unknown option {other}\n\n{HELP}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            if argument.is_none() {
                platform::alert(&format!("Reset Bell cannot start.\n\n{error}"));
            }
            ExitCode::FAILURE
        }
    }
}

fn data_dir() -> Result<PathBuf, String> {
    let dir = std::env::var_os("RESET_BELL_DATA_DIR")
        .map(PathBuf::from)
        .or_else(platform::data_dir)
        .ok_or("cannot find a folder for settings")?;
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(dir)
}

fn uninstall() -> Result<(), String> {
    let dir = data_dir()?;
    // Released right away: this only makes sure that no running copy writes the files again.
    if app::lock(&dir)?.is_none() {
        return Err("Reset Bell is running. Quit it from its menu first.".into());
    }
    platform::set_start_at_login(false)?;
    platform::unregister_app();
    for file in ["state.json", "state.json.tmp", "state.unreadable.json", "icon.png", "lock"] {
        match fs::remove_file(dir.join(file)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(format!("{file}: {e}"));
            }
            _ => {}
        }
    }
    let _ = fs::remove_dir(dir);
    println!("Removed. You can now delete the app itself.");
    Ok(())
}

fn check() -> Result<(), String> {
    let mut state = State::default();
    let mut events = Vec::new();
    let mut working = 0;
    for (name, result) in fetch::fetch_all() {
        match result {
            Ok(found) => {
                working += 1;
                println!("ok      {name}: {} entries", found.len());
                events.extend(found);
            }
            Err(error) => println!("failed  {name}: {error}"),
        }
    }
    let now = chrono::Utc::now();
    state.absorb(events, now);
    println!();
    for provider in Provider::ALL {
        match state.latest(provider) {
            Some(event) => {
                let toast = messages::one(event, now);
                println!("{}\n  {}\n  {}", toast.title, toast.body, toast.footer);
                println!("  {}", toast.url.as_deref().unwrap_or("no link"));
            }
            None => println!("{}: no reset on record", provider.name()),
        }
    }
    let upcoming = state.upcoming(now);
    if !upcoming.is_empty() {
        println!("\nUpcoming resets:");
        for event in upcoming {
            println!(
                "  {}\n    {}",
                messages::upcoming_line(event, now),
                event.url.as_deref().unwrap_or("no link")
            );
        }
    }
    println!("\nSaved resets you may still have:");
    for event in state.saved(now) {
        println!(
            "  {}\n    {}",
            messages::saved_line(event, now),
            event.url.as_deref().unwrap_or("no link")
        );
    }
    if working == 0 { Err("no tracker could be reached".into()) } else { Ok(()) }
}
