//! Loads and saves the app's state.

use reset_bell_core::model::State;
use std::{fs, io, path::Path};

pub fn load(dir: &Path) -> State {
    let path = dir.join("state.json");
    let Ok(json) = fs::read(&path) else { return State::default() };
    serde_json::from_slice(&json).unwrap_or_else(|error| {
        eprintln!("starting over, {} is unreadable: {error}", path.display());
        let _ = fs::rename(&path, dir.join("state.unreadable.json"));
        State::default()
    })
}

/// Replaces the file in one step, so a crash or power cut cannot leave half of it behind.
pub fn save(dir: &Path, state: &State) -> io::Result<()> {
    let temporary = dir.join("state.json.tmp");
    fs::write(&temporary, serde_json::to_vec_pretty(state)?)?;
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
}
