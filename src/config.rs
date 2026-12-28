use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// User configuration for PyPicker.
///
/// Defaults are resolved from environment variables first so that bootstrap
/// scripts can pin everything to D: without touching the config file:
///   PYPICKER_CONFIG  -> config.json location
///   PYPICKER_ROOT    -> version store root (default: directory of pyp.exe)
///   PYPICKER_CACHE   -> download cache (default: OS cache dir)
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Config {
    /// Directory holding `versions\`, `envs\` and the `current` junction.
    #[serde(default = "default_root")]
    pub root: PathBuf,

    /// Download cache directory (keeps the original archive filenames).
    #[serde(default = "default_cache")]
    pub cache: PathBuf,

    /// Optional UI language override: "zh-CN" or "en-US".
    #[serde(default)]
    pub lang: Option<String>,

    /// Download source: "github" (default) or "npmmirror".
    #[serde(default)]
    pub mirror: Option<String>,

    /// User-defined command aliases: alias -> canonical command.
    #[serde(default)]
    pub aliases: BTreeMap<String, String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            root: default_root(),
            cache: default_cache(),
            lang: None,
            mirror: None,
            aliases: BTreeMap::new(),
        }
    }
}

impl Config {
    /// Path of config.json (PYPICKER_CONFIG > %APPDATA%\pypicker\config.json).
    pub fn path() -> PathBuf {
        if let Some(p) = std::env::var_os("PYPICKER_CONFIG") {
            return PathBuf::from(p);
        }
        let base = if cfg!(windows) {
            std::env::var_os("APPDATA").map(PathBuf::from)
        } else {
            std::env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        };
        base.unwrap_or_else(|| PathBuf::from("."))
            .join("pypicker")
            .join("config.json")
    }

    /// Load config.json if present, otherwise return defaults.
    /// Environment variables PYPICKER_ROOT / PYPICKER_CACHE override the file.
    pub fn load() -> Result<Self> {
        let path = Self::path();
        let mut cfg = if !path.exists() {
            Self::default()
        } else {
            let text = std::fs::read_to_string(&path)
                .with_context(|| format!("failed to read config: {}", path.display()))?;
            serde_json::from_str(&text)
                .with_context(|| format!("failed to parse config: {}", path.display()))?
        };
        // Environment variables take precedence over config.json.
        if let Some(p) = std::env::var_os("PYPICKER_ROOT") {
            if !p.is_empty() {
                cfg.root = PathBuf::from(p);
            }
        }
        if let Some(p) = std::env::var_os("PYPICKER_CACHE") {
            if !p.is_empty() {
                cfg.cache = PathBuf::from(p);
            }
        }
        // On Windows keep backslash paths so junction targets and PATH entries
        // look consistent regardless of how the root was supplied.
        #[cfg(windows)]
        {
            cfg.root = PathBuf::from(cfg.root.to_string_lossy().replace('/', "\\"));
            cfg.cache = PathBuf::from(cfg.cache.to_string_lossy().replace('/', "\\"));
        }
        Ok(cfg)
    }

    /// Write config.json (creates parent directories).
    #[allow(dead_code)]
    pub fn save(&self) -> Result<()> {
        let path = Self::path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("failed to create dir: {}", parent.display()))?;
        }
        let text = serde_json::to_string_pretty(self)?;
        std::fs::write(&path, text)
            .with_context(|| format!("failed to write config: {}", path.display()))?;
        Ok(())
    }

    pub fn versions_dir(&self) -> PathBuf {
        self.root.join("versions")
    }

    #[allow(dead_code)]
    pub fn envs_dir(&self) -> PathBuf {
        self.root.join("envs")
    }

    pub fn current_link(&self) -> PathBuf {
        self.root.join("current")
    }
}

fn default_root() -> PathBuf {
    if let Some(p) = std::env::var_os("PYPICKER_ROOT") {
        return PathBuf::from(p);
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn default_cache() -> PathBuf {
    if let Some(p) = std::env::var_os("PYPICKER_CACHE") {
        return PathBuf::from(p);
    }
    if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA")
            .map(|d| PathBuf::from(d).join("pypicker").join("cache"))
            .unwrap_or_else(|| PathBuf::from("."))
    } else {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
            .unwrap_or_else(|| PathBuf::from("."))
            .join("pypicker")
    }
}
