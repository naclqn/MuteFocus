//go:generate go-winres make --in ../../winres/winres.json --out rsrc --arch amd64
package main

import (
	"fmt"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"sync"
	"sync/atomic"
	"syscall"
	"time"
	"unsafe"

	"github.com/naclqn/MuteFocus/internal/config"
	"github.com/naclqn/MuteFocus/internal/gui"
	"github.com/naclqn/MuteFocus/internal/listener"
	"github.com/naclqn/MuteFocus/internal/startup"
	"github.com/naclqn/MuteFocus/internal/tray"
	"github.com/naclqn/MuteFocus/internal/volume"

	"golang.org/x/sys/windows"
)

var (
	modKernel32            = windows.NewLazySystemDLL("kernel32.dll")
	modShell32             = windows.NewLazySystemDLL("shell32.dll")
	modUser32              = windows.NewLazySystemDLL("user32.dll")
	procGetModuleHandleW   = modKernel32.NewProc("GetModuleHandleW")
	procIsUserAnAdmin      = modShell32.NewProc("IsUserAnAdmin")
	procShellExecuteW      = modShell32.NewProc("ShellExecuteW")
	procRegisterClassExW   = modUser32.NewProc("RegisterClassExW")
	procCreateWindowExW    = modUser32.NewProc("CreateWindowExW")
	procAdjustWindowRectEx = modUser32.NewProc("AdjustWindowRectEx")
	procDefWindowProcW     = modUser32.NewProc("DefWindowProcW")
	procDestroyWindow      = modUser32.NewProc("DestroyWindow")
	procPostQuitMessage    = modUser32.NewProc("PostQuitMessage")
	procPostMessageW       = modUser32.NewProc("PostMessageW")
	procShowWindow         = modUser32.NewProc("ShowWindow")
	procSetForeground      = modUser32.NewProc("SetForegroundWindow")
	procLoadCursorW        = modUser32.NewProc("LoadCursorW")
	procLoadIconW          = modUser32.NewProc("LoadIconW")
	procGetMessageW        = modUser32.NewProc("GetMessageW")
	procTranslateMessage   = modUser32.NewProc("TranslateMessage")
	procDispatchMessageW   = modUser32.NewProc("DispatchMessageW")
)

const (
	CS_HREDRAW      = 0x0002
	CS_VREDRAW      = 0x0001
	CW_USEDEFAULT   = 0x80000000
	WS_OVERLAPPED   = 0x00000000
	WS_CAPTION      = 0x00C00000
	WS_SYSMENU      = 0x00080000
	WS_MINIMIZEBOX  = 0x00020000
	COLOR_BTNFACE   = 15
	IDC_ARROW       = 32512
	IDI_APPLICATION = 32512

	SW_HIDE         = 0
	SW_SHOWNORMAL   = 1
	SW_SHOW         = 5

	WM_DESTROY      = 0x0002
	WM_CLOSE        = 0x0010
	WM_COMMAND      = 0x0111
	WM_USER         = 0x0400
	WM_APP_UPDATE   = WM_USER + 10
	CBN_SELCHANGE   = 1
)

type WNDCLASSEXW struct {
	CbSize        uint32
	Style         uint32
	LpfnWndProc   uintptr
	CbClsExtra    int32
	CbWndExtra    int32
	HInstance     uintptr
	HIcon         uintptr
	HCursor       uintptr
	HbrBackground uintptr
	LpszMenuName  *uint16
	LpszClassName *uint16
	HIconSm       uintptr
}

type appState struct {
	mu           sync.Mutex
	cfg          config.Config
	mainHWND     uintptr
	isRunning    bool
	audioStatus  string
	procList     []string
	targetPID    uint32
}

var (
	app           appState
	exitTriggered atomic.Bool
	triggerChan   = make(chan struct{}, 10)
)

func isAdmin() bool {
	r, _, _ := procIsUserAnAdmin.Call()
	return r != 0
}

func elevate() {
	exePath, err := os.Executable()
	if err != nil {
		return
	}
	args := strings.Join(os.Args[1:], " ")

	runasPtr, _ := windows.UTF16PtrFromString("runas")
	exePtr, _ := windows.UTF16PtrFromString(exePath)
	argsPtr, _ := windows.UTF16PtrFromString(args)

	r, _, _ := procShellExecuteW.Call(
		0,
		uintptr(unsafe.Pointer(runasPtr)),
		uintptr(unsafe.Pointer(exePtr)),
		uintptr(unsafe.Pointer(argsPtr)),
		0,
		SW_SHOWNORMAL,
	)

	if r > 32 {
		os.Exit(0)
	} else {
		time.Sleep(3 * time.Second)
		os.Exit(1)
	}
}

func logPanic(info any) {
	exePath, err := os.Executable()
	dir := "."
	if err == nil {
		dir = filepath.Dir(exePath)
	}
	logPath := filepath.Join(dir, "mutefocus_panic.log")
	f, err := os.OpenFile(logPath, os.O_CREATE|os.O_WRONLY|os.O_APPEND, 0644)
	if err == nil {
		defer f.Close()
		_, _ = fmt.Fprintf(f, "%s: Panic occurred: %v\n", time.Now().Format(time.RFC3339), info)
	}
}

func wndProc(hwnd uintptr, msg uint32, wparam uintptr, lparam uintptr) uintptr {
	switch msg {
	case WM_COMMAND:
		id := uint16(wparam & 0xFFFF)
		code := uint16((wparam >> 16) & 0xFFFF)

		switch id {
		case gui.ID_COMBO_PROCESS:
			if code == CBN_SELCHANGE {
				selected := gui.GetSelectedProcess()
				if selected != "" {
					app.mu.Lock()
					app.cfg.TargetProcess = selected
					_ = app.cfg.Save()
					cfgCopy := app.cfg
					app.mu.Unlock()
					listener.UpdateConfig(cfgCopy)
				}
			}
		case gui.ID_CHECK_ACTIVE:
			checked := gui.GetActiveOnlyChecked()
			app.mu.Lock()
			app.cfg.ActiveOnly = checked
			_ = app.cfg.Save()
			cfgCopy := app.cfg
			app.mu.Unlock()
			listener.UpdateConfig(cfgCopy)
		case gui.ID_CHECK_CLOSE_TO_TRAY:
			checked := gui.GetCloseToTrayChecked()
			app.mu.Lock()
			app.cfg.CloseToTray = checked
			_ = app.cfg.Save()
			cfgCopy := app.cfg
			app.mu.Unlock()
			listener.UpdateConfig(cfgCopy)
		case gui.ID_CHECK_STARTUP:
			checked := gui.GetStartupChecked()
			app.mu.Lock()
			app.cfg.StartWithWindows = checked
			_ = app.cfg.Save()
			app.mu.Unlock()
			_ = startup.SetStartup(checked)
		case gui.ID_BTN_MANUAL:
			select {
			case triggerChan <- struct{}{}:
			default:
			}
		case gui.ID_BTN_TRAY:
			_, _, _ = procShowWindow.Call(hwnd, SW_HIDE)
		case gui.ID_BTN_HOTKEY:
			rec := !listener.IsRecordingMode()
			listener.SetRecordingMode(rec)
			if rec {
				gui.SetHotkeyButtonText("キー入力待ち... (Escで戻る)")
			} else {
				_, _, _ = procPostMessageW.Call(hwnd, WM_APP_UPDATE, 0, 0)
			}
		case tray.ID_TRAY_SHOW:
			_, _, _ = procShowWindow.Call(hwnd, SW_SHOW)
			_, _, _ = procSetForeground.Call(hwnd)
		case tray.ID_TRAY_EXIT:
			exitTriggered.Store(true)
			_, _, _ = procPostMessageW.Call(hwnd, WM_CLOSE, 0, 0)
		}
		return 0

	case tray.WM_TRAYICON:
		tray.HandleTrayEvent(
			hwnd,
			lparam,
			func() {
				_, _, _ = procShowWindow.Call(hwnd, SW_SHOW)
				_, _, _ = procSetForeground.Call(hwnd)
			},
			func() {
				exitTriggered.Store(true)
				_, _, _ = procPostMessageW.Call(hwnd, WM_CLOSE, 0, 0)
			},
		)
		return 0

	case WM_APP_UPDATE:
		app.mu.Lock()
		cfg := app.cfg
		status := app.audioStatus
		running := app.isRunning
		procs := app.procList
		app.mu.Unlock()

		gui.UpdateUI(&cfg, status, running, procs, listener.IsRecordingMode())
		return 0

	case WM_CLOSE:
		app.mu.Lock()
		closeToTray := app.cfg.CloseToTray
		app.mu.Unlock()

		if closeToTray && !exitTriggered.Load() {
			_, _, _ = procShowWindow.Call(hwnd, SW_HIDE)
		} else {
			_, _, _ = procDestroyWindow.Call(hwnd)
		}
		return 0

	case WM_DESTROY:
		_, _, _ = procPostQuitMessage.Call(0)
		return 0
	}

	r, _, _ := procDefWindowProcW.Call(hwnd, uintptr(msg), wparam, lparam)
	return r
}

type RECT struct {
	Left, Top, Right, Bottom int32
}

func main() {
	runtime.LockOSThread()
	defer runtime.UnlockOSThread()

	defer func() {
		if r := recover(); r != nil {
			logPanic(r)
		}
	}()

	// 1. Enforce Administrator privileges
	if !isAdmin() {
		elevate()
		return
	}

	// 2. Parse command-line args for tray mode
	startMinimized := false
	for _, arg := range os.Args[1:] {
		a := strings.ToLower(strings.TrimSpace(arg))
		if a == "-tray" || a == "--tray" || a == "-minimized" || a == "--minimized" {
			startMinimized = true
			break
		}
	}

	// 3. Load Config
	cfg := config.Load()

	// Sync startup state if configured
	if cfg.StartWithWindows && !startup.IsStartupEnabled() {
		_ = startup.SetStartup(true)
	}

	// Synchronous initial audio session scan so UI is populated with live apps on launch
	procList := volume.GetAudioProcessList()
	app.procList = procList

	// If target process is default placeholder "game.exe" and actual audio processes are detected:
	if strings.EqualFold(cfg.TargetProcess, "game.exe") && len(procList) > 0 {
		selected := procList[0]
		for _, p := range procList {
			lower := strings.ToLower(p)
			if strings.Contains(lower, "game") || strings.Contains(lower, "valorant") || strings.Contains(lower, "shipping") {
				selected = p
				break
			}
		}
		cfg.TargetProcess = selected
		_ = cfg.Save()
	}

	app.cfg = cfg
	app.audioStatus = "N/A"

	pid, _ := volume.GetProcessPID(cfg.TargetProcess)
	app.targetPID = pid
	listener.UpdateTargetPID(pid)
	if pid != 0 {
		app.isRunning = true
		muted, found := volume.GetMuteStatus(cfg.TargetProcess)
		if found {
			if muted {
				app.audioStatus = "Active 🔇 (Muted)"
			} else {
				app.audioStatus = "Active 🔊 (Playing)"
			}
		}
	}

	// 4. Initialize Win32 Window Class
	hinstance, _, _ := procGetModuleHandleW.Call(0)
	className, _ := windows.UTF16PtrFromString("MuteFocusMainWindow")
	windowTitle, _ := windows.UTF16PtrFromString("MuteFocus Controller")
	cursor, _, _ := procLoadCursorW.Call(0, IDC_ARROW)
	icon, _, _ := procLoadIconW.Call(0, IDI_APPLICATION)

	wndClass := WNDCLASSEXW{
		Style:         CS_HREDRAW | CS_VREDRAW,
		LpfnWndProc:   syscall.NewCallback(wndProc),
		HInstance:     uintptr(hinstance),
		HIcon:         icon,
		HCursor:       cursor,
		HbrBackground: uintptr(COLOR_BTNFACE + 1),
		LpszClassName: className,
	}
	wndClass.CbSize = uint32(unsafe.Sizeof(wndClass))

	_, _, _ = procRegisterClassExW.Call(uintptr(unsafe.Pointer(&wndClass)))

	// Calculate window size so client area is spacious and no controls are clipped
	style := uint32(WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX)
	rc := RECT{Left: 0, Top: 0, Right: 420, Bottom: 315}
	_, _, _ = procAdjustWindowRectEx.Call(uintptr(unsafe.Pointer(&rc)), uintptr(style), 0, 0)
	winWidth := rc.Right - rc.Left
	winHeight := rc.Bottom - rc.Top

	hwnd, _, _ := procCreateWindowExW.Call(
		0,
		uintptr(unsafe.Pointer(className)),
		uintptr(unsafe.Pointer(windowTitle)),
		uintptr(style),
		CW_USEDEFAULT, CW_USEDEFAULT,
		uintptr(winWidth), uintptr(winHeight),
		0, 0,
		uintptr(hinstance),
		0,
	)

	if hwnd == 0 {
		return
	}

	app.mu.Lock()
	app.mainHWND = hwnd
	app.mu.Unlock()

	// 5. Create Child Controls
	hfont := gui.CreateModernFont()
	gui.CreateControls(hwnd, uintptr(hinstance), hfont, &cfg)

	// 6. Setup System Tray Icon
	_ = tray.SetupTrayIcon(hwnd)

	// Show window if not started minimized
	if !startMinimized {
		_, _, _ = procShowWindow.Call(hwnd, SW_SHOW)
		_, _, _ = procSetForeground.Call(hwnd)
	}

	// 7. Start Hotkey/Mouse Low-Level Hook Listener
	listener.Start(cfg, func() {
		select {
		case triggerChan <- struct{}{}:
		default:
		}
	}, func(newCfg config.Config) {
		app.mu.Lock()
		app.cfg = newCfg
		app.mu.Unlock()
		_, _, _ = procPostMessageW.Call(hwnd, WM_APP_UPDATE, 0, 0)
	})

	// 8. Start Background Worker for Volume Mute & Focus Switching
	go func() {
		for range triggerChan {
			app.mu.Lock()
			targetProc := app.cfg.TargetProcess
			targetPID := app.targetPID
			app.mu.Unlock()

			newMute, success := volume.ToggleMute(targetProc)
			if success {
				if newMute {
					listener.UnfocusGame()
				} else {
					listener.RefocusGame(targetPID)
				}
			}

			_, _, _ = procPostMessageW.Call(hwnd, WM_APP_UPDATE, 0, 0)
		}
	}()

	// 9. Start Background Poller (1.5s interval)
	go func() {
		for {
			if exitTriggered.Load() {
				break
			}

			app.mu.Lock()
			targetProc := app.cfg.TargetProcess
			app.mu.Unlock()

			pid, _ := volume.GetProcessPID(targetProc)
			listener.UpdateTargetPID(pid)

			isRunning := pid != 0
			audioStatus := "N/A"

			if isRunning {
				muted, found := volume.GetMuteStatus(targetProc)
				if found {
					if muted {
						audioStatus = "Active 🔇 (Muted)"
					} else {
						audioStatus = "Active 🔊 (Playing)"
					}
				} else {
					audioStatus = "Inactive 🔇"
				}
			}

			procList := volume.GetAudioProcessList()

			app.mu.Lock()
			app.isRunning = isRunning
			app.audioStatus = audioStatus
			app.procList = procList
			app.targetPID = pid
			app.mu.Unlock()

			_, _, _ = procPostMessageW.Call(hwnd, WM_APP_UPDATE, 0, 0)

			time.Sleep(1500 * time.Millisecond)
		}
	}()

	// Initial UI update
	_, _, _ = procPostMessageW.Call(hwnd, WM_APP_UPDATE, 0, 0)

	// 10. Win32 Message Loop
	var msg listener.MSG
	for {
		r, _, _ := procGetMessageW.Call(uintptr(unsafe.Pointer(&msg)), 0, 0, 0)
		if int32(r) <= 0 {
			break
		}
		_, _, _ = procTranslateMessage.Call(uintptr(unsafe.Pointer(&msg)))
		_, _, _ = procDispatchMessageW.Call(uintptr(unsafe.Pointer(&msg)))
	}

	// 11. Cleanup
	tray.CleanupTrayIcon()
	listener.Stop()
}
