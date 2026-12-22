#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod feeds;
mod model;
mod platform;
mod store;

use model::{Event, Provider, State};
use platform::Toast;
use std::{fs, path::PathBuf, process::ExitCode, time::Duration};

const HELP: &str = "\
Reset Bell: notifications when Claude Code, Codex or Antigravity limits are reset

Usage: reset-bell [option]
  (no option)           run in the system tray or menu bar
  --check               print the latest resets and the state of each tracker
  --test-notification   show a sample notification
  --uninstall           remove settings, start at login and the Windows registration
  --version             print the version";

fn main() -> ExitCode {
    let argument = std::env::args().nth(1);
    if argument.is_some() {
        platform::attach_console();
    }
    let result = match argument.as_deref() {
        None => data_dir().and_then(app::run),
        Some("--check") => check(),
        Some("--test-notification") => data_dir().and_then(|dir| {
            platform::register_app(&dir)?;
            platform::show(&sample_toast())?;
            // macOS delivers in the background.
            std::thread::sleep(Duration::from_secs(if cfg!(target_os = "macos") { 5 } else { 1 }));
            println!("Notification sent.");
            Ok(())
        }),
        Some("--uninstall") => uninstall(),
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
    for (name, result) in feeds::fetch_all() {
        match result {
            Ok(found) => {
                working += 1;
                println!("ok      {name}: {} entries", found.len());
                events.extend(found);
            }
            Err(error) => println!("failed  {name}: {error}"),
        }
    }
    state.absorb(events, chrono::Utc::now());
    println!();
    for provider in Provider::ALL {
        match state.latest(provider) {
            Some(event) => {
                let toast = toast_for(event);
                println!("{}\n  {}\n  {}", toast.title, toast.body, toast.footer);
                println!("  {}", toast.url.as_deref().unwrap_or("no link"));
            }
            None => println!("{}: no reset on record", provider.name()),
        }
    }
    if working == 0 { Err("no tracker could be reached".into()) } else { Ok(()) }
}

fn local_time(time: chrono::DateTime<chrono::Utc>) -> String {
    time.with_timezone(&chrono::Local).format("%b %-d, %-I:%M %p").to_string()
}

fn toast_for(event: &Event) -> Toast {
    let body = match event.usable_until {
        Some(until) => format!("Use it by {}. {}", local_time(until), event.text),
        None => event.text.clone(),
    };
    Toast {
        title: event.headline(),
        body,
        footer: format!("via {} · {}", event.source, local_time(event.date)),
        url: event.url.clone(),
    }
}

fn sample_toast() -> Toast {
    Toast {
        title: "Test: this is how a reset looks".into(),
        body: "The announcement's text appears here. Click to open the original post.".into(),
        footer: "Reset Bell".into(),
        url: Some("https://github.com/eric-rolph/reset-bell".into()),
    }
}
