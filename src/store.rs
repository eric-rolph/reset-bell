//! Loads and saves the app's state.

use reset_bell_core::model::State;
use std::io::{self, Write};
use std::{fs, path::Path, thread, time::Duration};

pub fn load(dir: &Path) -> State {
    let path = dir.join("state.json");
    let mut json = fs::read(&path);
    // Another program, such as a backup, may hold the file for a moment.
    for _ in 0..10 {
        match &json {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                thread::sleep(Duration::from_millis(500));
                json = fs::read(&path);
            }
            _ => break,
        }
    }
    let json = match json {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return State::default(),
        other => other,
    };
    let state = json
        .map_err(|e| e.to_string())
        .and_then(|json| serde_json::from_slice(&json).map_err(|e| e.to_string()));
    state.unwrap_or_else(|error| {
        eprintln!("starting over, {} is unreadable: {error}", path.display());
        let _ = fs::rename(&path, dir.join("state.unreadable.json"));
        State::default()
    })
}

/// Replaces the file in one step, so a crash or power cut cannot leave half of it behind.
pub fn save(dir: &Path, state: &State) -> io::Result<()> {
    let temporary = dir.join("state.json.tmp");
    let mut file = fs::File::create(&temporary)?;
    file.write_all(&serde_json::to_vec_pretty(state)?)?;
    file.sync_all()?;
    drop(file);
    fs::rename(temporary, dir.join("state.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_loads_and_recovers_from_damage() {
        let dir = std::env::temp_dir().join(format!("reset-bell-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        assert!(!load(&dir).initialized);

        let mut state = State { initialized: true, ..State::default() };
        state.settings.codex = false;
        save(&dir, &state).unwrap();
        save(&dir, &state).unwrap();
        let back = load(&dir);
        assert!(back.initialized && !back.settings.codex);

        fs::write(dir.join("state.json"), "{ half").unwrap();
        assert!(!load(&dir).initialized);
        assert!(dir.join("state.unreadable.json").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    /// For example while a backup program reads it.
    #[cfg(windows)]
    #[test]
    fn a_file_in_use_is_not_a_first_run() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("reset-bell-busy-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        save(&dir, &State { initialized: true, ..State::default() }).unwrap();
        let busy = fs::OpenOptions::new().read(true).share_mode(0).open(dir.join("state.json"));
        let busy = busy.unwrap();
        let other = thread::spawn(move || {
            thread::sleep(Duration::from_millis(700));
            drop(busy);
        });
        assert!(load(&dir).initialized);
        other.join().unwrap();
        fs::remove_dir_all(dir).unwrap();
    }
}
