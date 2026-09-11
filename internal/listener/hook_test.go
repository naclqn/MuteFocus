package listener

import (
	"testing"
)

func TestParseKeyStrAndVkToKeyStr(t *testing.T) {
	tests := []struct {
		input    string
		expected uint32
	}{
		{"f1", 0x70},
		{"f8", 0x77},
		{"f12", 0x7B},
		{"a", 0x41},
		{"z", 0x5A},
		{"space", 0x20},
		{"enter", 0x0D},
	}

	for _, tc := range tests {
		vk := parseKeyStr(tc.input)
		if vk != tc.expected {
			t.Errorf("parseKeyStr(%s) = 0x%X; expected 0x%X", tc.input, vk, tc.expected)
		}
		back := vkToKeyStr(vk)
		if back != tc.input {
			t.Errorf("vkToKeyStr(0x%X) = %s; expected %s", vk, back, tc.input)
		}
	}
}
