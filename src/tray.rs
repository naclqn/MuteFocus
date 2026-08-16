use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    GetCursorPos, LoadIconW, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW,
    SetForegroundWindow, TrackPopupMenu, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, HMENU, IDI_APPLICATION,
    MF_STRING, TPM_LEFTALIGN, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_COMMAND, WM_DESTROY,
    WM_LBUTTONUP, WM_RBUTTONUP, WNDCLASSW,
};

pub const WM_TRAYICON: u32 = windows::Win32::UI::WindowsAndMessaging::WM_USER + 1;
pub const ID_TRAY_SHOW: usize = 1001;
pub const ID_TRAY_EXIT: usize = 1002;
pub const ID_TRAY_MUTE: usize = 1003;
pub const ID_TRAY_ADMIN: usize = 1004;

static DUMMY_HWND: Mutex<Option<HWND>> = Mutex::new(None);
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

fn tray_nid(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAYICON,
        hIcon: unsafe { LoadIconW(None, IDI_APPLICATION).unwrap_or_default() },
        ..Default::default()
    };

    let tip = w!("MuteFocus Controller");
    let len = tip.as_wide().len().min(nid.szTip.len() - 1);
    nid.szTip[..len].copy_from_slice(&tip.as_wide()[..len]);
    nid
}

unsafe fn add_tray_icon(hwnd: HWND) {
    let nid = tray_nid(hwnd);
    let _ = Shell_NotifyIconW(NIM_ADD, &nid);
}

pub unsafe fn setup_tray_icon(_main_hwnd: HWND) {
    let msg_id = RegisterWindowMessageW(w!("TaskbarCreated"));
    TASKBAR_CREATED.store(msg_id, Ordering::Relaxed);

    let hinstance = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default();
    let hmodule = windows::Win32::Foundation::HINSTANCE(hinstance.0);

    let wnd_class = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(dummy_wnd_proc),
        hInstance: hmodule,
        lpszClassName: w!("MuteFocusTrayWindow"),
        ..Default::default()
    };
    RegisterClassW(&wnd_class);

    let hwnd = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        w!("MuteFocusTrayWindow"),
        w!(""),
        WINDOW_STYLE(0),
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        HWND(0),
        HMENU(0),
        hmodule,
        None,
    );

    if hwnd.0 == 0 {
        return;
    }

    *DUMMY_HWND.lock().unwrap() = Some(hwnd);
    add_tray_icon(hwnd);
}

pub fn request_tray_shutdown() {
    if let Some(hwnd) = *DUMMY_HWND.lock().unwrap() {
        unsafe {
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe fn delete_tray_icon(hwnd: HWND) {
    let nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    };
    let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
}

unsafe fn show_tray_menu(hwnd: HWND) {
    let menu = match CreatePopupMenu() {
        Ok(menu) => menu,
        Err(_) => return,
    };
    let _ = AppendMenuW(menu, MF_STRING, ID_TRAY_SHOW, w!("表示 (Restore)"));
    let _ = AppendMenuW(menu, MF_STRING, ID_TRAY_MUTE, w!("消音切り替え (Mute)"));
    if !crate::is_admin() {
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            ID_TRAY_ADMIN,
            w!("管理者として再起動"),
        );
    }
    let _ = AppendMenuW(menu, MF_STRING, ID_TRAY_EXIT, w!("終了 (Exit)"));

    let mut pos = POINT::default();
    let _ = GetCursorPos(&mut pos);
    let _ = SetForegroundWindow(hwnd);
    let _ = TrackPopupMenu(menu, TPM_LEFTALIGN, pos.x, pos.y, 0, hwnd, None);
    let _ = DestroyMenu(menu);
}

unsafe extern "system" fn dummy_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let taskbar_created = TASKBAR_CREATED.load(Ordering::Relaxed);
    if taskbar_created != 0 && msg == taskbar_created {
        add_tray_icon(hwnd);
        return LRESULT(0);
    }

    match msg {
        WM_TRAYICON => {
            let event = lparam.0 as u32;
            match event {
                WM_LBUTTONUP => {
                    crate::restore_window();
                }
                WM_RBUTTONUP => {
                    show_tray_menu(hwnd);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = wparam.0;
            if id == ID_TRAY_SHOW {
                crate::restore_window();
            } else if id == ID_TRAY_MUTE {
                crate::request_mute_toggle();
            } else if id == ID_TRAY_ADMIN {
                crate::restart_as_admin();
            } else if id == ID_TRAY_EXIT {
                crate::exit_app();
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            delete_tray_icon(hwnd);
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            if let Ok(mut guard) = DUMMY_HWND.lock() {
                *guard = None;
            }
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
