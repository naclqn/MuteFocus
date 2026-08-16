//! トリガーキーとアンフォーカスホットキーの変換。
//! Win32 の仮想キーコードを数値のまま扱い、Windows クレートには依存しない。

pub const VK_SPACE: u32 = 0x20;
pub const VK_RETURN: u32 = 0x0D;
pub const VK_ESCAPE: u32 = 0x1B;
pub const VK_CONTROL: i32 = 0x11;
pub const VK_MENU: i32 = 0x12;
pub const VK_SHIFT: i32 = 0x10;
pub const VK_F1: u32 = 0x70;
pub const VK_F12: u32 = 0x7B;
pub const VK_A: u32 = 0x41;
pub const VK_Z: u32 = 0x5A;
pub const VK_0: u32 = 0x30;
pub const VK_9: u32 = 0x39;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnfocusHotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub vk: u32,
}

impl UnfocusHotkey {
    pub const DEFAULT: Self = Self {
        ctrl: true,
        alt: true,
        shift: false,
        vk: 0x46, // F
    };

    pub fn as_config_str(self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("ctrl".to_string());
        }
        if self.alt {
            parts.push("alt".to_string());
        }
        if self.shift {
            parts.push("shift".to_string());
        }
        if let Some(key) = vk_to_key_str(self.vk) {
            parts.push(key);
        } else {
            return Self::DEFAULT.as_config_str();
        }
        parts.join("_")
    }

    pub fn display(self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.alt {
            parts.push("Alt".to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        parts.push(key_display(&vk_to_key_str(self.vk).unwrap_or_else(|| "f".to_string())));
        parts.join("+")
    }
}

/// 設定文字列 → 仮想キー。未対応は `None`。
pub fn parse_key_str(key_str: &str) -> Option<u32> {
    let key = key_str.trim().to_ascii_lowercase();
    match key.as_str() {
        "space" => Some(VK_SPACE),
        "enter" | "return" => Some(VK_RETURN),
        "f1" => Some(0x70),
        "f2" => Some(0x71),
        "f3" => Some(0x72),
        "f4" => Some(0x73),
        "f5" => Some(0x74),
        "f6" => Some(0x75),
        "f7" => Some(0x76),
        "f8" => Some(0x77),
        "f9" => Some(0x78),
        "f10" => Some(0x79),
        "f11" => Some(0x7A),
        "f12" => Some(0x7B),
        other if other.len() == 1 => {
            let c = other.chars().next()?;
            if c.is_ascii_alphabetic() {
                Some(c.to_ascii_uppercase() as u32)
            } else if c.is_ascii_digit() {
                Some(c as u32)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// 仮想キー → 設定文字列。`parse_key_str` の逆。
pub fn vk_to_key_str(vk: u32) -> Option<String> {
    match vk {
        VK_F1..=VK_F12 => Some(format!("f{}", vk - 0x6F)),
        VK_A..=VK_Z => Some(String::from(char::from_u32(vk)?.to_ascii_lowercase())),
        VK_0..=VK_9 => Some(String::from(char::from_u32(vk)?)),
        VK_SPACE => Some("space".to_string()),
        VK_RETURN => Some("enter".to_string()),
        _ => None,
    }
}

pub fn key_display(key_str: &str) -> String {
    match key_str.trim().to_ascii_lowercase().as_str() {
        "space" => "Space".to_string(),
        "enter" | "return" => "Enter".to_string(),
        other => other.to_ascii_uppercase(),
    }
}

/// `ctrl_alt_f` / `Ctrl+Alt+F` 形式。不正値はデフォルト。
pub fn parse_unfocus_hotkey(raw: &str) -> UnfocusHotkey {
    let normalized = raw.trim().to_ascii_lowercase().replace('+', "_");
    if normalized.is_empty() {
        return UnfocusHotkey::DEFAULT;
    }

    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    let mut key = None;

    for part in normalized.split('_').filter(|p| !p.is_empty()) {
        match part {
            "ctrl" | "control" => ctrl = true,
            "alt" => alt = true,
            "shift" => shift = true,
            other => {
                if key.is_some() {
                    return UnfocusHotkey::DEFAULT;
                }
                key = parse_key_str(other);
            }
        }
    }

    match key {
        Some(vk) if ctrl || alt || shift => UnfocusHotkey {
            ctrl,
            alt,
            shift,
            vk,
        },
        _ => UnfocusHotkey::DEFAULT,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_supported_keys() {
        let samples = [
            "f1", "f8", "f12", "a", "z", "m", "0", "5", "9", "space", "enter",
        ];
        for sample in samples {
            let vk = parse_key_str(sample).expect(sample);
            let back = vk_to_key_str(vk).expect(sample);
            assert_eq!(back, sample, "roundtrip {sample}");
            assert_eq!(parse_key_str(&back), Some(vk));
        }
    }

    #[test]
    fn parse_accepts_return_alias() {
        assert_eq!(parse_key_str("return"), Some(VK_RETURN));
        assert_eq!(vk_to_key_str(VK_RETURN).as_deref(), Some("enter"));
    }

    #[test]
    fn parse_rejects_unsupported() {
        assert_eq!(parse_key_str("esc"), None);
        assert_eq!(parse_key_str("tab"), None);
        assert_eq!(parse_key_str("f13"), None);
        assert_eq!(parse_key_str("ctrl"), None);
        assert_eq!(vk_to_key_str(VK_ESCAPE), None);
        assert_eq!(vk_to_key_str(0x09), None);
    }

    #[test]
    fn unfocus_parses_default_and_plus_form() {
        let a = parse_unfocus_hotkey("ctrl_alt_f");
        let b = parse_unfocus_hotkey("Ctrl+Alt+F");
        assert_eq!(a, b);
        assert_eq!(a, UnfocusHotkey::DEFAULT);
        assert_eq!(a.display(), "Ctrl+Alt+F");
        assert_eq!(a.as_config_str(), "ctrl_alt_f");
    }

    #[test]
    fn unfocus_parses_custom_combo() {
        let hotkey = parse_unfocus_hotkey("ctrl_shift_q");
        assert_eq!(
            hotkey,
            UnfocusHotkey {
                ctrl: true,
                alt: false,
                shift: true,
                vk: b'Q' as u32,
            }
        );
        assert_eq!(hotkey.display(), "Ctrl+Shift+Q");
    }

    #[test]
    fn unfocus_invalid_falls_back() {
        assert_eq!(parse_unfocus_hotkey(""), UnfocusHotkey::DEFAULT);
        assert_eq!(parse_unfocus_hotkey("f8"), UnfocusHotkey::DEFAULT);
        assert_eq!(parse_unfocus_hotkey("ctrl_alt_tab"), UnfocusHotkey::DEFAULT);
        assert_eq!(parse_unfocus_hotkey("ctrl_alt_f_extra"), UnfocusHotkey::DEFAULT);
    }
}
