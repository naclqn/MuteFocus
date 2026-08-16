
mod gui;
mod listener;
mod tray;
mod volume;

use mutefocus::config::{self, Config};
use mutefocus::wide::to_wide_null;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;
use windows::core::w;
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, DeleteObject, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DEFAULT_QUALITY,
    FF_DONTCARE, FW_NORMAL, HGDIOBJ, OUT_DEFAULT_PRECIS,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Shell::{IsUserAnAdmin, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowW, GetMessageW,
    LoadIconW, PostMessageW, PostQuitMessage, RegisterClassW, SetForegroundWindow, ShowWindow,
    TranslateMessage, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, HMENU, IDI_APPLICATION, MSG,
    SW_HIDE, SW_SHOW, SW_SHOWNORMAL, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_COMMAND, WM_CREATE,
    WM_DESTROY, WM_USER, WNDCLASSW,
};

pub const WM_APP_UPDATE: u32 = WM_USER + 10;
const WM_APP_EXIT: u32 = WM_USER + 11;
const INSTANCE_MUTEX_NAME: windows::core::PCWSTR = w!("Local\\MuteFocus.SingleInstance");

static MAIN_HWND: Mutex<Option<HWND>> = Mutex::new(None);
static EXIT_TRIGGERED: AtomicBool = AtomicBool::new(false);
static SHARED_CONFIG: LazyLock<Mutex<Config>> = LazyLock::new(|| Mutex::new(Config::default()));
static GUI_FONT: Mutex<Option<windows::Win32::Graphics::Gdi::HFONT>> = Mutex::new(None);
static INSTANCE_MUTEX: Mutex<Option<HANDLE>> = Mutex::new(None);
static CHANNEL_TX: Mutex<Option<std::sync::mpsc::Sender<()>>> = Mutex::new(None);

struct AppState {
    is_running_cached: bool,
    audio_status: String,
    proc_list: Vec<String>,
    last_action: String,
}

static APP_STATE: LazyLock<Mutex<AppState>> = LazyLock::new(|| {
    Mutex::new(AppState {
        is_running_cached: false,
        audio_status: "N/A".to_string(),
        proc_list: Vec::new(),
        last_action: String::new(),
    })
});

pub fn is_admin() -> bool {
    unsafe { IsUserAnAdmin().as_bool() }
}

fn try_elevate() -> bool {
    let exe_path = std::env::current_exe().unwrap_or_default();
    let exe_path_str = exe_path.to_string_lossy();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args_str = args.join(" ");

    let wide_exe = to_wide_null(&exe_path_str);
    let wide_args = to_wide_null(&args_str);

    unsafe {
        let result = ShellExecuteW(
            HWND::default(),
            w!("runas"),
            windows::core::PCWSTR(wide_exe.as_ptr()),
            windows::core::PCWSTR(wide_args.as_ptr()),
            None,
            SW_SHOWNORMAL,
        );
        result.0 > 32
    }
}

fn release_instance_mutex() {
    if let Ok(mut guard) = INSTANCE_MUTEX.lock() {
        if let Some(handle) = guard.take() {
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(handle);
            }
        }
    }
}

fn acquire_instance_mutex() -> bool {
    unsafe {
        match CreateMutexW(None, true, INSTANCE_MUTEX_NAME) {
            Ok(handle) => {
                let already = windows::Win32::Foundation::GetLastError() == ERROR_ALREADY_EXISTS;
                if already {
                    let _ = windows::Win32::Foundation::CloseHandle(handle);
                    false
                } else {
                    *INSTANCE_MUTEX.lock().unwrap() = Some(handle);
                    true
                }
            }
            Err(_) => true,
        }
    }
}

fn activate_existing_instance() {
    unsafe {
        let hwnd = FindWindowW(w!("MuteFocusMainWindow"), None);
        if hwnd.0 != 0 {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

pub fn restart_as_admin() {
    if is_admin() {
        return;
    }
    release_instance_mutex();
    if try_elevate() {
        exit_app();
    } else {
        let _ = acquire_instance_mutex();
        if let Ok(mut state) = APP_STATE.lock() {
            state.last_action = "管理者への昇格に失敗しました".to_string();
        }
        if let Some(hwnd) = *MAIN_HWND.lock().unwrap() {
            unsafe {
                let _ = PostMessageW(hwnd, WM_APP_UPDATE, WPARAM(0), LPARAM(0));
            }
        }
    }
}

unsafe extern "system" fn main_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_CREATE => {
            let hinstance = GetModuleHandleW(None).unwrap_or_default();
            let hmodule = windows::Win32::Foundation::HINSTANCE(hinstance.0);

            let hfont = CreateFontW(
                -12,
                0,
                0,
                0,
                FW_NORMAL.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET.0 as u32,
                OUT_DEFAULT_PRECIS.0 as u32,
                CLIP_DEFAULT_PRECIS.0 as u32,
                DEFAULT_QUALITY.0 as u32,
                DEFAULT_PITCH.0 as u32 | FF_DONTCARE.0 as u32,
                w!("Yu Gothic UI"),
            );
            *GUI_FONT.lock().unwrap() = Some(hfont);

            let cfg = SHARED_CONFIG.lock().unwrap();
            gui::create_controls(hwnd, hmodule, hfont, &cfg);

            LRESULT(0)
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as u16;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u16;

            if id == gui::ID_COMBO_PROCESS
                && code as u32 == windows::Win32::UI::WindowsAndMessaging::CBN_SELCHANGE
            {
                if let Some(text) = gui::get_selected_process() {
                    let mut cfg = SHARED_CONFIG.lock().unwrap();
                    cfg.target_process = text;
                    let _ = cfg.save();
                    listener::update_config(cfg.clone());
                }
            } else if id == gui::ID_CHECK_ACTIVE {
                let checked = gui::get_checkbox_checked();
                let mut cfg = SHARED_CONFIG.lock().unwrap();
                cfg.active_only = checked;
                let _ = cfg.save();
                listener::update_config(cfg.clone());
            } else if id == gui::ID_BTN_MANUAL {
                request_mute_toggle();
            } else if id == gui::ID_BTN_TRAY {
                let _ = ShowWindow(hwnd, SW_HIDE);
            } else if id == gui::ID_BTN_HOTKEY {
                let current = listener::RECORDING_MODE_FLAG.load(Ordering::Relaxed);
                let next = !current;
                listener::RECORDING_MODE_FLAG.store(next, Ordering::Relaxed);

                if next {
                    gui::set_hotkey_btn_text("キー入力待ち... (Escで戻る)");
                } else {
                    let _ = PostMessageW(hwnd, WM_APP_UPDATE, WPARAM(0), LPARAM(0));
                }
            }

            LRESULT(0)
        }
        WM_APP_UPDATE => {
            let (is_running, audio_status, proc_list, last_action) = {
                let state = APP_STATE.lock().unwrap();
                (
                    state.is_running_cached,
                    state.audio_status.clone(),
                    state.proc_list.clone(),
                    state.last_action.clone(),
                )
            };
            let cfg = SHARED_CONFIG.lock().unwrap().clone();
            gui::update_ui(&cfg, &audio_status, is_running, &proc_list, &last_action);
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = ShowWindow(hwnd, SW_HIDE);
            LRESULT(0)
        }
        WM_APP_EXIT => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            if let Some(font) = GUI_FONT.lock().unwrap().take() {
                let _ = DeleteObject(HGDIOBJ(font.0));
            }
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn restore_window() {
    if let Some(hwnd) = *MAIN_HWND.lock().unwrap() {
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

pub fn exit_app() {
    EXIT_TRIGGERED.store(true, Ordering::Relaxed);
    unsafe {
        if let Some(hwnd) = *MAIN_HWND.lock().unwrap() {
            let _ = PostMessageW(hwnd, WM_APP_EXIT, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn request_mute_toggle() {
    if let Some(ref tx) = *CHANNEL_TX.lock().unwrap() {
        let _ = tx.send(());
    }
}

fn set_last_action(message: impl Into<String>) {
    if let Ok(mut state) = APP_STATE.lock() {
        state.last_action = message.into();
    }
}

fn main() {
    if !acquire_instance_mutex() {
        activate_existing_instance();
        return;
    }

    std::panic::set_hook(Box::new(|info| {
        let msg = if let Some(s) = info.payload().downcast_ref::<&str>() {
            *s
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.as_str()
        } else {
            "Unknown panic"
        };
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown location".to_string());
        let panic_msg = format!("Panic occurred: {msg} at {location}");

        let mut log_path = std::env::current_exe().unwrap_or_else(|_| std::path::PathBuf::from("."));
        log_path.pop();
        log_path.push("mutefocus_panic.log");

        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(log_path)
        {
            use std::io::Write;
            let _ = writeln!(file, "{panic_msg}");
        }
    }));

    let loaded = config::Config::load();
    *SHARED_CONFIG.lock().unwrap() = loaded.clone();

    let main_hwnd = unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let hmodule = windows::Win32::Foundation::HINSTANCE(hinstance.0);

        let wnd_class = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(main_wnd_proc),
            hInstance: hmodule,
            lpszClassName: w!("MuteFocusMainWindow"),
            hIcon: LoadIconW(None, IDI_APPLICATION).unwrap_or_default(),
            ..Default::default()
        };

        RegisterClassW(&wnd_class);

        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("MuteFocusMainWindow"),
            w!("MuteFocus Controller"),
            WINDOW_STYLE(
                windows::Win32::UI::WindowsAndMessaging::WS_OVERLAPPED.0
                    | windows::Win32::UI::WindowsAndMessaging::WS_CAPTION.0
                    | windows::Win32::UI::WindowsAndMessaging::WS_SYSMENU.0
                    | windows::Win32::UI::WindowsAndMessaging::WS_MINIMIZEBOX.0,
            ),
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            416,
            300,
            HWND(0),
            HMENU(0),
            hmodule,
            None,
        );

        if hwnd.0 == 0 {
            eprintln!("メインウィンドウの作成に失敗しました。");
            return;
        }

        *MAIN_HWND.lock().unwrap() = Some(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        hwnd
    };

    std::thread::spawn(move || unsafe {
        tray::setup_tray_icon(main_hwnd);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND(0), 0, 0).as_bool() {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });

    let (tx, rx) = std::sync::mpsc::channel::<()>();
    *CHANNEL_TX.lock().unwrap() = Some(tx.clone());

    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        loop {
            if EXIT_TRIGGERED.load(Ordering::Relaxed) {
                break;
            }
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(()) => {
                    let target_proc = SHARED_CONFIG.lock().unwrap().target_process.clone();
                    match volume::toggle_mute(&target_proc) {
                        Ok(muted) => {
                            if muted {
                                listener::unfocus_game();
                            } else {
                                listener::refocus_game();
                            }
                            set_last_action(if muted {
                                "ミュートしました"
                            } else {
                                "ミュートを解除しました"
                            });
                        }
                        Err(err) => {
                            set_last_action(err.message());
                        }
                    }
                    unsafe {
                        let _ = PostMessageW(main_hwnd, WM_APP_UPDATE, WPARAM(0), LPARAM(0));
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        unsafe {
            CoUninitialize();
        }
    });

    let tx_clone = tx.clone();
    listener::start(loaded.clone(), move || {
        let _ = tx_clone.send(());
    });

    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }

        loop {
            if EXIT_TRIGGERED.load(Ordering::Relaxed) {
                break;
            }

            let target_proc = SHARED_CONFIG.lock().unwrap().target_process.clone();
            let pids = volume::get_process_pids(&target_proc);
            listener::update_target_pids(&pids);

            let is_running = !pids.is_empty();
            let mut audio_status = "N/A".to_string();

            if target_proc.is_empty() {
                audio_status = "未選択".to_string();
            } else if is_running {
                if let Some(muted) = volume::get_mute_status(&target_proc) {
                    let emoji = if muted { "🔇 (Muted)" } else { "🔊 (Active)" };
                    audio_status = format!("Active {emoji}");
                } else {
                    audio_status = "Inactive 🔇".to_string();
                }
            }

            let list = volume::get_audio_process_list();

            {
                let mut state = APP_STATE.lock().unwrap();
                state.is_running_cached = is_running;
                state.audio_status = audio_status;
                state.proc_list = list;
            }

            unsafe {
                let _ = PostMessageW(main_hwnd, WM_APP_UPDATE, WPARAM(0), LPARAM(0));
            }

            std::thread::sleep(Duration::from_millis(1500));
        }
        unsafe {
            CoUninitialize();
        }
    });

    unsafe {
        let _ = PostMessageW(main_hwnd, WM_APP_UPDATE, WPARAM(0), LPARAM(0));
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND(0), 0, 0).as_bool() {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    EXIT_TRIGGERED.store(true, Ordering::Relaxed);
    *CHANNEL_TX.lock().unwrap() = None;
    listener::stop();
    tray::request_tray_shutdown();
    release_instance_mutex();
}
