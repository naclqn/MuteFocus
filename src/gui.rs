use std::sync::Mutex;
use mutefocus::config::{Config, MouseButton, TriggerType};
use mutefocus::keys::{key_display, parse_unfocus_hotkey};
use mutefocus::wide::to_wide_null;
use windows::core::w;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::HFONT;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, SendMessageW, BM_GETCHECK, BM_SETCHECK, BS_AUTOCHECKBOX, BS_PUSHBUTTON,
    CB_ADDSTRING, CB_FINDSTRINGEXACT, CB_GETCURSEL, CB_GETLBTEXT, CB_GETLBTEXTLEN, CB_RESETCONTENT,
    CB_SETCURSEL, CBS_DROPDOWNLIST, HMENU, WINDOW_EX_STYLE, WINDOW_STYLE, WM_SETFONT, WS_CHILD,
    WS_TABSTOP, WS_VISIBLE,
};

pub const ID_COMBO_PROCESS: u16 = 2001;
pub const ID_CHECK_ACTIVE: u16 = 2002;
pub const ID_BTN_MANUAL: u16 = 2003;
pub const ID_BTN_TRAY: u16 = 2004;
pub const ID_BTN_HOTKEY: u16 = 2005;

const BST_CHECKED: u32 = 1;
const BST_UNCHECKED: u32 = 0;

static HWND_COMBO: Mutex<Option<HWND>> = Mutex::new(None);
static HWND_CHECK: Mutex<Option<HWND>> = Mutex::new(None);
static HWND_STATUS: Mutex<Option<HWND>> = Mutex::new(None);
static HWND_FOOTER: Mutex<Option<HWND>> = Mutex::new(None);
static HWND_HOTKEY: Mutex<Option<HWND>> = Mutex::new(None);
static LAST_COMBO: Mutex<Option<(Vec<String>, String)>> = Mutex::new(None);

unsafe fn create_control(
    class_name: windows::core::PCWSTR,
    title: windows::core::PCWSTR,
    style: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    parent: HWND,
    id: u16,
    hmodule: HINSTANCE,
    hfont: HFONT,
) -> HWND {
    let hwnd = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        class_name,
        title,
        WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | style),
        x,
        y,
        w,
        h,
        parent,
        HMENU(id as isize),
        hmodule,
        None,
    );
    let _ = SendMessageW(hwnd, WM_SETFONT, WPARAM(hfont.0 as usize), LPARAM(1));
    hwnd
}

pub unsafe fn create_controls(hwnd: HWND, hmodule: HINSTANCE, hfont: HFONT, config: &Config) {
    create_control(
        w!("STATIC"),
        w!("対象プロセス (Target Process):"),
        0,
        20,
        20,
        360,
        20,
        hwnd,
        0,
        hmodule,
        hfont,
    );

    let combo = create_control(
        w!("COMBOBOX"),
        w!(""),
        CBS_DROPDOWNLIST as u32 | WS_TABSTOP.0,
        20,
        45,
        360,
        200,
        hwnd,
        ID_COMBO_PROCESS,
        hmodule,
        hfont,
    );
    *HWND_COMBO.lock().unwrap() = Some(combo);

    let check = create_control(
        w!("BUTTON"),
        w!("最前面のゲーム画面（アクティブ時）のみミュート切り替え"),
        BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0,
        20,
        80,
        360,
        20,
        hwnd,
        ID_CHECK_ACTIVE,
        hmodule,
        hfont,
    );
    *HWND_CHECK.lock().unwrap() = Some(check);
    let _ = SendMessageW(
        check,
        BM_SETCHECK,
        WPARAM(if config.active_only {
            BST_CHECKED
        } else {
            BST_UNCHECKED
        } as usize),
        LPARAM(0),
    );

    create_control(
        w!("STATIC"),
        w!("トリガーキー (Trigger):"),
        0,
        20,
        112,
        140,
        20,
        hwnd,
        0,
        hmodule,
        hfont,
    );

    let btn_hotkey = create_control(
        w!("BUTTON"),
        w!("読み込み中..."),
        BS_PUSHBUTTON as u32 | WS_TABSTOP.0,
        160,
        107,
        220,
        25,
        hwnd,
        ID_BTN_HOTKEY,
        hmodule,
        hfont,
    );
    *HWND_HOTKEY.lock().unwrap() = Some(btn_hotkey);

    let status = create_control(
        w!("STATIC"),
        w!("プロセス状態: スキャン中...  |  音量状態: N/A"),
        0,
        20,
        145,
        360,
        20,
        hwnd,
        0,
        hmodule,
        hfont,
    );
    *HWND_STATUS.lock().unwrap() = Some(status);

    create_control(
        w!("BUTTON"),
        w!("手動で消音切り替え"),
        BS_PUSHBUTTON as u32 | WS_TABSTOP.0,
        20,
        175,
        170,
        30,
        hwnd,
        ID_BTN_MANUAL,
        hmodule,
        hfont,
    );
    create_control(
        w!("BUTTON"),
        w!("トレイに常駐"),
        BS_PUSHBUTTON as u32 | WS_TABSTOP.0,
        210,
        175,
        170,
        30,
        hwnd,
        ID_BTN_TRAY,
        hmodule,
        hfont,
    );

    let footer = create_control(
        w!("STATIC"),
        w!("ホットキー: 読み込み中..."),
        0,
        20,
        220,
        360,
        20,
        hwnd,
        0,
        hmodule,
        hfont,
    );
    *HWND_FOOTER.lock().unwrap() = Some(footer);
}

fn displayed_process_list(target_proc: &str, proc_list: &[String]) -> Vec<String> {
    let mut added_list = proc_list.to_vec();
    if !target_proc.is_empty() && !added_list.contains(&target_proc.to_string()) {
        added_list.insert(0, target_proc.to_string());
    }
    added_list
}

fn trigger_label(config: &Config) -> String {
    if config.trigger_type == TriggerType::Mouse {
        match config.mouse_button {
            MouseButton::Middle => "ホイールクリック (中ボタン)".to_string(),
            MouseButton::X1 => "進むキー (サイド1)".to_string(),
            MouseButton::X2 => "戻るキー (サイド2)".to_string(),
        }
    } else {
        key_display(&config.keyboard_key)
    }
}

fn hotkey_button_label(config: &Config) -> String {
    if config.trigger_type == TriggerType::Mouse {
        let btn_name = match config.mouse_button {
            MouseButton::Middle => "中ボタン (ホイール押下)",
            MouseButton::X1 => "サイドボタン1 (進む)",
            MouseButton::X2 => "サイドボタン2 (戻る)",
        };
        format!("[{btn_name}] (クリックで変更)")
    } else {
        format!("[{}] (クリックで変更)", key_display(&config.keyboard_key))
    }
}

pub unsafe fn update_ui(
    config: &Config,
    audio_status: &str,
    is_running: bool,
    proc_list: &[String],
    last_action: &str,
) {
    if let Some(status_hwnd) = *HWND_STATUS.lock().unwrap() {
        let mut status_desc = if config.target_process.is_empty() {
            "プロセス状態: 未選択  |  音量状態: N/A".to_string()
        } else if is_running {
            format!("プロセス状態: 起動中  |  音量状態: {audio_status}")
        } else {
            "プロセス状態: 未起動 ❌  |  音量状態: N/A".to_string()
        };
        if !last_action.is_empty() {
            status_desc = format!("{status_desc}  |  {last_action}");
        }
        let wide = to_wide_null(&status_desc);
        let _ = SendMessageW(
            status_hwnd,
            windows::Win32::UI::WindowsAndMessaging::WM_SETTEXT,
            WPARAM(0),
            LPARAM(wide.as_ptr() as isize),
        );
    }

    if let Some(check) = *HWND_CHECK.lock().unwrap() {
        let _ = SendMessageW(
            check,
            BM_SETCHECK,
            WPARAM(if config.active_only {
                BST_CHECKED
            } else {
                BST_UNCHECKED
            } as usize),
            LPARAM(0),
        );
    }

    if let Some(combo_hwnd) = *HWND_COMBO.lock().unwrap() {
        let target_proc = config.target_process.clone();
        let added_list = displayed_process_list(&target_proc, proc_list);
        let unchanged = LAST_COMBO
            .lock()
            .ok()
            .and_then(|guard| guard.clone())
            .is_some_and(|(list, target)| list == added_list && target == target_proc);

        if !unchanged {
            let _ = SendMessageW(combo_hwnd, CB_RESETCONTENT, WPARAM(0), LPARAM(0));
            for item in &added_list {
                let wide_item = to_wide_null(item);
                let _ = SendMessageW(
                    combo_hwnd,
                    CB_ADDSTRING,
                    WPARAM(0),
                    LPARAM(wide_item.as_ptr() as isize),
                );
            }
            if !target_proc.is_empty() {
                let wide_target = to_wide_null(&target_proc);
                let sel_idx = SendMessageW(
                    combo_hwnd,
                    CB_FINDSTRINGEXACT,
                    WPARAM(usize::MAX),
                    LPARAM(wide_target.as_ptr() as isize),
                )
                .0 as i32;
                if sel_idx >= 0 {
                    let _ = SendMessageW(
                        combo_hwnd,
                        CB_SETCURSEL,
                        WPARAM(sel_idx as usize),
                        LPARAM(0),
                    );
                }
            }
            if let Ok(mut guard) = LAST_COMBO.lock() {
                *guard = Some((added_list, target_proc));
            }
        }
    }

    if let Some(footer_hwnd) = *HWND_FOOTER.lock().unwrap() {
        let unfocus = parse_unfocus_hotkey(&config.unfocus_hotkey).display();
        let trigger_desc = format!(
            "トリガー: {} (消音＆フォーカス)  |  解除: {unfocus}",
            trigger_label(config)
        );
        let wide = to_wide_null(&trigger_desc);
        let _ = SendMessageW(
            footer_hwnd,
            windows::Win32::UI::WindowsAndMessaging::WM_SETTEXT,
            WPARAM(0),
            LPARAM(wide.as_ptr() as isize),
        );
    }

    if let Some(hotkey_hwnd) = *HWND_HOTKEY.lock().unwrap() {
        if !crate::listener::RECORDING_MODE_FLAG.load(std::sync::atomic::Ordering::Relaxed) {
            let wide = to_wide_null(&hotkey_button_label(config));
            let _ = SendMessageW(
                hotkey_hwnd,
                windows::Win32::UI::WindowsAndMessaging::WM_SETTEXT,
                WPARAM(0),
                LPARAM(wide.as_ptr() as isize),
            );
        }
    }
}

pub unsafe fn get_selected_process() -> Option<String> {
    if let Some(combo) = *HWND_COMBO.lock().unwrap() {
        let idx = SendMessageW(combo, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0 as i32;
        if idx >= 0 {
            let len = SendMessageW(combo, CB_GETLBTEXTLEN, WPARAM(idx as usize), LPARAM(0)).0 as usize;
            let mut buf = vec![0u16; len + 1];
            let _ = SendMessageW(
                combo,
                CB_GETLBTEXT,
                WPARAM(idx as usize),
                LPARAM(buf.as_mut_ptr() as isize),
            );
            return Some(String::from_utf16_lossy(&buf[..len]));
        }
    }
    None
}

pub unsafe fn get_checkbox_checked() -> bool {
    if let Some(check) = *HWND_CHECK.lock().unwrap() {
        SendMessageW(check, BM_GETCHECK, WPARAM(0), LPARAM(0)).0 == BST_CHECKED as isize
    } else {
        false
    }
}

pub unsafe fn set_hotkey_btn_text(text: &str) {
    if let Some(btn_hwnd) = *HWND_HOTKEY.lock().unwrap() {
        let wide = to_wide_null(text);
        let _ = SendMessageW(
            btn_hwnd,
            windows::Win32::UI::WindowsAndMessaging::WM_SETTEXT,
            WPARAM(0),
            LPARAM(wide.as_ptr() as isize),
        );
    }
}
