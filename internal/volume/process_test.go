package volume

import (
	"os"
	"strings"
	"testing"
)

func TestGetProcessNameByPID(t *testing.T) {
	currentPID := uint32(os.Getpid())
	name, err := GetProcessNameByPID(currentPID)
	if err != nil {
		t.Fatalf("failed to get process name by pid %d: %v", currentPID, err)
	}
	if name == "" {
		t.Errorf("expected non-empty process name")
	}

	// Also verify GetProcessPID works for this name
	pid, err := GetProcessPID(name)
	if err != nil {
		t.Fatalf("failed to get pid for %s: %v", name, err)
	}
	if pid == 0 {
		t.Errorf("expected valid pid, got 0")
	}

	// Verify case-insensitivity
	pidUpper, err := GetProcessPID(strings.ToUpper(name))
	if err != nil || pidUpper == 0 {
		t.Errorf("expected case-insensitive lookup to succeed")
	}
}

func TestGetAudioProcessList(t *testing.T) {
	list := GetAudioProcessList()
	t.Logf("GetAudioProcessList found %d processes: %v", len(list), list)
	// Must not crash or error out
}
