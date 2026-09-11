package tray

import (
	"sync"
	"syscall"
	"unsafe"

	"golang.org/x/sys/windows"
)

var (
	modShell32            = windows.NewLazySystemDLL("shell32.dll")
	modUser32             = windows.NewLazySystemDLL("user32.dll")
	procShellNotifyIconW  = modShell32.NewProc("Shell_NotifyIconW")
	procCreatePopupMenu   = modUser32.NewProc("CreatePopupMenu")
	procAppendMenuW       = modUser32.NewProc("AppendMenuW")
	procTrackPopupMenu    = modUser32.NewProc("TrackPopupMenu")
	procDestroyMenu       = modUser32.NewProc("DestroyMenu")
	procGetCursorPos      = modUser32.NewProc("GetCursorPos")
	procSetForeground     = modUser32.NewProc("SetForegroundWindow")
	procLoadIconW         = modUser32.NewProc("LoadIconW")
)

const (
	NIM_ADD         = 0x00000000
	NIM_MODIFY      = 0x00000001
	NIM_DELETE      = 0x00000002
	NIF_MESSAGE     = 0x00000001
	NIF_ICON        = 0x00000002
	NIF_TIP         = 0x00000004
	WM_USER         = 0x0400
	WM_TRAYICON     = WM_USER + 1
	ID_TRAY_SHOW    = 1001
	ID_TRAY_EXIT    = 1002
	MF_STRING       = 0x00000000
	TPM_LEFTALIGN   = 0x0000
	WM_LBUTTONDBLCLK = 0x0203
	WM_RBUTTONUP    = 0x0205
	IDI_APPLICATION = 32512
)

type POINT struct {
	X int32
	Y int32
}

type NOTIFYICONDATAW struct {
	CbSize           uint32
	HWnd             uintptr
	UID              uint32
	UFlags           uint32
	UCallbackMessage uint32
	HIcon            uintptr
	SzTip            [128]uint16
	DwState          uint32
	DwStateMask      uint32
	SzInfo           [256]uint16
	TimeoutOrVersion uint32
	SzInfoTitle      [64]uint16
	DwInfoFlags      uint32
	GuidItem         windows.GUID
	HBalloonIcon     uintptr
}

type Manager struct {
	mu   sync.Mutex
	hwnd uintptr
	nid  NOTIFYICONDATAW
}

var instance Manager

// SetupTrayIcon creates the system tray notification icon for the specified window.
func SetupTrayIcon(hwnd uintptr) error {
	instance.mu.Lock()
	defer instance.mu.Unlock()

	icon, _, _ := procLoadIconW.Call(0, IDI_APPLICATION)

	instance.hwnd = hwnd
	instance.nid = NOTIFYICONDATAW{
		HWnd:             hwnd,
		UID:              1,
		UFlags:           NIF_ICON | NIF_MESSAGE | NIF_TIP,
		UCallbackMessage: WM_TRAYICON,
		HIcon:            icon,
	}
	instance.nid.CbSize = uint32(unsafe.Sizeof(instance.nid))

	tip := syscall.StringToUTF16("MuteFocus Controller")
	copy(instance.nid.SzTip[:], tip)

	r, _, err := procShellNotifyIconW.Call(NIM_ADD, uintptr(unsafe.Pointer(&instance.nid)))
	if r == 0 {
		return err
	}
	return nil
}

// CleanupTrayIcon removes the system tray icon from Windows.
func CleanupTrayIcon() {
	instance.mu.Lock()
	defer instance.mu.Unlock()

	if instance.hwnd != 0 {
		_, _, _ = procShellNotifyIconW.Call(NIM_DELETE, uintptr(unsafe.Pointer(&instance.nid)))
		instance.hwnd = 0
	}
}

// ShowTrayMenu displays the popup context menu for the system tray icon.
func ShowTrayMenu(hwnd uintptr) {
	menu, _, _ := procCreatePopupMenu.Call()
	if menu == 0 {
		return
	}
	defer procDestroyMenu.Call(menu)

	restoreText, _ := windows.UTF16PtrFromString("表示 (Restore)")
	exitText, _ := windows.UTF16PtrFromString("終了 (Exit)")

	_, _, _ = procAppendMenuW.Call(menu, MF_STRING, ID_TRAY_SHOW, uintptr(unsafe.Pointer(restoreText)))
	_, _, _ = procAppendMenuW.Call(menu, MF_STRING, ID_TRAY_EXIT, uintptr(unsafe.Pointer(exitText)))

	var pos POINT
	_, _, _ = procGetCursorPos.Call(uintptr(unsafe.Pointer(&pos)))

	// SetForegroundWindow is required before TrackPopupMenu so clicking outside closes the menu
	_, _, _ = procSetForeground.Call(hwnd)

	_, _, _ = procTrackPopupMenu.Call(
		menu,
		TPM_LEFTALIGN,
		uintptr(pos.X),
		uintptr(pos.Y),
		0,
		hwnd,
		0,
	)
}

// HandleTrayEvent handles WM_TRAYICON message events.
func HandleTrayEvent(hwnd uintptr, lparam uintptr, onRestore func(), onExit func()) {
	event := uint32(lparam)
	switch event {
	case WM_LBUTTONDBLCLK:
		if onRestore != nil {
			onRestore()
		}
	case WM_RBUTTONUP:
		ShowTrayMenu(hwnd)
	}
}
