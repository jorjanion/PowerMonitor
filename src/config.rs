use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LanguageSetting {
    #[default]
    Auto,
    Es,
    En,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub language: LanguageSetting,
    pub low_battery_threshold: u8,
    pub compact_mode: bool,
    pub compact_pos: Option<(i32, i32)>,
    pub window_size: Option<(i32, i32)>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            language: LanguageSetting::Auto,
            low_battery_threshold: 20,
            compact_mode: false,
            compact_pos: None,
            window_size: None,
        }
    }
}

impl AppConfig {
    pub fn clamped_threshold(&self) -> u8 {
        self.low_battery_threshold.clamp(5, 50)
    }

    pub fn set_threshold(&mut self, value: u8) {
        self.low_battery_threshold = value.clamp(5, 50);
    }

    pub fn path() -> Option<PathBuf> {
        std::env::var_os("APPDATA")
            .map(|d| PathBuf::from(d).join("PowerMonitor").join("config.toml"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::path() else {
            return Self::default();
        };
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        let mut cfg: Self = toml::from_str(&raw).unwrap_or_default();
        cfg.low_battery_threshold = cfg.clamped_threshold();
        cfg
    }

    pub fn save(&self) {
        let Some(path) = Self::path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut clean = self.clone();
        clean.low_battery_threshold = clean.clamped_threshold();
        if let Ok(encoded) = toml::to_string_pretty(&clean) {
            let _ = std::fs::write(path, encoded);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trip_toml() {
        let cfg = AppConfig {
            language: LanguageSetting::Es,
            low_battery_threshold: 25,
            compact_mode: true,
            compact_pos: Some((120, 40)),
            window_size: Some((860, 1440)),
        };
        let encoded = toml::to_string(&cfg).expect("serialize config");
        let decoded: AppConfig = toml::from_str(&encoded).expect("deserialize config");
        assert_eq!(decoded, cfg);
    }

    #[test]
    fn threshold_is_clamped() {
        let mut cfg = AppConfig::default();
        cfg.set_threshold(1);
        assert_eq!(cfg.low_battery_threshold, 5);
        cfg.set_threshold(90);
        assert_eq!(cfg.low_battery_threshold, 50);
    }

    #[test]
    fn missing_fields_use_defaults() {
        let decoded: AppConfig = toml::from_str("compact_mode = true\n").expect("partial parse");
        assert!(decoded.compact_mode);
        assert_eq!(decoded.language, LanguageSetting::Auto);
        assert_eq!(decoded.low_battery_threshold, 20);
    }
}
