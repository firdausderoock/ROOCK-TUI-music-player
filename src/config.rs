//! TOML config in the platform config dir. Invalid values fall back to defaults.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::library::database::DupMode;
use crate::types::{ArtMode, RepeatMode, VisMode};

/// Theme names in `t` cycle order (UI_SPEC §7.1). Aliases are accepted but not cycled.
pub const THEMES: &[&str] = &[
    "aura",
    "cyberpunk",
    "matrix",
    "dracula",
    "sunset",
    "monochrome",
    "nord",
    "gruvbox",
    "gruvbox-light",
    "catppuccin-mocha",
    "catppuccin-macchiato",
    "catppuccin-frappe",
    "catppuccin-latte",
];

/// Canonical theme name for `name` (case-insensitive; `catppuccin` → mocha), if known.
pub fn resolve_theme(name: &str) -> Option<&'static str> {
    let n = name.to_ascii_lowercase();
    if n == "catppuccin" {
        return Some("catppuccin-mocha");
    }
    THEMES.iter().copied().find(|t| *t == n)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub theme: String,
    pub visualizer: VisMode,
    /// 0..=100
    pub volume: u8,
    pub muted: bool,
    pub fps: u32,
    pub fft_size: usize,
    pub bands: usize,
    pub sensitivity: f32,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub show_hidden: bool,
    pub last_dir: Option<PathBuf>,
    pub artwork: ArtMode,
    /// Output device name (substring match, case-insensitive); None = system default.
    pub output_device: Option<String>,
    /// Duplicates found when adding to a playlist: "ask", "skip" or "replace".
    pub playlist_duplicates: String,
    /// Extra key bindings: action name -> key specs, e.g. `next = ["ctrl+right"]`.
    /// Kept last: TOML tables must follow plain values.
    pub keys: std::collections::BTreeMap<String, Vec<String>>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: "aura".into(),
            visualizer: VisMode::Orbit,
            volume: 70,
            muted: false,
            fps: 30,
            fft_size: 4096,
            bands: 64,
            sensitivity: 1.0,
            shuffle: false,
            repeat: RepeatMode::Off,
            show_hidden: false,
            last_dir: None,
            artwork: ArtMode::HalfBlock,
            output_device: None,
            playlist_duplicates: "ask".into(),
            keys: Default::default(),
        }
    }
}

pub fn dirs() -> Option<directories::ProjectDirs> {
    directories::ProjectDirs::from("dev", "deroock", "roock")
}

pub fn config_path() -> Option<PathBuf> {
    dirs().map(|d| d.config_dir().join("config.toml"))
}

impl Config {
    /// Clamp/replace invalid values. Returns warnings for the log.
    pub fn sanitize(&mut self) -> Vec<String> {
        let d = Config::default();
        let mut w = Vec::new();
        match resolve_theme(&self.theme) {
            Some(t) => self.theme = t.into(),
            None => {
                w.push(format!("unknown theme '{}', using {}", self.theme, d.theme));
                self.theme = d.theme.clone();
            }
        }
        if self.volume > 100 {
            w.push("volume > 100, clamped".into());
            self.volume = 100;
        }
        if !(15..=60).contains(&self.fps) {
            w.push(format!("fps {} out of 15..=60", self.fps));
            self.fps = self.fps.clamp(15, 60);
        }
        if !self.fft_size.is_power_of_two() || !(512..=16384).contains(&self.fft_size) {
            w.push(format!("fft_size {} invalid", self.fft_size));
            self.fft_size = d.fft_size;
        }
        if !(8..=256).contains(&self.bands) {
            w.push(format!("bands {} out of 8..=256", self.bands));
            self.bands = d.bands;
        }
        if !self.sensitivity.is_finite() || self.sensitivity <= 0.0 {
            self.sensitivity = d.sensitivity;
        }
        match DupMode::parse(&self.playlist_duplicates) {
            Some(m) => self.playlist_duplicates = DupMode::NAMES[m as usize].into(),
            None => {
                w.push(format!(
                    "unknown playlist_duplicates '{}', using {}",
                    self.playlist_duplicates, d.playlist_duplicates
                ));
                self.playlist_duplicates = d.playlist_duplicates.clone();
            }
        }
        w
    }

    pub fn dup_mode(&self) -> DupMode {
        DupMode::parse(&self.playlist_duplicates).unwrap_or_default()
    }

    pub fn load_from(path: &Path) -> (Self, Vec<String>) {
        let mut cfg = match std::fs::read_to_string(path) {
            Ok(s) => match toml::from_str::<Config>(&s) {
                Ok(c) => c,
                Err(e) => {
                    return (
                        Config::default(),
                        vec![format!("invalid config {}: {e}", path.display())],
                    );
                }
            },
            Err(_) => Config::default(),
        };
        let w = cfg.sanitize();
        (cfg, w)
    }

    pub fn load() -> (Self, Vec<String>) {
        match config_path() {
            Some(p) => Self::load_from(&p),
            None => (Config::default(), vec!["no config directory".into()]),
        }
    }

    pub fn save_to(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, toml::to_string_pretty(self)?)?;
        std::fs::rename(tmp, path)?;
        Ok(())
    }

    pub fn save(&self) -> anyhow::Result<()> {
        let p = config_path().ok_or_else(|| anyhow::anyhow!("no config directory"))?;
        self.save_to(&p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_sanitize() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("c.toml");
        let c = Config {
            theme: "nord".into(),
            volume: 42,
            ..Default::default()
        };
        c.save_to(&p).unwrap();
        assert_eq!(Config::load_from(&p).0, c);

        std::fs::write(&p, "theme='nope'\nvolume=250\nfps=500\nfft_size=1000\n").unwrap();
        let (c, w) = Config::load_from(&p);
        assert_eq!(
            (c.theme.as_str(), c.volume, c.fps, c.fft_size),
            ("aura", 100, 60, 4096)
        );
        assert_eq!(w.len(), 4);

        // Old configs saved `catppuccin`: loads silently as mocha.
        std::fs::write(&p, "theme='catppuccin'\n").unwrap();
        let (c, w) = Config::load_from(&p);
        assert_eq!((c.theme.as_str(), w.len()), ("catppuccin-mocha", 0));

        std::fs::write(&p, "not toml [[[").unwrap();
        let c = Config::load_from(&p).0;
        assert_eq!(c, Config::default());

        // Old configs lack the key: default ask. Unknown values warn and fall back.
        assert_eq!(c.dup_mode(), DupMode::Ask);
        std::fs::write(&p, "playlist_duplicates = ' Replace '\n").unwrap();
        let (c, w) = Config::load_from(&p);
        assert_eq!(
            (c.playlist_duplicates.as_str(), c.dup_mode(), w.len()),
            ("replace", DupMode::Replace, 0)
        );
        std::fs::write(&p, "playlist_duplicates = 'merge'\n").unwrap();
        let (c, w) = Config::load_from(&p);
        assert_eq!((c.dup_mode(), w.len()), (DupMode::Ask, 1));
    }
}
