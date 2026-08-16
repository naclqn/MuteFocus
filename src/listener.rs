use mutefocus::config::{Config, MouseButton, TriggerType};
use mutefocus::keys::{
    parse_key_str, parse_unfocus_hotkey, vk_to_key_str, UnfocusHotkey, VK_ESCAPE,
};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock, RwLock};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_KEYUP, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, EnumWindows, FindWindowW, GetDesktopWindow, GetForegroundWindow,
    GetMessageW, GetWindowLongW, GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible,
    SetForegroundWindow, SetWindowsHookExW, ShowWindow, UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT,
    MSG, MSLLHOOKSTRUCT, SW_SHOW, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP,
    WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_XBUTTONDOWN, WS_CHILD, GWL_STYLE,
};
use crate::WM_APP_UPDATE;

const MAX_TARGET_PIDS: usize = 8;

#[derive(Clone, Copy)]
struct HookSnapshot {
    trigger_is_keyboard: bool,
    keyboard_vk: u32,
    mouse_button: MouseButton,
    active_only: bool,
    unfocus: UnfocusHotkey,
}

impl HookSnapshot {
    const fn default_const() -> Self {
        Self {
            trigger_is_keyboard: true,
            keyboard_vk: 0x77, // F8
            mouse_button: MouseButton::Middle,
            active_only: false,
            unfocus: UnfocusHotkey::DEFAULT,
        }
    }

    fn from_config(config: &Config) -> Self {
        Self {
            trigger_is_keyboard: config.trigger_type == TriggerType::Keyboard,
            keyboard_vk: parse_key_str(&config.keyboard_key).unwrap_or(0),
            mouse_button: config.mouse_button,
            active_only: config.active_only,
            unfocus: parse_unfocus_hotkey(&config.unfocus_hotkey),
        }
    }
}

struct HookHandles {
    kb_hook: Option<HHOOK>,
    ms_hook: Option<HHOOK>,
    hook_thread_id: u32,
}

static HOOK_SNAP: RwLock<HookSnapshot> = RwLock::new(HookSnapshot::default_const());
static HOOKS: Mutex<HookHandles> = Mutex::new(HookHandles {
    kb_hook: None,
    ms_hook: None,
    hook_thread_id: 0,
});
static TARGET_PIDS: [AtomicU32; MAX_TARGET_PIDS] = [const { AtomicU32::new(0) }; MAX_TARGET_PIDS];
static TARGET_PID_LEN: AtomicUsize = AtomicUsize::new(0);
static KEY_DOWN: [AtomicBool; 256] = [const { AtomicBool::new(false) }; 256];
static TRIGGER: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

pub static RECORDING_MODE_FLAG: AtomicBool = AtomicBool::new(false);

fn snapshot() -> Option<HookSnapshot> {
    HOOK_SNAP.try_read().ok().map(|guard| *guard)
}

fn publish_snapshot(config: &Config) {
    if let Ok(mut guard) = HOOK_SNAP.write() {
        *guard = HookSnapshot::from_config(config);
    }
}

fn is_target_foreground() -> bool {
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
        let len = TARGET_PID_LEN.load(Ordering::Relaxed).min(MAX_TARGET_PIDS);
        (0..len).any(|i| TARGET_PIDS[i].load(Ordering::Relaxed) == pid)
    }
}

pub fn update_target_pids(pids: &[u32]) {
    let len = pids.len().min(MAX_TARGET_PIDS);
    for i in 0..MAX_TARGET_PIDS {
        let value = if i < len { pids[i] } else { 0 };
        TARGET_PIDS[i].store(value, Ordering::Relaxed);
    }
    TARGET_PID_LEN.store(len, Ordering::Relaxed);
}

pub fn update_target_pid(pid: Option<u32>) {
    match pid {
        Some(pid) => update_target_pids(&[pid]),
        None => update_target_pids(&[]),
    }
}

fn first_target_pid() -> Option<u32> {
    if TARGET_PID_LEN.load(Ordering::Relaxed) == 0 {
        return None;
    }
    let pid = TARGET_PIDS[0].load(Ordering::Relaxed);
    if pid == 0 {
        None
    } else {
        Some(pid)
    }
}

fn target_pids() -> Vec<u32> {
    let len = TARGET_PID_LEN.load(Ordering::Relaxed).min(MAX_TARGET_PIDS);
    (0..len)
        .map(|i| TARGET_PIDS[i].load(Ordering::Relaxed))
        .filter(|pid| *pid != 0)
        .collect()
}

fn modifier_down(vk: i32) -> bool {
    unsafe { GetKeyState(vk) < 0 }
}

fn check_trigger_keyboard(snap: &HookSnapshot, vk_code: u32) -> bool {
    if !snap.trigger_is_keyboard || snap.keyboard_vk == 0 || vk_code != snap.keyboard_vk {
        return false;
    }
    if snap.active_only {
        is_target_foreground()
    } else {
        true
    }
}

fn check_trigger_mouse(snap: &HookSnapshot, wparam: u32, mouse_struct: &MSLLHOOKSTRUCT) -> bool {
    if snap.trigger_is_keyboard {
        return false;
    }
    let matched = match wparam {
        WM_MBUTTONDOWN => snap.mouse_button == MouseButton::Middle,
        WM_XBUTTONDOWN => {
            let xbutton = (mouse_struct.mouseData >> 16) as u16;
            match snap.mouse_button {
                MouseButton::X1 => xbutton == 1,
                MouseButton::X2 => xbutton == 2,
                MouseButton::Middle => false,
            }
        }
        _ => false,
    };
    if !matched {
        return false;
    }
    if snap.active_only {
        is_target_foreground()
    } else {
        true
    }
}

fn check_unfocus_hotkey(snap: &HookSnapshot, vk_code: u32) -> bool {
    if vk_code != snap.unfocus.vk {
        return false;
    }
    if snap.unfocus.ctrl && !modifier_down(mutefocus::keys::VK_CONTROL) {
        return false;
    }
    if snap.unfocus.alt && !modifier_down(mutefocus::keys::VK_MENU) {
        return false;
    }
    if snap.unfocus.shift && !modifier_down(mutefocus::keys::VK_SHIFT) {
        return false;
    }
    // 修飾なしの単体キーはアンフォーカスに使わない（parse 側でも弾いている）
    snap.unfocus.ctrl || snap.unfocus.alt || snap.unfocus.shift
}

fn trigger_callback() {
    if let Some(cb) = TRIGGER.get() {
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
        let title_len = GetWindowTextLengthW(hwnd);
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
            LPARAM(&mut param as *mut EnumParam as isize),
        );
    }
    param.hwnd
}

unsafe fn send_vk(vk: u16, down: bool) {
    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: 0,
                dwFlags: if down {
                    KEYBD_EVENT_FLAGS(0)
                } else {
                    KEYEVENTF_KEYUP
                },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let _ = SendInput(1, &input, std::mem::size_of::<INPUT>() as i32);
}

struct AltPress;

impl AltPress {
    unsafe fn press() -> Self {
        send_vk(0x12, true);
        Self
    }
}

impl Drop for AltPress {
    fn drop(&mut self) {
        unsafe {
            send_vk(0x12, false);
        }
    }
}

fn fallback_unfocus_hwnd() -> HWND {
    unsafe {
        let taskbar = FindWindowW(windows::core::w!("Shell_TrayWnd"), None);
        if taskbar.0 != 0 {
            return taskbar;
        }
        let progman = FindWindowW(windows::core::w!("Progman"), None);
        if progman.0 != 0 {
            return progman;
        }
        GetDesktopWindow()
    }
}

pub fn unfocus_game() {
    unsafe {
        let _alt = AltPress::press();
        let _ = SetForegroundWindow(fallback_unfocus_hwnd());
    }
}

pub fn refocus_game() {
    for pid in target_pids() {
        if let Some(game_hwnd) = find_hwnd_by_pid(pid) {
            unsafe {
                let _alt = AltPress::press();
                let _ = ShowWindow(game_hwnd, SW_SHOW);
                let _ = SetForegroundWindow(game_hwnd);
            }
            return;
        }
    }
    if let Some(pid) = first_target_pid() {
        if let Some(game_hwnd) = find_hwnd_by_pid(pid) {
            unsafe {
                let _alt = AltPress::press();
                let _ = ShowWindow(game_hwnd, SW_SHOW);
                let _ = SetForegroundWindow(game_hwnd);
            }
        }
    }
}

fn save_trigger_config(trigger_type: TriggerType, value: &str) {
    RECORDING_MODE_FLAG.store(false, Ordering::Relaxed);
    let mut cfg = crate::SHARED_CONFIG.lock().unwrap();
    cfg.trigger_type = trigger_type;
    match trigger_type {
        TriggerType::Keyboard => cfg.keyboard_key = value.to_string(),
        TriggerType::Mouse => {
            cfg.mouse_button = match value {
                "x1" => MouseButton::X1,
                "x2" => MouseButton::X2,
                _ => MouseButton::Middle,
            };
        }
    }
    let _ = cfg.save();
    update_config(cfg.clone());
    if let Some(hwnd) = *crate::MAIN_HWND.lock().unwrap() {
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                hwnd,
                WM_APP_UPDATE,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

fn cancel_recording() {
    RECORDING_MODE_FLAG.store(false, Ordering::Relaxed);
    if let Some(hwnd) = *crate::MAIN_HWND.lock().unwrap() {
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                hwnd,
                WM_APP_UPDATE,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

fn mark_key(vk: u32, down: bool) -> bool {
    let idx = vk as usize;
    if idx >= KEY_DOWN.len() {
        return false;
    }
    if down {
        KEY_DOWN[idx].swap(true, Ordering::Relaxed)
    } else {
        KEY_DOWN[idx].store(false, Ordering::Relaxed);
        false
    }
}

unsafe extern "system" fn keyboard_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let wparam_val = wparam.0 as u32;
        let hook_struct = *(lparam.0 as *const KBDLLHOOKSTRUCT);
        let vk = hook_struct.vkCode;

        if wparam_val == WM_KEYUP || wparam_val == WM_SYSKEYUP {
            mark_key(vk, false);
            return CallNextHookEx(None, code, wparam, lparam);
        }

        if wparam_val == WM_KEYDOWN || wparam_val == WM_SYSKEYDOWN {
            let repeated = mark_key(vk, true);

            if RECORDING_MODE_FLAG.load(Ordering::Relaxed) {
                if vk == VK_ESCAPE {
                    cancel_recording();
                    return LRESULT(1);
                }
                if let Some(key_str) = vk_to_key_str(vk) {
                    save_trigger_config(TriggerType::Keyboard, &key_str);
                    return LRESULT(1);
                }
                return CallNextHookEx(None, code, wparam, lparam);
            }

            if !repeated {
                if let Some(snap) = snapshot() {
                    if check_unfocus_hotkey(&snap, vk) {
                        unfocus_game();
                        return LRESULT(1);
                    }
                    if check_trigger_keyboard(&snap, vk) {
                        trigger_callback();
                        return LRESULT(1);
                    }
                }
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

unsafe extern "system" fn mouse_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let wparam_val = wparam.0 as u32;

        if RECORDING_MODE_FLAG.load(Ordering::Relaxed) {
            let hook_struct = *(lparam.0 as *const MSLLHOOKSTRUCT);
            if wparam_val == WM_MBUTTONDOWN {
                save_trigger_config(TriggerType::Mouse, "middle");
                return LRESULT(1);
            }
            if wparam_val == WM_XBUTTONDOWN {
                let xbutton = (hook_struct.mouseData >> 16) as u16;
                let btn_str = match xbutton {
                    1 => "x1",
                    2 => "x2",
                    _ => {
                        return CallNextHookEx(None, code, wparam, lparam);
                    }
                };
                save_trigger_config(TriggerType::Mouse, btn_str);
                return LRESULT(1);
            }
            if wparam_val == WM_LBUTTONDOWN {
                cancel_recording();
            }
        } else if wparam_val == WM_MBUTTONDOWN || wparam_val == WM_XBUTTONDOWN {
            let hook_struct = *(lparam.0 as *const MSLLHOOKSTRUCT);
            if let Some(snap) = snapshot() {
                if check_trigger_mouse(&snap, wparam_val, &hook_struct) {
                    trigger_callback();
                }
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

pub fn start<F>(config: Config, callback: F)
where
    F: Fn() + Send + Sync + 'static,
{
    publish_snapshot(&config);
    let _ = TRIGGER.set(Box::new(callback));

    std::thread::spawn(|| {
        unsafe {
            let hinstance =
                windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default();

            let kb_hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook_proc), hinstance, 0).ok();
            let ms_hook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook_proc), hinstance, 0).ok();

            if let Ok(mut hooks) = HOOKS.lock() {
                hooks.kb_hook = kb_hook;
                hooks.ms_hook = ms_hook;
                hooks.hook_thread_id = windows::Win32::System::Threading::GetCurrentThreadId();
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
    publish_snapshot(&new_config);
}

pub fn stop() {
    let mut hooks = HOOKS.lock().unwrap();
    unsafe {
        if let Some(hook) = hooks.kb_hook.take() {
            let _ = UnhookWindowsHookEx(hook);
        }
        if let Some(hook) = hooks.ms_hook.take() {
            let _ = UnhookWindowsHookEx(hook);
        }
        if hooks.hook_thread_id != 0 {
            let _ = windows::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                hooks.hook_thread_id,
                windows::Win32::UI::WindowsAndMessaging::WM_QUIT,
                WPARAM(0),
                LPARAM(0),
            );
            hooks.hook_thread_id = 0;
        }
    }
}
