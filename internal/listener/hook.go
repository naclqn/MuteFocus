package listener

import (
	"fmt"
	"runtime"
	"strings"
	"sync"
	"sync/atomic"
	"syscall"
	"unsafe"

	"github.com/naclqn/MuteFocus/internal/config"

	"golang.org/x/sys/windows"
)

type KBDLLHOOKSTRUCT struct {
	VkCode      uint32
	ScanCode    uint32
	Flags       uint32
	Time        uint32
	DwExtraInfo uintptr
}

type POINT struct {
	X int32
	Y int32
}

type MSLLHOOKSTRUCT struct {
	Pt          POINT
	MouseData   uint32
	Flags       uint32
	Time        uint32
	DwExtraInfo uintptr
}

type state struct {
	mu             sync.Mutex
	cfg            config.Config
	callback       func()
	onConfigChange func(config.Config)
	kbHook         uintptr
	msHook         uintptr
	hookThreadID   uint32
	targetPID      uint32
}

type MSG struct {
	Hwnd    uintptr
	Message uint32
	WParam  uintptr
	LParam  uintptr
	Time    uint32
	Pt      POINT
}

var (
	modKernel32           = windows.NewLazySystemDLL("kernel32.dll")
	procGetModuleHandleW  = modKernel32.NewProc("GetModuleHandleW")
	procGetMessageW       = modUser32.NewProc("GetMessageW")
	procTranslateMessage  = modUser32.NewProc("TranslateMessage")
	procDispatchMessageW  = modUser32.NewProc("DispatchMessageW")
	globalState           state
	recordingModeFlag     atomic.Bool
)

// SetRecordingMode toggles the hotkey capture recording mode.
func SetRecordingMode(enabled bool) {
	recordingModeFlag.Store(enabled)
}

// IsRecordingMode returns whether the listener is in key recording mode.
func IsRecordingMode() bool {
	return recordingModeFlag.Load()
}

// UpdateConfig updates the active configuration safely.
func UpdateConfig(cfg config.Config) {
	globalState.mu.Lock()
	defer globalState.mu.Unlock()
	globalState.cfg = cfg
}

// UpdateTargetPID updates the currently tracked process PID.
func UpdateTargetPID(pid uint32) {
	globalState.mu.Lock()
	defer globalState.mu.Unlock()
	globalState.targetPID = pid
}

func parseKeyStr(keyStr string) uint32 {
	k := strings.ToLower(strings.TrimSpace(keyStr))
	switch k {
	case "f1":
		return 0x70
	case "f2":
		return 0x71
	case "f3":
		return 0x72
	case "f4":
		return 0x73
	case "f5":
		return 0x74
	case "f6":
		return 0x75
	case "f7":
		return 0x76
	case "f8":
		return 0x77
	case "f9":
		return 0x78
	case "f10":
		return 0x79
	case "f11":
		return 0x7A
	case "f12":
		return 0x7B
	case "space":
		return 0x20
	case "enter":
		return 0x0D
	default:
		if len(k) == 1 {
			c := k[0]
			if c >= 'a' && c <= 'z' {
				return uint32(c - 'a' + 0x41)
			}
			if c >= '0' && c <= '9' {
				return uint32(c)
			}
		}
		return 0
	}
}

func vkToKeyStr(vk uint32) string {
	switch {
	case vk >= 0x70 && vk <= 0x7B:
		return fmt.Sprintf("f%d", vk-0x6F)
	case vk >= 0x41 && vk <= 0x5A:
		return string(rune(vk - 0x41 + 'a'))
	case vk == 0x20:
		return "space"
	case vk == 0x0D:
		return "enter"
	default:
		return ""
	}
}

func checkTriggerKeyboard(vkCode uint32) bool {
	globalState.mu.Lock()
	cfg := globalState.cfg
	targetPID := globalState.targetPID
	globalState.mu.Unlock()

	if cfg.TriggerType != "keyboard" {
		return false
	}
	targetKey := parseKeyStr(cfg.KeyboardKey)
	if vkCode != targetKey {
		return false
	}
	if cfg.ActiveOnly {
		return IsTargetForeground(targetPID)
	}
	return true
}

func checkTriggerMouse(wparam uintptr, mouseStruct *MSLLHOOKSTRUCT) bool {
	globalState.mu.Lock()
	cfg := globalState.cfg
	targetPID := globalState.targetPID
	globalState.mu.Unlock()

	if cfg.TriggerType != "mouse" {
		return false
	}

	btn := cfg.MouseButton
	switch uint32(wparam) {
	case WM_MBUTTONDOWN:
		if btn != "middle" {
			return false
		}
	case WM_XBUTTONDOWN:
		xbutton := uint16(mouseStruct.MouseData >> 16)
		if xbutton == 1 && btn != "x1" {
			return false
		}
		if xbutton == 2 && btn != "x2" {
			return false
		}
	default:
		return false
	}

	if cfg.ActiveOnly {
		return IsTargetForeground(targetPID)
	}
	return true
}

func checkUnfocusHotkey(vkCode uint32) bool {
	globalState.mu.Lock()
	hotkey := strings.ToLower(globalState.cfg.UnfocusHotkey)
	globalState.mu.Unlock()

	if hotkey == "ctrl_alt_f" && vkCode == 0x46 { // 'F'
		ctrlDown, _, _ := procGetKeyState.Call(VK_CONTROL)
		altDown, _, _ := procGetKeyState.Call(VK_MENU)
		return int16(ctrlDown) < 0 && int16(altDown) < 0
	}
	return false
}

func saveTriggerConfig(triggerType, value string) {
	recordingModeFlag.Store(false)

	globalState.mu.Lock()
	globalState.cfg.TriggerType = triggerType
	if triggerType == "keyboard" {
		globalState.cfg.KeyboardKey = value
	} else {
		globalState.cfg.MouseButton = value
	}
	_ = globalState.cfg.Save()
	updatedCfg := globalState.cfg
	cb := globalState.onConfigChange
	globalState.mu.Unlock()

	if cb != nil {
		cb(updatedCfg)
	}
}

func cancelRecording() {
	recordingModeFlag.Store(false)

	globalState.mu.Lock()
	updatedCfg := globalState.cfg
	cb := globalState.onConfigChange
	globalState.mu.Unlock()

	if cb != nil {
		cb(updatedCfg)
	}
}

func keyboardHookProc(code int32, wparam uintptr, lparam uintptr) uintptr {
	if code >= 0 {
		msg := uint32(wparam)
		if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
			hookStruct := (*KBDLLHOOKSTRUCT)(*(*unsafe.Pointer)(unsafe.Pointer(&lparam)))

			if recordingModeFlag.Load() {
				vk := hookStruct.VkCode
				if vk == 0x1B { // Esc key: Cancel
					cancelRecording()
				} else if keyStr := vkToKeyStr(vk); keyStr != "" {
					saveTriggerConfig("keyboard", keyStr)
				}
				return 1 // suppress
			}

			if checkUnfocusHotkey(hookStruct.VkCode) {
				UnfocusGame()
			} else if checkTriggerKeyboard(hookStruct.VkCode) {
				globalState.mu.Lock()
				cb := globalState.callback
				globalState.mu.Unlock()
				if cb != nil {
					cb()
				}
			}
		}
	}
	r, _, _ := procCallNextHookEx.Call(0, uintptr(code), wparam, lparam)
	return r
}

func mouseHookProc(code int32, wparam uintptr, lparam uintptr) uintptr {
	if code >= 0 {
		msg := uint32(wparam)

		if recordingModeFlag.Load() {
			hookStruct := (*MSLLHOOKSTRUCT)(*(*unsafe.Pointer)(unsafe.Pointer(&lparam)))
			if msg == WM_MBUTTONDOWN {
				saveTriggerConfig("mouse", "middle")
				return 1
			} else if msg == WM_XBUTTONDOWN {
				xbutton := uint16(hookStruct.MouseData >> 16)
				btnStr := "x1"
				if xbutton == 2 {
					btnStr = "x2"
				}
				saveTriggerConfig("mouse", btnStr)
				return 1
			} else if msg == WM_LBUTTONDOWN {
				cancelRecording()
			}
		} else {
			if msg == WM_MBUTTONDOWN || msg == WM_XBUTTONDOWN {
				hookStruct := (*MSLLHOOKSTRUCT)(*(*unsafe.Pointer)(unsafe.Pointer(&lparam)))
				if checkTriggerMouse(wparam, hookStruct) {
					globalState.mu.Lock()
					cb := globalState.callback
					globalState.mu.Unlock()
					if cb != nil {
						cb()
					}
				}
			}
		}
	}
	r, _, _ := procCallNextHookEx.Call(0, uintptr(code), wparam, lparam)
	return r
}

// Start registers the low-level hooks and runs a dedicated Windows message loop.
func Start(cfg config.Config, onTrigger func(), onConfigChange func(config.Config)) {
	globalState.mu.Lock()
	globalState.cfg = cfg
	globalState.callback = onTrigger
	globalState.onConfigChange = onConfigChange
	globalState.mu.Unlock()

	ready := make(chan struct{})

	go func() {
		runtime.LockOSThread()
		defer runtime.UnlockOSThread()

		hinstance, _, _ := procGetModuleHandleW.Call(0)

		kbCb := syscall.NewCallback(keyboardHookProc)
		msCb := syscall.NewCallback(mouseHookProc)

		kbHook, _, _ := procSetWindowsHookExW.Call(
			WH_KEYBOARD_LL,
			kbCb,
			uintptr(hinstance),
			0,
		)
		msHook, _, _ := procSetWindowsHookExW.Call(
			WH_MOUSE_LL,
			msCb,
			uintptr(hinstance),
			0,
		)

		threadID := windows.GetCurrentThreadId()

		globalState.mu.Lock()
		globalState.kbHook = kbHook
		globalState.msHook = msHook
		globalState.hookThreadID = threadID
		globalState.mu.Unlock()

		close(ready)

		var msg MSG
		for {
			r, _, _ := procGetMessageW.Call(uintptr(unsafe.Pointer(&msg)), 0, 0, 0)
			if int32(r) <= 0 {
				break
			}
			_, _, _ = procTranslateMessage.Call(uintptr(unsafe.Pointer(&msg)))
			_, _, _ = procDispatchMessageW.Call(uintptr(unsafe.Pointer(&msg)))
		}

		if kbHook != 0 {
			_, _, _ = procUnhookWindowsHookEx.Call(kbHook)
		}
		if msHook != 0 {
			_, _, _ = procUnhookWindowsHookEx.Call(msHook)
		}
	}()

	<-ready
}

// Stop cleanly unhooks and shuts down the hook thread.
func Stop() {
	globalState.mu.Lock()
	threadID := globalState.hookThreadID
	globalState.hookThreadID = 0
	globalState.mu.Unlock()

	if threadID != 0 {
		_, _, _ = procPostThreadMessageW.Call(uintptr(threadID), WM_QUIT, 0, 0)
	}
}
