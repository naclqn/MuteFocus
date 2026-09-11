package config

import (
	"encoding/json"
	"os"
	"path/filepath"
)

// Config holds runtime configuration settings for MuteFocus.
type Config struct {
	TriggerType      string `json:"trigger_type"`      // "mouse" or "keyboard"
	MouseButton      string `json:"mouse_button"`      // "middle", "x1", "x2"
	KeyboardKey      string `json:"keyboard_key"`      // "f8", "m", etc.
	ActiveOnly       bool   `json:"active_only"`
	CloseToTray      bool   `json:"close_to_tray"`
	StartWithWindows bool   `json:"start_with_windows"`
	TargetProcess    string `json:"target_process"`    // e.g. "game.exe"
	UnfocusHotkey    string `json:"unfocus_hotkey"`    // e.g. "ctrl_alt_f"
}

// DefaultConfig returns the default configuration.
func DefaultConfig() Config {
	return Config{
		TriggerType:      "keyboard",
		MouseButton:      "middle",
		KeyboardKey:      "f8",
		ActiveOnly:       false,
		CloseToTray:      true,
		StartWithWindows: false,
		TargetProcess:    "game.exe",
		UnfocusHotkey:    "ctrl_alt_f",
	}
}

// EnsureDefaults populates any empty string fields with defaults.
func (c *Config) EnsureDefaults() bool {
	d := DefaultConfig()
	altered := false
	if c.TriggerType == "" {
		c.TriggerType = d.TriggerType
		altered = true
	}
	if c.MouseButton == "" {
		c.MouseButton = d.MouseButton
		altered = true
	}
	if c.KeyboardKey == "" {
		c.KeyboardKey = d.KeyboardKey
		altered = true
	}
	if c.TargetProcess == "" {
		c.TargetProcess = d.TargetProcess
		altered = true
	}
	if c.UnfocusHotkey == "" {
		c.UnfocusHotkey = d.UnfocusHotkey
		altered = true
	}
	return altered
}

// GetConfigFilePath returns the absolute path to config.json next to the executable.
func GetConfigFilePath() string {
	exePath, err := os.Executable()
	if err != nil {
		return "config.json"
	}
	return filepath.Join(filepath.Dir(exePath), "config.json")
}

// Load loads the configuration from config.json next to the executable.
func Load() Config {
	return LoadFromFile(GetConfigFilePath())
}

// LoadFromFile loads configuration from a specific file path.
func LoadFromFile(path string) Config {
	data, err := os.ReadFile(path)
	if err != nil {
		cfg := DefaultConfig()
		_ = cfg.SaveToFile(path)
		return cfg
	}

	cfg := DefaultConfig()
	if err := json.Unmarshal(data, &cfg); err != nil {
		cfg = DefaultConfig()
		_ = cfg.SaveToFile(path)
		return cfg
	}

	if cfg.EnsureDefaults() {
		_ = cfg.SaveToFile(path)
	}
	return cfg
}

// Save writes the configuration to config.json next to the executable.
func (c *Config) Save() error {
	return c.SaveToFile(GetConfigFilePath())
}

// SaveToFile writes the configuration to a specific path as formatted JSON.
func (c *Config) SaveToFile(path string) error {
	data, err := json.MarshalIndent(c, "", "  ")
	if err != nil {
		return err
	}
	return os.WriteFile(path, data, 0644)
}
