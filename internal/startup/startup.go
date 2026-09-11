package startup

import (
	"fmt"
	"os"
	"os/exec"
	"syscall"
)

const taskName = "MuteFocus"

// SetStartup registers or unregisters MuteFocus with Windows Task Scheduler
// using highest privileges (/rl highest) so it starts automatically on logon
// without triggering a UAC prompt.
func SetStartup(enabled bool) error {
	if enabled {
		exePath, err := os.Executable()
		if err != nil {
			return fmt.Errorf("failed to get executable path: %w", err)
		}
		// Run with -tray flag so it starts minimized to system tray
		targetRun := fmt.Sprintf("\"%s\" -tray", exePath)
		cmd := exec.Command("schtasks.exe", "/create", "/tn", taskName, "/tr", targetRun, "/sc", "onlogon", "/rl", "highest", "/f")
		cmd.SysProcAttr = &syscall.SysProcAttr{HideWindow: true}
		output, err := cmd.CombinedOutput()
		if err != nil {
			return fmt.Errorf("failed to create scheduled task: %s: %w", string(output), err)
		}
		return nil
	}

	cmd := exec.Command("schtasks.exe", "/delete", "/tn", taskName, "/f")
	cmd.SysProcAttr = &syscall.SysProcAttr{HideWindow: true}
	_ = cmd.Run() // ignore error if task does not exist
	return nil
}

// IsStartupEnabled checks whether the MuteFocus task is registered in Task Scheduler.
func IsStartupEnabled() bool {
	cmd := exec.Command("schtasks.exe", "/query", "/tn", taskName)
	cmd.SysProcAttr = &syscall.SysProcAttr{HideWindow: true}
	return cmd.Run() == nil
}
