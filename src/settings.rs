//! What Euterpe remembers between two starts.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

const RECENT: usize = 8;

/// `%APPDATA%\Euterpe`, or `EUTERPE_HOME` for tests.
pub fn dir() -> Option<PathBuf> {
    if let Some(home) = std::env::var_os("EUTERPE_HOME") {
        return Some(home.into());
    }
    let base = std::env::var_os("APPDATA").or_else(|| std::env::var_os("XDG_CONFIG_HOME"));
    Some(PathBuf::from(base?).join("Euterpe"))
}

/// Writes next to the file first, so a crash cannot leave half of it.
pub fn write_safely(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    std::fs::write(&part, text)?;
    std::fs::rename(&part, path)
}

pub struct Settings(Value);

impl Settings {
    pub fn load() -> Self {
        let text = dir().and_then(|d| std::fs::read_to_string(d.join("settings.json")).ok());
        Self(text.and_then(|t| serde_json::from_str(&t).ok()).filter(Value::is_object).unwrap_or(json!({})))
    }

    fn save(&self) {
        if let Some(dir) = dir() {
            let _ = write_safely(&dir.join("settings.json"), &format!("{:#}", self.0));
        }
    }

    /// The name of a theme, or nothing to follow the system.
    pub fn theme(&self) -> Option<&str> {
        self.0["theme"].as_str()
    }

    pub fn set_theme(&mut self, name: Option<&str>) {
        self.0["theme"] = json!(name);
        self.save();
    }

    /// Something that is off until the user turns it on.
    pub fn flag(&self, name: &str) -> bool {
        self.0[name].as_bool().unwrap_or(false)
    }

    pub fn flip(&mut self, name: &str) {
        self.0[name] = json!(!self.flag(name));
        self.save();
    }

    pub fn recent(&self) -> Vec<PathBuf> {
        self.0["recent"].as_array().into_iter().flatten().filter_map(|p| p.as_str().map(PathBuf::from)).collect()
    }

    pub fn used(&mut self, path: &Path) {
        let mut all = self.recent();
        all.retain(|p| p != path);
        all.insert(0, path.into());
        all.truncate(RECENT);
        self.0["recent"] = json!(all);
        self.save();
    }
}
