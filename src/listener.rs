use windows::Win32::UI::WindowsAndMessaging::{
    HHOOK, SetWindowsHookExW, UnhookWindowsHookEx, CallNextHookEx, GetMessageW,
    WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_SYSKEYDOWN, KBDLLHOOKSTRUCT,
    MSLLHOOKSTRUCT, WM_MBUTTONDOWN, WM_XBUTTONDOWN, MSG, GetForegroundWindow,
    GetWindowThreadProcessId, FindWindowW, SetForegroundWindow,
    EnumWindows, IsWindowVisible, GetWindowLongW, GWL_STYLE, WS_CHILD, ShowWindow, SW_SHOW,
    WM_LBUTTONDOWN
};
use windows::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP, KEYBD_EVENT_FLAGS};
use windows::Win32::Foundation::{LRESULT, WPARAM, LPARAM, HWND, BOOL};
use std::sync::Mutex;
use once_cell::sync::Lazy;
use crate::config::Config;
use crate::WM_APP_UPDATE;

struct GlobalState {
    config: Config,
    callback: Option<Box<dyn Fn() + Send + Sync + 'static>>,
    kb_hook: Option<HHOOK>,
    ms_hook: Option<HHOOK>,
    hook_thread_id: u32,
    target_pid: Option<u32>,
}

static STATE: Lazy<Mutex<GlobalState>> = Lazy::new(|| Mutex::new(GlobalState {
    config: Config::default(),
    callback: None,
    kb_hook: None,
    ms_hook: None,
    hook_thread_id: 0,
    target_pid: None,
}));

pub static RECORDING_MODE_FLAG: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn is_target_foreground(target_pid: Option<u32>) -> bool {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0 == 0 {
            return false;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return false;
        }
        
        if let Some(val_pid) = target_pid {
            pid == val_pid
        } else {
            false
        }
    }
}

pub fn update_target_pid(pid: Option<u32>) {
    let mut state = STATE.lock().unwrap();
    state.target_pid = pid;
}

fn parse_key_str(key_str: &str) -> Option<u32> {
    match key_str.to_lowercase().as_str() {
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
        "m" => Some(0x4D),
        _ => {
            if key_str.len() == 1 {
                let c = key_str.chars().next().unwrap();
                if c.is_ascii_alphabetic() {
                    return Some(c.to_ascii_uppercase() as u32);
                }
            }
            None
        }
    }
}

fn check_trigger_keyboard(vk_code: u32) -> bool {
    let state = STATE.lock().unwrap();
    if state.config.trigger_type != "keyboard" {
        return false;
    }
    
    let target_key = parse_key_str(&state.config.keyboard_key).unwrap_or(0);
    if vk_code != target_key {
        return false;
    }

    if state.config.active_only {
        is_target_foreground(state.target_pid)
    } else {
        true
    }
}

fn check_trigger_mouse(wparam: u32, mouse_struct: &MSLLHOOKSTRUCT) -> bool {
    let state = STATE.lock().unwrap();
    if state.config.trigger_type != "mouse" {
        return false;
    }

    let btn = &state.config.mouse_button;
    match wparam {
        WM_MBUTTONDOWN => {
            if btn != "middle" {
                return false;
            }
        }
        WM_XBUTTONDOWN => {
            let xbutton = (mouse_struct.mouseData >> 16) as u16;
            if xbutton == 1 && btn != "x1" {
                return false;
            }
            if xbutton == 2 && btn != "x2" {
                return false;
            }
        }
        _ => return false,
    }

    if state.config.active_only {
        is_target_foreground(state.target_pid)
    } else {
        true
    }
}

fn check_unfocus_hotkey(vk_code: u32) -> bool {
    let state = STATE.lock().unwrap();
    if state.config.unfocus_hotkey.to_lowercase() == "ctrl_alt_f" {
        if vk_code == 0x46 { // 'F'
            unsafe {
                let ctrl_down = windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x11) < 0; // VK_CONTROL
                let alt_down = windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x12) < 0;  // VK_MENU
                return ctrl_down && alt_down;
            }
        }
    }
    false
}

fn trigger_callback() {
    let state = STATE.lock().unwrap();
    if let Some(ref cb) = state.callback {
        cb();
    }
}

struct EnumParam {
    pid: u32,
    hwnd: Option<HWND>,
}

unsafe extern "system" fn enum_windows_callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let param = &mut *(lparam.0 as *mut EnumParam);
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    
    if pid == param.pid && IsWindowVisible(hwnd).as_bool() {
        let title_len = windows::Win32::UI::WindowsAndMessaging::GetWindowTextLengthW(hwnd);
        if title_len > 0 {
            let style = GetWindowLongW(hwnd, GWL_STYLE);
            if (style & (WS_CHILD.0 as i32)) == 0 {
                param.hwnd = Some(hwnd);
                return BOOL(0);
            }
        }
    }
    BOOL(1)
}

fn find_hwnd_by_pid(pid: u32) -> Option<HWND> {
    let mut param = EnumParam { pid, hwnd: None };
    unsafe {
        let _ = EnumWindows(
            Some(enum_windows_callback),
            LPARAM(&mut param as *mut EnumParam as isize)
        );
    }
    param.hwnd
}

// Simulates key events to bypass Windows Foreground Lock Timeout rules
unsafe fn key_event_alt(down: bool) {
    let flags = if down { KEYBD_EVENT_FLAGS(0) } else { KEYEVENTF_KEYUP };
    keybd_event(0x12, 0, flags, 0); // VK_MENU (Alt key)
}

pub fn unfocus_game() {
    unsafe {
        let taskbar_hwnd = FindWindowW(windows::core::w!("Shell_TrayWnd"), None);
        if taskbar_hwnd.0 != 0 {
            key_event_alt(true);
            let _ = SetForegroundWindow(taskbar_hwnd);
            key_event_alt(false);
        }
    }
}

pub fn refocus_game() {
    let target_pid = {
        let state = STATE.lock().unwrap();
        state.target_pid
    };

    if let Some(pid) = target_pid {
        if let Some(game_hwnd) = find_hwnd_by_pid(pid) {
            unsafe {
                key_event_alt(true);
                let _ = ShowWindow(game_hwnd, SW_SHOW);
                let _ = SetForegroundWindow(game_hwnd);
                key_event_alt(false);
            }
        }
    }
}

fn vk_to_key_str(vk: u32) -> Option<String> {
    match vk {
        0x70..=0x7B => Some(format!("f{}", vk - 0x6F)),
        0x41..=0x5A => Some(String::from(char::from_u32(vk)?).to_lowercase()),
        0x20 => Some("space".to_string()),
        0x0D => Some("enter".to_string()),
        _ => None,
    }
}

// Shared logic to save newly captured trigger configuration and notify UI
fn save_trigger_config(trigger_type: &str, value: &str) {
    RECORDING_MODE_FLAG.store(false, std::sync::atomic::Ordering::Relaxed);
    let mut cfg = crate::SHARED_CONFIG.lock().unwrap();
    cfg.trigger_type = trigger_type.to_string();
    if trigger_type == "keyboard" {
        cfg.keyboard_key = value.to_string();
    } else {
        cfg.mouse_button = value.to_string();
    }
    let _ = cfg.save();
    update_config(cfg.clone());
    if let Some(hwnd) = *crate::MAIN_HWND.lock().unwrap() {
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(hwnd, WM_APP_UPDATE, WPARAM(0), LPARAM(0));
        }
    }
}

// Helper to cancel recording mode
fn cancel_recording() {
    RECORDING_MODE_FLAG.store(false, std::sync::atomic::Ordering::Relaxed);
    if let Some(hwnd) = *crate::MAIN_HWND.lock().unwrap() {
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(hwnd, WM_APP_UPDATE, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe extern "system" fn keyboard_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let wparam_val = wparam.0 as u32;
        if wparam_val == WM_KEYDOWN || wparam_val == WM_SYSKEYDOWN {
            let hook_struct = *(lparam.0 as *const KBDLLHOOKSTRUCT);
            
            if RECORDING_MODE_FLAG.load(std::sync::atomic::Ordering::Relaxed) {
                let vk = hook_struct.vkCode;
                if vk == 0x1B { // Esc key: Cancel
                    cancel_recording();
                } else if let Some(key_str) = vk_to_key_str(vk) {
                    save_trigger_config("keyboard", &key_str);
                }
                return LRESULT(1);
            }

            if check_unfocus_hotkey(hook_struct.vkCode) {
                unfocus_game();
            } else if check_trigger_keyboard(hook_struct.vkCode) {
                trigger_callback();
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

unsafe extern "system" fn mouse_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let wparam_val = wparam.0 as u32;
        
        if RECORDING_MODE_FLAG.load(std::sync::atomic::Ordering::Relaxed) {
            let hook_struct = *(lparam.0 as *const MSLLHOOKSTRUCT);
            if wparam_val == WM_MBUTTONDOWN {
                save_trigger_config("mouse", "middle");
                return LRESULT(1);
            } else if wparam_val == WM_XBUTTONDOWN {
                let xbutton = (hook_struct.mouseData >> 16) as u16;
                let btn_str = if xbutton == 1 { "x1" } else { "x2" };
                save_trigger_config("mouse", btn_str);
                return LRESULT(1);
            } else if wparam_val == WM_LBUTTONDOWN {
                cancel_recording();
            }
        } else {
            if wparam_val == WM_MBUTTONDOWN || wparam_val == WM_XBUTTONDOWN {
                let hook_struct = *(lparam.0 as *const MSLLHOOKSTRUCT);
                if check_trigger_mouse(wparam_val, &hook_struct) {
                    trigger_callback();
                }
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

pub fn start<F>(config: Config, callback: F) where F: Fn() + Send + Sync + 'static {
    let mut state = STATE.lock().unwrap();
    state.config = config;
    state.callback = Some(Box::new(callback));
    
    std::thread::spawn(|| {
        unsafe {
            let hinstance = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default();
            
            let kb_hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook_proc), hinstance, 0).ok();
            let ms_hook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook_proc), hinstance, 0).ok();
            
            {
                let mut state = STATE.lock().unwrap();
                state.kb_hook = kb_hook;
                state.ms_hook = ms_hook;
                state.hook_thread_id = windows::Win32::System::Threading::GetCurrentThreadId();
            }
            
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                windows::Win32::UI::WindowsAndMessaging::TranslateMessage(&msg);
                windows::Win32::UI::WindowsAndMessaging::DispatchMessageW(&msg);
            }
        }
    });
}

pub fn update_config(new_config: Config) {
    let mut state = STATE.lock().unwrap();
    state.config = new_config;
}

pub fn stop() {
    let mut state = STATE.lock().unwrap();
    unsafe {
        if let Some(hook) = state.kb_hook.take() {
            let _ = UnhookWindowsHookEx(hook);
        }
        if let Some(hook) = state.ms_hook.take() {
            let _ = UnhookWindowsHookEx(hook);
        }
        if state.hook_thread_id != 0 {
            let _ = windows::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                state.hook_thread_id,
                windows::Win32::UI::WindowsAndMessaging::WM_QUIT,
                WPARAM(0),
                LPARAM(0),
            );
            state.hook_thread_id = 0;
        }
    }
}
