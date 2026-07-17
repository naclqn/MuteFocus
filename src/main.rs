#![windows_subsystem = "windows"]

mod config;
mod volume;
mod listener;
mod gui;
mod tray;

use std::sync::Mutex;
use std::time::Duration;
use windows::Win32::Foundation::{HWND, LRESULT, WPARAM, LPARAM};
use windows::Win32::UI::Shell::IsUserAnAdmin;
use windows::Win32::UI::WindowsAndMessaging::{
    SW_SHOWNORMAL, RegisterClassW, CreateWindowExW, DefWindowProcW, WNDCLASSW,
    CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, HMENU, DestroyWindow,
    PostQuitMessage, GetMessageW, MSG, TranslateMessage, DispatchMessageW,
    SetForegroundWindow, LoadIconW, IDI_APPLICATION, WM_USER, WM_COMMAND, WM_DESTROY,
    WINDOW_EX_STYLE, WINDOW_STYLE, ShowWindow, SW_HIDE, SW_SHOW,
    WM_CLOSE, WM_CREATE
};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, FW_NORMAL, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS,
    CLIP_DEFAULT_PRECIS, DEFAULT_QUALITY, DEFAULT_PITCH, FF_DONTCARE
};
use windows::core::w;
use std::os::windows::ffi::OsStrExt;
use once_cell::sync::Lazy;

pub const WM_APP_UPDATE: u32 = WM_USER + 10;

// Global States
static MAIN_HWND: Mutex<Option<HWND>> = Mutex::new(None);
static EXIT_TRIGGERED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static SHARED_CONFIG: Lazy<Mutex<config::Config>> = Lazy::new(|| Mutex::new(config::Config::default()));

struct AppState {
    is_running_cached: bool,
    audio_status: String,
    proc_list: Vec<String>,
}
static APP_STATE: Lazy<Mutex<AppState>> = Lazy::new(|| Mutex::new(AppState {
    is_running_cached: false,
    audio_status: "N/A".to_string(),
    proc_list: Vec::new(),
}));

fn is_admin() -> bool {
    unsafe { IsUserAnAdmin().as_bool() }
}

fn to_wide_null(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn elevate() {
    let exe_path = std::env::current_exe().unwrap_or_default();
    let exe_path_str = exe_path.to_string_lossy();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args_str = args.join(" ");

    let wide_exe = to_wide_null(&exe_path_str);
    let wide_args = to_wide_null(&args_str);

    unsafe {
        let result = windows::Win32::UI::Shell::ShellExecuteW(
            HWND::default(),
            w!("runas"),
            windows::core::PCWSTR(wide_exe.as_ptr()),
            windows::core::PCWSTR(wide_args.as_ptr()),
            None,
            SW_SHOWNORMAL,
        );
        
        if result.0 > 32 {
            std::process::exit(0);
        } else {
            eprintln!("管理者権限への昇格に失敗しました。エラーコード: {}", result.0);
            std::thread::sleep(Duration::from_secs(3));
            std::process::exit(1);
        }
    }
}

// Window Procedure for Main GUI Window
unsafe extern "system" fn main_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_CREATE => {
            let hinstance = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default();
            let hmodule = windows::Win32::Foundation::HINSTANCE(hinstance.0);

            // Create modern Yu Gothic UI font
            let hfont = CreateFontW(
                -12, 0, 0, 0,
                FW_NORMAL.0 as i32, 0, 0, 0,
                DEFAULT_CHARSET.0 as u32,
                OUT_DEFAULT_PRECIS.0 as u32,
                CLIP_DEFAULT_PRECIS.0 as u32,
                DEFAULT_QUALITY.0 as u32,
                DEFAULT_PITCH.0 as u32 | FF_DONTCARE.0 as u32,
                w!("Yu Gothic UI"),
            );

            let cfg = SHARED_CONFIG.lock().unwrap();
            gui::create_controls(hwnd, hmodule, hfont, &cfg);

            LRESULT(0)
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as u16;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u16;

            if id == gui::ID_COMBO_PROCESS && code as u32 == windows::Win32::UI::WindowsAndMessaging::CBN_SELCHANGE {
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
                trigger_manual_mute();
            } else if id == gui::ID_BTN_TRAY {
                ShowWindow(hwnd, SW_HIDE);
            } else if id == gui::ID_BTN_HOTKEY {
                // Toggle recording mode
                let current = listener::RECORDING_MODE_FLAG.load(std::sync::atomic::Ordering::Relaxed);
                let next = !current;
                listener::RECORDING_MODE_FLAG.store(next, std::sync::atomic::Ordering::Relaxed);

                if next {
                    gui::set_hotkey_btn_text("キー入力待ち... (Escで戻る)");
                } else {
                    let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(hwnd, WM_APP_UPDATE, WPARAM(0), LPARAM(0));
                }
            }

            LRESULT(0)
        }
        WM_APP_UPDATE => {
            let (is_running, audio_status, proc_list) = {
                let state = APP_STATE.lock().unwrap();
                (state.is_running_cached, state.audio_status.clone(), state.proc_list.clone())
            };
            let cfg = SHARED_CONFIG.lock().unwrap().clone();
            gui::update_ui(&cfg, &audio_status, is_running, &proc_list);
            
            LRESULT(0)
        }
        WM_CLOSE => {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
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
    EXIT_TRIGGERED.store(true, std::sync::atomic::Ordering::Relaxed);
    unsafe {
        if let Some(hwnd) = *MAIN_HWND.lock().unwrap() {
            let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

// Thread-safe trigger for manual mute
static CHANNEL_TX: Mutex<Option<std::sync::mpsc::Sender<()>>> = Mutex::new(None);
fn trigger_manual_mute() {
    if let Some(ref tx) = *CHANNEL_TX.lock().unwrap() {
        let _ = tx.send(());
    }
}

fn main() {
    // 1. Check & Enforce Administrator privileges
    if !is_admin() {
        elevate();
        return;
    }

    // Set panic hook to log any panic to mutefocus_panic.log
    std::panic::set_hook(Box::new(|info| {
        let msg = if let Some(s) = info.payload().downcast_ref::<&str>() {
            *s
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.as_str()
        } else {
            "Unknown panic"
        };
        let location = info.location().map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column())).unwrap_or_else(|| "unknown location".to_string());
        let panic_msg = format!("Panic occurred: {} at {}", msg, location);
        
        let mut log_path = std::env::current_exe().unwrap_or_else(|_| std::path::PathBuf::from("."));
        log_path.pop();
        log_path.push("mutefocus_panic.log");
        
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(log_path) {
            use std::io::Write;
            let _ = writeln!(file, "{}", panic_msg);
        }
    }));

    // 2. Load Config
    let config = config::Config::load();
    *SHARED_CONFIG.lock().unwrap() = config.clone();

    // 3. Create Main Win32 GUI Window
    let main_hwnd = unsafe {
        let hinstance = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default();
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
                | windows::Win32::UI::WindowsAndMessaging::WS_MINIMIZEBOX.0
            ),
            CW_USEDEFAULT, CW_USEDEFAULT, 416, 300, // W: 400 + frame, H: 260 + frame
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

        // Show window initially
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        hwnd
    };

    // 4. Start Win32 System Tray in a background thread
    std::thread::spawn(move || {
        unsafe {
            tray::setup_tray_icon(main_hwnd);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, HWND(0), 0, 0).as_bool() {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    });

    // 5. Create channel for hotkey triggers and worker thread to handle COM calls safely
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    *CHANNEL_TX.lock().unwrap() = Some(tx.clone());

    std::thread::spawn(move || {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            );
        }
        while rx.recv().is_ok() {
            let target_proc = {
                let cfg = SHARED_CONFIG.lock().unwrap();
                cfg.target_process.clone()
            };
            let (new_mute, success) = volume::toggle_mute(&target_proc);
            
            if success {
                if let Some(muted) = new_mute {
                    if muted {
                        listener::unfocus_game();
                    } else {
                        listener::refocus_game();
                    }
                }
            }
            
            // Post update command to main thread immediately
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(main_hwnd, WM_APP_UPDATE, WPARAM(0), LPARAM(0));
            }
        }
    });

    // Start background listener sending events to the channel
    let tx_clone = tx.clone();
    listener::start(config.clone(), move || {
        let _ = tx_clone.send(());
    });

    // 6. Spawn background checker thread to dynamically poll audio sessions & target process status
    std::thread::spawn(move || {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            );
        }

        loop {
            if EXIT_TRIGGERED.load(std::sync::atomic::Ordering::Relaxed) {
                break;
            }

            let target_proc = {
                let cfg = SHARED_CONFIG.lock().unwrap();
                cfg.target_process.clone()
            };

            let pid = volume::get_process_pid(&target_proc);
            listener::update_target_pid(pid);

            let is_running = pid.is_some();
            let mut audio_status = "N/A".to_string();

            if is_running {
                if let Some(muted) = volume::get_mute_status(&target_proc) {
                    let emoji = if muted { "🔇 (Muted)" } else { "🔊 (Active)" };
                    audio_status = format!("Active {}", emoji);
                } else {
                    audio_status = "Inactive 🔇".to_string();
                }
            }

            // Fetch running audio session process list to populate dropdown
            let list = volume::get_audio_process_list();

            {
                let mut state = APP_STATE.lock().unwrap();
                state.is_running_cached = is_running;
                state.audio_status = audio_status;
                state.proc_list = list;
            }

            // Signal UI thread to update controls
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(main_hwnd, WM_APP_UPDATE, WPARAM(0), LPARAM(0));
            }

            std::thread::sleep(Duration::from_millis(1500));
        }
    });

    // 7. Initial UI update
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(main_hwnd, WM_APP_UPDATE, WPARAM(0), LPARAM(0));
    }

    // Run Win32 message loop for main window on the main thread
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND(0), 0, 0).as_bool() {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    // Clean up on exit
    unsafe {
        tray::cleanup_tray_icon();
    }
    listener::stop();
}
