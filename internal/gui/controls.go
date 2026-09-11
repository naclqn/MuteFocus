package gui

import (
	"fmt"
	"strings"
	"sync"
	"syscall"
	"unsafe"

	"github.com/naclqn/MuteFocus/internal/config"

	"golang.org/x/sys/windows"
)

var (
	modUser32        = windows.NewLazySystemDLL("user32.dll")
	modGdi32         = windows.NewLazySystemDLL("gdi32.dll")
	procCreateWindow = modUser32.NewProc("CreateWindowExW")
	procSendMessageW = modUser32.NewProc("SendMessageW")
	procCreateFontW  = modGdi32.NewProc("CreateFontW")
)

const (
	WS_CHILD         = 0x40000000
	WS_VISIBLE       = 0x10000000
	WS_TABSTOP       = 0x00010000
	CBS_DROPDOWNLIST = 0x0003
	BS_AUTOCHECKBOX  = 0x0003
	BS_PUSHBUTTON    = 0x0000

	CB_RESETCONTENT  = 0x014B
	CB_ADDSTRING     = 0x0143
	CB_SETCURSEL     = 0x014E
	CB_GETCURSEL     = 0x0147
	CB_GETLBTEXTLEN  = 0x0149
	CB_GETLBTEXT     = 0x0148
	CB_FINDSTRINGEXACT = 0x0158
	CB_GETDROPPEDSTATE = 0x0157

	BM_GETCHECK      = 0x00F0
	BM_SETCHECK      = 0x00F1
	BST_CHECKED      = 1
	BST_UNCHECKED    = 0

	WM_SETFONT       = 0x0030
	WM_SETTEXT       = 0x000C
)

type ControlHandles struct {
	mu               sync.Mutex
	hwndCombo        uintptr
	hwndCheckActive  uintptr
	hwndCheckClose   uintptr
	hwndCheckStartup uintptr
	hwndStatus       uintptr
	hwndFooter       uintptr
	hwndHotkey       uintptr
	lastAdded        []string
	lastSelected     string
}

var handles ControlHandles

// CreateModernFont creates Yu Gothic UI font handle.
func CreateModernFont() uintptr {
	fontName, _ := windows.UTF16PtrFromString("Yu Gothic UI")
	hfont, _, _ := procCreateFontW.Call(
		0xFFFFFFF4, // -12 in 32-bit two's complement (point size)
		0, 0, 0,
		400, // FW_NORMAL
		0, 0, 0,
		1, // DEFAULT_CHARSET
		0, // OUT_DEFAULT_PRECIS
		0, // CLIP_DEFAULT_PRECIS
		0, // DEFAULT_QUALITY
		0, // DEFAULT_PITCH | FF_DONTCARE
		uintptr(unsafe.Pointer(fontName)),
	)
	return hfont
}

func createControl(className, title string, style uint32, x, y, w, h int32, parent uintptr, id uint16, hinstance uintptr, hfont uintptr) uintptr {
	classPtr, _ := windows.UTF16PtrFromString(className)
	titlePtr, _ := windows.UTF16PtrFromString(title)

	hwnd, _, _ := procCreateWindow.Call(
		0,
		uintptr(unsafe.Pointer(classPtr)),
		uintptr(unsafe.Pointer(titlePtr)),
		uintptr(WS_CHILD|WS_VISIBLE|style),
		uintptr(x), uintptr(y), uintptr(w), uintptr(h),
		parent,
		uintptr(id),
		hinstance,
		0,
	)

	if hfont != 0 && hwnd != 0 {
		_, _, _ = procSendMessageW.Call(hwnd, WM_SETFONT, hfont, 1)
	}
	return hwnd
}

// CreateControls initializes all Win32 GUI child controls.
func CreateControls(parent uintptr, hinstance uintptr, hfont uintptr, cfg *config.Config) {
	handles.mu.Lock()
	defer handles.mu.Unlock()

	createControl("STATIC", "対象プロセス (Target Process):", 0, 20, 15, 360, 20, parent, 0, hinstance, hfont)

	handles.hwndCombo = createControl("COMBOBOX", "", CBS_DROPDOWNLIST|WS_TABSTOP, 20, 38, 360, 200, parent, ID_COMBO_PROCESS, hinstance, hfont)

	handles.hwndCheckActive = createControl("BUTTON", "最前面のゲーム画面（アクティブ時）のみミュート切り替え", BS_AUTOCHECKBOX|WS_TABSTOP, 20, 72, 360, 20, parent, ID_CHECK_ACTIVE, hinstance, hfont)
	activeCheck := uintptr(BST_UNCHECKED)
	if cfg.ActiveOnly {
		activeCheck = uintptr(BST_CHECKED)
	}
	_, _, _ = procSendMessageW.Call(handles.hwndCheckActive, BM_SETCHECK, activeCheck, 0)

	handles.hwndCheckClose = createControl("BUTTON", "閉じるボタンでトレイへ最小化する (Spotify風)", BS_AUTOCHECKBOX|WS_TABSTOP, 20, 96, 360, 20, parent, ID_CHECK_CLOSE_TO_TRAY, hinstance, hfont)
	closeCheck := uintptr(BST_UNCHECKED)
	if cfg.CloseToTray {
		closeCheck = uintptr(BST_CHECKED)
	}
	_, _, _ = procSendMessageW.Call(handles.hwndCheckClose, BM_SETCHECK, closeCheck, 0)

	handles.hwndCheckStartup = createControl("BUTTON", "Windows 起動時に自動起動 (スタートアップ)", BS_AUTOCHECKBOX|WS_TABSTOP, 20, 120, 360, 20, parent, ID_CHECK_STARTUP, hinstance, hfont)
	startupCheck := uintptr(BST_UNCHECKED)
	if cfg.StartWithWindows {
		startupCheck = uintptr(BST_CHECKED)
	}
	_, _, _ = procSendMessageW.Call(handles.hwndCheckStartup, BM_SETCHECK, startupCheck, 0)

	createControl("STATIC", "トリガーキー (Trigger):", 0, 20, 153, 140, 20, parent, 0, hinstance, hfont)

	handles.hwndHotkey = createControl("BUTTON", "読み込み中...", BS_PUSHBUTTON|WS_TABSTOP, 160, 148, 220, 25, parent, ID_BTN_HOTKEY, hinstance, hfont)

	handles.hwndStatus = createControl("STATIC", "プロセス状態: スキャン中...  |  音量状態: N/A", 0, 20, 185, 360, 20, parent, 0, hinstance, hfont)

	createControl("BUTTON", "手動で消音切り替え", BS_PUSHBUTTON|WS_TABSTOP, 20, 212, 170, 30, parent, ID_BTN_MANUAL, hinstance, hfont)
	createControl("BUTTON", "トレイに常駐", BS_PUSHBUTTON|WS_TABSTOP, 210, 212, 170, 30, parent, ID_BTN_TRAY, hinstance, hfont)

	handles.hwndFooter = createControl("STATIC", "ホットキー: 読み込み中...", 0, 20, 255, 360, 20, parent, 0, hinstance, hfont)
}

// UpdateUI updates labels, combo dropdown list, and buttons.
func UpdateUI(cfg *config.Config, audioStatus string, isRunning bool, procList []string, isRecording bool) {
	handles.mu.Lock()
	defer handles.mu.Unlock()

	// 1. Status label
	if handles.hwndStatus != 0 {
		statusText := "プロセス状態: 未起動 ❌  |  音量状態: N/A"
		if isRunning {
			statusText = fmt.Sprintf("プロセス状態: 起動中  |  音量状態: %s", audioStatus)
		}
		ptr, _ := windows.UTF16PtrFromString(statusText)
		_, _, _ = procSendMessageW.Call(handles.hwndStatus, WM_SETTEXT, 0, uintptr(unsafe.Pointer(ptr)))
	}

	// 2. Dropdown
	if handles.hwndCombo != 0 {
		isDropped, _, _ := procSendMessageW.Call(handles.hwndCombo, CB_GETDROPPEDSTATE, 0, 0)
		if isDropped == 0 {
			target := cfg.TargetProcess

			added := make([]string, 0, len(procList)+1)
			containsTarget := false
			for _, p := range procList {
				if strings.EqualFold(p, target) {
					containsTarget = true
				}
				added = append(added, p)
			}
			if !containsTarget && target != "" {
				added = append([]string{target}, added...)
			}

			listChanged := len(added) != len(handles.lastAdded)
			if !listChanged {
				for i := range added {
					if added[i] != handles.lastAdded[i] {
						listChanged = true
						break
					}
				}
			}

			if listChanged || target != handles.lastSelected {
				handles.lastAdded = added
				handles.lastSelected = target

				_, _, _ = procSendMessageW.Call(handles.hwndCombo, CB_RESETCONTENT, 0, 0)
				for _, item := range added {
					itemPtr, _ := windows.UTF16PtrFromString(item)
					_, _, _ = procSendMessageW.Call(handles.hwndCombo, CB_ADDSTRING, 0, uintptr(unsafe.Pointer(itemPtr)))
				}

				targetPtr, _ := windows.UTF16PtrFromString(target)
				selIdx, _, _ := procSendMessageW.Call(handles.hwndCombo, CB_FINDSTRINGEXACT, ^uintptr(0), uintptr(unsafe.Pointer(targetPtr)))
				if int32(selIdx) >= 0 {
					_, _, _ = procSendMessageW.Call(handles.hwndCombo, CB_SETCURSEL, selIdx, 0)
				}
			}
		}
	}

	// 3. Footer
	if handles.hwndFooter != 0 {
		triggerDesc := ""
		if cfg.TriggerType == "mouse" {
			btnName := "マウスボタン"
			switch cfg.MouseButton {
			case "middle":
				btnName = "ホイールクリック (中ボタン)"
			case "x1":
				btnName = "進むキー (サイド1)"
			case "x2":
				btnName = "戻るキー (サイド2)"
			}
			triggerDesc = fmt.Sprintf("トリガー: %s (消音 ＆ フォーカス外し)", btnName)
		} else {
			triggerDesc = fmt.Sprintf("トリガー: %s (消音 ＆ フォーカス外し)", strings.ToUpper(cfg.KeyboardKey))
		}
		ptr, _ := windows.UTF16PtrFromString(triggerDesc)
		_, _, _ = procSendMessageW.Call(handles.hwndFooter, WM_SETTEXT, 0, uintptr(unsafe.Pointer(ptr)))
	}

	// 4. Hotkey button
	if handles.hwndHotkey != 0 {
		if isRecording {
			ptr, _ := windows.UTF16PtrFromString("キー入力待ち... (Escで戻る)")
			_, _, _ = procSendMessageW.Call(handles.hwndHotkey, WM_SETTEXT, 0, uintptr(unsafe.Pointer(ptr)))
		} else {
			btnDesc := ""
			if cfg.TriggerType == "mouse" {
				btnName := "マウスボタン"
				switch cfg.MouseButton {
				case "middle":
					btnName = "中ボタン (ホイール押下)"
				case "x1":
					btnName = "サイドボタン1 (進む)"
				case "x2":
					btnName = "サイドボタン2 (戻る)"
				}
				btnDesc = fmt.Sprintf("[%s] (クリックで変更)", btnName)
			} else {
				btnDesc = fmt.Sprintf("[%s] (クリックで変更)", strings.ToUpper(cfg.KeyboardKey))
			}
			ptr, _ := windows.UTF16PtrFromString(btnDesc)
			_, _, _ = procSendMessageW.Call(handles.hwndHotkey, WM_SETTEXT, 0, uintptr(unsafe.Pointer(ptr)))
		}
	}
}

// GetSelectedProcess returns currently selected string from combo dropdown.
func GetSelectedProcess() string {
	handles.mu.Lock()
	defer handles.mu.Unlock()

	if handles.hwndCombo == 0 {
		return ""
	}
	idx, _, _ := procSendMessageW.Call(handles.hwndCombo, CB_GETCURSEL, 0, 0)
	if int32(idx) < 0 {
		return ""
	}

	length, _, _ := procSendMessageW.Call(handles.hwndCombo, CB_GETLBTEXTLEN, idx, 0)
	if int32(length) <= 0 {
		return ""
	}

	buf := make([]uint16, length+1)
	_, _, _ = procSendMessageW.Call(handles.hwndCombo, CB_GETLBTEXT, idx, uintptr(unsafe.Pointer(&buf[0])))
	return syscall.UTF16ToString(buf)
}

// GetActiveOnlyChecked returns whether active-only checkbox is checked.
func GetActiveOnlyChecked() bool {
	handles.mu.Lock()
	defer handles.mu.Unlock()

	if handles.hwndCheckActive == 0 {
		return false
	}
	res, _, _ := procSendMessageW.Call(handles.hwndCheckActive, BM_GETCHECK, 0, 0)
	return res == BST_CHECKED
}

// GetCloseToTrayChecked returns whether close-to-tray checkbox is checked.
func GetCloseToTrayChecked() bool {
	handles.mu.Lock()
	defer handles.mu.Unlock()

	if handles.hwndCheckClose == 0 {
		return false
	}
	res, _, _ := procSendMessageW.Call(handles.hwndCheckClose, BM_GETCHECK, 0, 0)
	return res == BST_CHECKED
}

// GetStartupChecked returns whether startup checkbox is checked.
func GetStartupChecked() bool {
	handles.mu.Lock()
	defer handles.mu.Unlock()

	if handles.hwndCheckStartup == 0 {
		return false
	}
	res, _, _ := procSendMessageW.Call(handles.hwndCheckStartup, BM_GETCHECK, 0, 0)
	return res == BST_CHECKED
}

// SetHotkeyButtonText updates the hotkey button text immediately.
func SetHotkeyButtonText(text string) {
	handles.mu.Lock()
	defer handles.mu.Unlock()

	if handles.hwndHotkey != 0 {
		ptr, _ := windows.UTF16PtrFromString(text)
		_, _, _ = procSendMessageW.Call(handles.hwndHotkey, WM_SETTEXT, 0, uintptr(unsafe.Pointer(ptr)))
	}
}
