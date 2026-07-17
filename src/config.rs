use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{Read, Write};
use std::path::PathBuf;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Config {
    pub trigger_type: String,   // "mouse" or "keyboard"
    pub mouse_button: String,   // "middle", "x1", "x2"
    pub keyboard_key: String,   // "f8", "m", etc.
    pub active_only: bool,
    pub target_process: String, // e.g. "valorant-win64-shipping.exe"
    pub unfocus_hotkey: String, // e.g. "ctrl_alt_f"
}

impl Default for Config {
    fn default() -> Self {
        Self {
            trigger_type: "keyboard".to_string(),
            mouse_button: "middle".to_string(),
            keyboard_key: "f8".to_string(),
            active_only: false,
            target_process: "game.exe".to_string(),
            unfocus_hotkey: "ctrl_alt_f".to_string(),
        }
    }
}

impl Config {
    pub fn get_filepath() -> PathBuf {
        if let Ok(mut exe_path) = std::env::current_exe() {
            exe_path.pop(); // Get directory containing the executable
            exe_path.join("config.json")
        } else {
            PathBuf::from("config.json")
        }
    }

    pub fn load() -> Self {
        let filepath = Self::get_filepath();
        if !filepath.exists() {
            let config = Self::default();
            let _ = config.save();
            return config;
        }

        match File::open(&filepath) {
            Ok(mut file) => {
                let mut content = String::new();
                if file.read_to_string(&mut content).is_ok() {
                    match serde_json::from_str::<Config>(&content) {
                        Ok(mut config) => {
                            // Ensure defaults are populated if missing
                            let default = Self::default();
                            let mut altered = false;
                            if config.trigger_type.is_empty() { config.trigger_type = default.trigger_type; altered = true; }
                            if config.mouse_button.is_empty() { config.mouse_button = default.mouse_button; altered = true; }
                            if config.keyboard_key.is_empty() { config.keyboard_key = default.keyboard_key; altered = true; }
                            if config.target_process.is_empty() { config.target_process = default.target_process; altered = true; }
                            if config.unfocus_hotkey.is_empty() { config.unfocus_hotkey = default.unfocus_hotkey; altered = true; }
                            if altered {
                                let _ = config.save();
                            }
                            config
                        }
                        Err(_) => {
                            let config = Self::default();
                            let _ = config.save();
                            config
                        }
                    }
                } else {
                    Self::default()
                }
            }
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        let filepath = Self::get_filepath();
        let content = serde_json::to_string_pretty(self)?;
        let mut file = File::create(&filepath)?;
        file.write_all(content.as_bytes())?;
        Ok(())
    }
}
