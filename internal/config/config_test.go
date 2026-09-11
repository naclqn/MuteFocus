package config

import (
	"os"
	"path/filepath"
	"testing"
)

func TestDefaultConfig(t *testing.T) {
	cfg := DefaultConfig()
	if cfg.TriggerType != "keyboard" {
		t.Errorf("expected TriggerType keyboard, got %s", cfg.TriggerType)
	}
	if cfg.KeyboardKey != "f8" {
		t.Errorf("expected KeyboardKey f8, got %s", cfg.KeyboardKey)
	}
	if cfg.MouseButton != "middle" {
		t.Errorf("expected MouseButton middle, got %s", cfg.MouseButton)
	}
	if !cfg.CloseToTray {
		t.Errorf("expected CloseToTray true, got %v", cfg.CloseToTray)
	}
	if cfg.StartWithWindows {
		t.Errorf("expected StartWithWindows false, got %v", cfg.StartWithWindows)
	}
	if cfg.TargetProcess != "game.exe" {
		t.Errorf("expected TargetProcess game.exe, got %s", cfg.TargetProcess)
	}
	if cfg.UnfocusHotkey != "ctrl_alt_f" {
		t.Errorf("expected UnfocusHotkey ctrl_alt_f, got %s", cfg.UnfocusHotkey)
	}
}

func TestEnsureDefaults(t *testing.T) {
	cfg := Config{}
	altered := cfg.EnsureDefaults()
	if !altered {
		t.Errorf("expected altered to be true")
	}
	if cfg.TriggerType != "keyboard" {
		t.Errorf("expected TriggerType keyboard, got %s", cfg.TriggerType)
	}
	if cfg.TargetProcess != "game.exe" {
		t.Errorf("expected TargetProcess game.exe, got %s", cfg.TargetProcess)
	}

	// If already populated, EnsureDefaults should return false
	if cfg.EnsureDefaults() {
		t.Errorf("expected altered to be false on second run")
	}
}

func TestSaveAndLoadFromFile(t *testing.T) {
	tmpDir := t.TempDir()
	filePath := filepath.Join(tmpDir, "test_config.json")

	cfg := DefaultConfig()
	cfg.KeyboardKey = "f10"
	cfg.StartWithWindows = true
	cfg.TargetProcess = "custom_app.exe"

	if err := cfg.SaveToFile(filePath); err != nil {
		t.Fatalf("failed to save config: %v", err)
	}

	loaded := LoadFromFile(filePath)
	if loaded.KeyboardKey != "f10" {
		t.Errorf("expected KeyboardKey f10, got %s", loaded.KeyboardKey)
	}
	if !loaded.StartWithWindows {
		t.Errorf("expected StartWithWindows true, got %v", loaded.StartWithWindows)
	}
	if loaded.TargetProcess != "custom_app.exe" {
		t.Errorf("expected TargetProcess custom_app.exe, got %s", loaded.TargetProcess)
	}

	// Test corrupted json fallback to default
	if err := os.WriteFile(filePath, []byte("{invalid-json"), 0644); err != nil {
		t.Fatalf("failed to corrupt file: %v", err)
	}
	fallback := LoadFromFile(filePath)
	if fallback.KeyboardKey != "f8" {
		t.Errorf("expected default KeyboardKey f8 on corruption, got %s", fallback.KeyboardKey)
	}
}
