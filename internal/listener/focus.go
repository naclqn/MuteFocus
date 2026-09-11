package listener

import (
	"syscall"
	"unsafe"

	"golang.org/x/sys/windows"
)

var (
	modUser32                 = windows.NewLazySystemDLL("user32.dll")
	procFindWindowW           = modUser32.NewProc("FindWindowW")
	procSetForegroundWindow   = modUser32.NewProc("SetForegroundWindow")
	procKeybdEvent            = modUser32.NewProc("keybd_event")
	procEnumWindows           = modUser32.NewProc("EnumWindows")
	procGetWindowThreadPID    = modUser32.NewProc("GetWindowThreadProcessId")
	procIsWindowVisible       = modUser32.NewProc("IsWindowVisible")
	procGetWindowLongW        = modUser32.NewProc("GetWindowLongW")
	procGetWindowTextLengthW  = modUser32.NewProc("GetWindowTextLengthW")
	procShowWindow            = modUser32.NewProc("ShowWindow")
	procGetForegroundWindow   = modUser32.NewProc("GetForegroundWindow")
	procGetKeyState           = modUser32.NewProc("GetKeyState")
	procSetWindowsHookExW     = modUser32.NewProc("SetWindowsHookExW")
	procUnhookWindowsHookEx   = modUser32.NewProc("UnhookWindowsHookEx")
	procCallNextHookEx        = modUser32.NewProc("CallNextHookEx")
	procPostThreadMessageW    = modUser32.NewProc("PostThreadMessageW")
)

const (
	VK_CONTROL      = 0x11
	VK_MENU         = 0x12
	KEYEVENTF_KEYUP = 0x0002
	GWL_STYLE       = 0xFFFFFFF0 // -16 in 32-bit two's complement
	WS_CHILD        = 0x40000000
	SW_SHOW         = 5
	WH_KEYBOARD_LL   = 13
	WH_MOUSE_LL      = 14
	WM_KEYDOWN       = 0x0100
	WM_SYSKEYDOWN    = 0x0104
	WM_MBUTTONDOWN   = 0x0207
	WM_XBUTTONDOWN   = 0x020B
	WM_LBUTTONDOWN   = 0x0201
	WM_QUIT          = 0x0012
)

// keyEventAlt simulates an Alt key press or release to bypass Windows Foreground Lock rules.
func keyEventAlt(down bool) {
	var flags uintptr
	if !down {
		flags = KEYEVENTF_KEYUP
	}
	_, _, _ = procKeybdEvent.Call(VK_MENU, 0, flags, 0)
}

// IsTargetForeground checks if the currently active window belongs to the target PID.
func IsTargetForeground(targetPID uint32) bool {
	if targetPID == 0 {
		return false
	}
	hwnd, _, _ := procGetForegroundWindow.Call()
	if hwnd == 0 {
		return false
	}
	var pid uint32
	_, _, _ = procGetWindowThreadPID.Call(hwnd, uintptr(unsafe.Pointer(&pid)))
	return pid == targetPID
}

// UnfocusGame moves focus to the Windows taskbar (Shell_TrayWnd).
func UnfocusGame() {
	taskbarStr, _ := windows.UTF16PtrFromString("Shell_TrayWnd")
	taskbarHwnd, _, _ := procFindWindowW.Call(uintptr(unsafe.Pointer(taskbarStr)), 0)
	if taskbarHwnd != 0 {
		keyEventAlt(true)
		_, _, _ = procSetForegroundWindow.Call(taskbarHwnd)
		keyEventAlt(false)
	}
}

type enumParam struct {
	targetPID uint32
	hwnd      uintptr
}

func enumWindowsCallback(hwnd uintptr, lparam uintptr) uintptr {
	param := (*enumParam)(*(*unsafe.Pointer)(unsafe.Pointer(&lparam)))
	var pid uint32
	_, _, _ = procGetWindowThreadPID.Call(hwnd, uintptr(unsafe.Pointer(&pid)))

	if pid == param.targetPID {
		visible, _, _ := procIsWindowVisible.Call(hwnd)
		if visible != 0 {
			titleLen, _, _ := procGetWindowTextLengthW.Call(hwnd)
			if titleLen > 0 {
				style, _, _ := procGetWindowLongW.Call(hwnd, uintptr(GWL_STYLE))
				if (uint32(style) & WS_CHILD) == 0 {
					param.hwnd = hwnd
					return 0 // stop enumeration
				}
			}
		}
	}
	return 1 // continue enumeration
}

// FindHwndByPID searches for the main visible top-level window of a given PID.
func FindHwndByPID(pid uint32) uintptr {
	if pid == 0 {
		return 0
	}
	param := enumParam{targetPID: pid}
	cb := syscall.NewCallback(enumWindowsCallback)
	_, _, _ = procEnumWindows.Call(cb, uintptr(unsafe.Pointer(&param)))
	return param.hwnd
}

// RefocusGame restores and brings the game window to the foreground.
func RefocusGame(targetPID uint32) {
	hwnd := FindHwndByPID(targetPID)
	if hwnd != 0 {
		keyEventAlt(true)
		_, _, _ = procShowWindow.Call(hwnd, SW_SHOW)
		_, _, _ = procSetForegroundWindow.Call(hwnd)
		keyEventAlt(false)
	}
}
