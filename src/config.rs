use crate::keys::{parse_key_str, parse_unfocus_hotkey};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TriggerType {
    Keyboard,
    Mouse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MouseButton {
    Middle,
    X1,
    X2,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Config {
    pub trigger_type: TriggerType,
    pub mouse_button: MouseButton,
    pub keyboard_key: String,
    pub active_only: bool,
    pub target_process: String,
    pub unfocus_hotkey: String,
}

#[derive(Debug, Deserialize)]
struct ConfigFile {
    #[serde(default)]
    trigger_type: Option<String>,
    #[serde(default)]
    mouse_button: Option<String>,
    #[serde(default)]
    keyboard_key: Option<String>,
    #[serde(default)]
    active_only: Option<bool>,
    #[serde(default)]
    target_process: Option<String>,
    #[serde(default)]
    unfocus_hotkey: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            trigger_type: TriggerType::Keyboard,
            mouse_button: MouseButton::Middle,
            keyboard_key: "f8".to_string(),
            active_only: false,
            target_process: String::new(),
            unfocus_hotkey: "ctrl_alt_f".to_string(),
        }
    }
}

impl Config {
    pub fn get_filepath() -> PathBuf {
        if let Ok(mut exe_path) = std::env::current_exe() {
            exe_path.pop();
            exe_path.join("config.json")
        } else {
            PathBuf::from("config.json")
        }
    }

    pub fn load() -> Self {
        Self::load_from(&Self::get_filepath())
    }

    pub fn load_from(filepath: &Path) -> Self {
        if !filepath.exists() {
            let config = Self::default();
            let _ = config.save_to(filepath);
            return config;
        }

        match File::open(filepath) {
            Ok(mut file) => {
                let mut content = String::new();
                if file.read_to_string(&mut content).is_err() {
                    return Self::recover_from_corrupt(filepath);
                }
                match serde_json::from_str::<ConfigFile>(&content) {
                    Ok(raw) => {
                        let (config, altered) = Self::from_file(raw);
                        if altered {
                            let _ = config.save_to(filepath);
                        }
                        config
                    }
                    Err(_) => Self::recover_from_corrupt(filepath),
                }
            }
            Err(_) => Self::default(),
        }
    }

    fn recover_from_corrupt(filepath: &Path) -> Self {
        let bak = backup_path(filepath);
        let _ = fs::rename(filepath, &bak);
        let config = Self::default();
        let _ = config.save_to(filepath);
        config
    }

    fn from_file(raw: ConfigFile) -> (Self, bool) {
        let default = Self::default();
        let mut altered = false;

        let trigger_type = match raw.trigger_type.as_deref().map(|s| s.to_ascii_lowercase()) {
            Some(ref s) if s == "mouse" => TriggerType::Mouse,
            Some(ref s) if s == "keyboard" => TriggerType::Keyboard,
            Some(_) => {
                altered = true;
                TriggerType::Keyboard
            }
            None => {
                altered = true;
                TriggerType::Keyboard
            }
        };

        let mouse_button = match raw.mouse_button.as_deref().map(|s| s.to_ascii_lowercase()) {
            Some(ref s) if s == "middle" => MouseButton::Middle,
            Some(ref s) if s == "x1" => MouseButton::X1,
            Some(ref s) if s == "x2" => MouseButton::X2,
            Some(_) => {
                altered = true;
                MouseButton::Middle
            }
            None => {
                altered = true;
                MouseButton::Middle
            }
        };

        let keyboard_key = match raw.keyboard_key {
            Some(key) if parse_key_str(&key).is_some() => key.to_ascii_lowercase(),
            Some(_) => {
                altered = true;
                default.keyboard_key
            }
            None => {
                altered = true;
                default.keyboard_key
            }
        };

        let target_process = raw.target_process.unwrap_or_else(|| {
            altered = true;
            String::new()
        });

        let unfocus_hotkey = match raw.unfocus_hotkey {
            Some(raw_hotkey) => {
                let parsed = parse_unfocus_hotkey(&raw_hotkey);
                let normalized = parsed.as_config_str();
                if raw_hotkey.trim().is_empty() {
                    altered = true;
                }
                normalized
            }
            None => {
                altered = true;
                default.unfocus_hotkey
            }
        };

        let active_only = raw.active_only.unwrap_or(false);

        (
            Self {
                trigger_type,
                mouse_button,
                keyboard_key,
                active_only,
                target_process,
                unfocus_hotkey,
            },
            altered,
        )
    }

    pub fn save(&self) -> std::io::Result<()> {
        self.save_to(&Self::get_filepath())
    }

    pub fn save_to(&self, filepath: &Path) -> std::io::Result<()> {
        if let Some(parent) = filepath.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let tmp = temp_path(filepath);
        let content = serde_json::to_string_pretty(self)?;
        {
            let mut file = File::create(&tmp)?;
            file.write_all(content.as_bytes())?;
            file.sync_all()?;
        }
        fs::rename(&tmp, filepath)?;
        Ok(())
    }
}

fn temp_path(filepath: &Path) -> PathBuf {
    let mut tmp = filepath.as_os_str().to_os_string();
    tmp.push(".tmp");
    PathBuf::from(tmp)
}

fn backup_path(filepath: &Path) -> PathBuf {
    let mut bak = filepath.as_os_str().to_os_string();
    bak.push(".bak");
    PathBuf::from(bak)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn test_dir() -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("mutefocus-config-{nanos}"));
        fs::create_dir_all(&dir).expect("mkdir");
        dir
    }

    #[test]
    fn default_has_empty_target_and_valid_keys() {
        let cfg = Config::default();
        assert!(cfg.target_process.is_empty());
        assert_eq!(cfg.keyboard_key, "f8");
        assert!(parse_key_str(&cfg.keyboard_key).is_some());
        assert_eq!(parse_unfocus_hotkey(&cfg.unfocus_hotkey), parse_unfocus_hotkey("ctrl_alt_f"));
    }

    #[test]
    fn load_legacy_json_keeps_target() {
        let dir = test_dir();
        let path = dir.join("config.json");
        fs::write(
            &path,
            r#"{
  "trigger_type": "keyboard",
  "mouse_button": "middle",
  "keyboard_key": "space",
  "active_only": true,
  "target_process": "game.exe",
  "unfocus_hotkey": "ctrl_alt_f"
}"#,
        )
        .unwrap();

        let cfg = Config::load_from(&path);
        assert_eq!(cfg.keyboard_key, "space");
        assert_eq!(cfg.target_process, "game.exe");
        assert!(cfg.active_only);
        assert_eq!(cfg.trigger_type, TriggerType::Keyboard);
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn unknown_enum_values_fall_back_without_losing_target() {
        let dir = test_dir();
        let path = dir.join("config.json");
        fs::write(
            &path,
            r#"{
  "trigger_type": "gamepad",
  "mouse_button": "left",
  "keyboard_key": "tab",
  "active_only": false,
  "target_process": "keepme.exe",
  "unfocus_hotkey": "nope"
}"#,
        )
        .unwrap();

        let cfg = Config::load_from(&path);
        assert_eq!(cfg.trigger_type, TriggerType::Keyboard);
        assert_eq!(cfg.mouse_button, MouseButton::Middle);
        assert_eq!(cfg.keyboard_key, "f8");
        assert_eq!(cfg.target_process, "keepme.exe");
        assert_eq!(cfg.unfocus_hotkey, "ctrl_alt_f");
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn corrupt_json_is_backed_up() {
        let dir = test_dir();
        let path = dir.join("config.json");
        fs::write(&path, "{ not json").unwrap();

        let cfg = Config::load_from(&path);
        assert_eq!(cfg, Config::default());
        let bak = fs::read_to_string(dir.join("config.json.bak")).unwrap();
        assert_eq!(bak, "{ not json");
        let restored = fs::read_to_string(&path).unwrap();
        assert!(restored.contains("keyboard"));
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn save_is_atomic_and_roundtrips() {
        let dir = test_dir();
        let path = dir.join("config.json");
        let mut cfg = Config::default();
        cfg.target_process = "app.exe".to_string();
        cfg.trigger_type = TriggerType::Mouse;
        cfg.mouse_button = MouseButton::X2;
        cfg.save_to(&path).unwrap();

        assert!(!dir.join("config.json.tmp").exists());
        let loaded = Config::load_from(&path);
        assert_eq!(loaded, cfg);
        fs::remove_dir_all(dir).ok();
    }
}
