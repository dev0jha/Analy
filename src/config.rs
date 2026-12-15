use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub poll_secs: u64,
    pub idle_after_secs: u64,
    pub store_titles: bool,
    /// exe_name (lowercase) -> category, inverted from the file format below.
    #[serde(skip)]
    pub exe_category: HashMap<String, String>,
    /// category -> exe names, as written in config.toml.
    pub categories: HashMap<String, Vec<String>>,
    pub opencode: OpenCodeCfg,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OpenCodeCfg {
    #[serde(default)]
    pub skill_roots: Vec<PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        let mut categories = HashMap::new();
        categories.insert(
            "dev".into(),
            vec!["code.exe".into(), "devenv.exe".into(), "cargo.exe".into()],
        );
        categories.insert(
            "browser".into(),
            vec![
                "chrome.exe".into(),
                "firefox.exe".into(),
                "msedge.exe".into(),
            ],
        );
        categories.insert(
            "terminal".into(),
            vec![
                "windowsterminal.exe".into(),
                "pwsh.exe".into(),
                "powershell.exe".into(),
                "conhost.exe".into(),
            ],
        );
        categories.insert(
            "chat".into(),
            vec![
                "discord.exe".into(),
                "slack.exe".into(),
                "telegram.exe".into(),
            ],
        );
        let mut cfg = Config {
            poll_secs: 2,
            idle_after_secs: 60,
            store_titles: true,
            exe_category: HashMap::new(),
            categories,
            opencode: OpenCodeCfg::default(),
        };
        cfg.rebuild_index();
        cfg
    }
}

impl Config {
    fn rebuild_index(&mut self) {
        self.exe_category.clear();
        for (cat, exes) in &self.categories {
            for e in exes {
                self.exe_category.insert(e.to_lowercase(), cat.clone());
            }
        }
    }

    pub fn category_for(&self, exe_name: &str) -> String {
        self.exe_category
            .get(&exe_name.to_lowercase())
            .cloned()
            .unwrap_or_else(|| "Uncategorized".into())
    }

    /// Data dir: $WIN_ANALYTICS_HOME, else %APPDATA%\win-analytics, else ./win-analytics-data.
    pub fn data_dir() -> PathBuf {
        if let Ok(d) = std::env::var("WIN_ANALYTICS_HOME") {
            if !d.is_empty() {
                return PathBuf::from(d);
            }
        }
        if let Ok(app) = std::env::var("APPDATA") {
            return PathBuf::from(app).join("win-analytics");
        }
        PathBuf::from("win-analytics-data")
    }

    pub fn load_or_create(dir: &Path) -> Result<Config> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join("config.toml");
        if path.exists() {
            let text = std::fs::read_to_string(&path)?;
            let mut cfg: Config = toml::from_str(&text)?;
            cfg.rebuild_index();
            Ok(cfg)
        } else {
            let cfg = Config::default();
            std::fs::write(&path, toml::to_string_pretty(&cfg)?)?;
            Ok(cfg)
        }
    }
}

pub fn user_home() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}
