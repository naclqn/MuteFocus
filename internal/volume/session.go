package volume

import (
	"fmt"
	"runtime"
	"strings"
	"unsafe"
)

// getSessionEnumerator initializes COM and returns IAudioSessionEnumerator along with a cleanup func.
func getSessionEnumerator() (unsafe.Pointer, func(), error) {
	// Lock OS thread for COM apartment
	runtime.LockOSThread()
	coInitialize()

	cleanupAll := func(ptrs ...unsafe.Pointer) {
		for _, p := range ptrs {
			if p != nil {
				comRelease(p)
			}
		}
		coUninitialize()
		runtime.UnlockOSThread()
	}

	enumerator, err := coCreateInstance(&CLSID_MMDeviceEnumerator, &IID_IMMDeviceEnumerator)
	if err != nil {
		cleanupAll()
		return nil, nil, fmt.Errorf("coCreateInstance failed: %w", err)
	}

	device, err := immDeviceEnumerator_GetDefaultAudioEndpoint(enumerator, eRender, eConsole)
	if err != nil {
		cleanupAll(enumerator)
		return nil, nil, fmt.Errorf("GetDefaultAudioEndpoint failed: %w", err)
	}

	manager, err := immDevice_Activate(device, &IID_IAudioSessionManager2, CLSCTX_ALL)
	if err != nil {
		cleanupAll(enumerator, device)
		return nil, nil, fmt.Errorf("Activate IAudioSessionManager2 failed: %w", err)
	}

	sessionEnum, err := iAudioSessionManager2_GetSessionEnumerator(manager)
	if err != nil {
		cleanupAll(enumerator, device, manager)
		return nil, nil, fmt.Errorf("GetSessionEnumerator failed: %w", err)
	}

	cleanup := func() {
		cleanupAll(sessionEnum, manager, device, enumerator)
	}

	return sessionEnum, cleanup, nil
}

// GetAudioProcessList retrieves a list of unique process names currently having an audio session.
func GetAudioProcessList() []string {
	sessionEnum, cleanup, err := getSessionEnumerator()
	if err != nil {
		return nil
	}
	defer cleanup()

	count, err := iAudioSessionEnumerator_GetCount(sessionEnum)
	if err != nil {
		return nil
	}

	var names []string
	seen := make(map[string]bool)

	for i := int32(0); i < count; i++ {
		sessionControl, err := iAudioSessionEnumerator_GetSession(sessionEnum, i)
		if err != nil {
			continue
		}

		sessionControl2, err := comQueryInterface(sessionControl, &IID_IAudioSessionControl2)
		comRelease(sessionControl)
		if err != nil {
			continue
		}

		pid, err := iAudioSessionControl2_GetProcessId(sessionControl2)
		comRelease(sessionControl2)
		if err != nil || pid == 0 {
			continue
		}

		name, err := GetProcessNameByPID(pid)
		if err == nil && name != "" && !seen[name] {
			seen[name] = true
			names = append(names, name)
		}
	}

	return names
}

// getAudioVolumeForProcess finds the ISimpleAudioVolume for a given process name.
func getAudioVolumeForProcess(processName string) (unsafe.Pointer, func(), error) {
	sessionEnum, cleanupEnum, err := getSessionEnumerator()
	if err != nil {
		return nil, nil, err
	}

	count, err := iAudioSessionEnumerator_GetCount(sessionEnum)
	if err != nil {
		cleanupEnum()
		return nil, nil, err
	}

	for i := int32(0); i < count; i++ {
		sessionControl, err := iAudioSessionEnumerator_GetSession(sessionEnum, i)
		if err != nil {
			continue
		}

		sessionControl2, err := comQueryInterface(sessionControl, &IID_IAudioSessionControl2)
		comRelease(sessionControl)
		if err != nil {
			continue
		}

		pid, err := iAudioSessionControl2_GetProcessId(sessionControl2)
		if err == nil && pid != 0 {
			name, err := GetProcessNameByPID(pid)
			if err == nil && strings.EqualFold(name, processName) {
				simpleVolume, err := comQueryInterface(sessionControl2, &IID_ISimpleAudioVolume)
				comRelease(sessionControl2)
				if err == nil {
					cleanup := func() {
						comRelease(simpleVolume)
						cleanupEnum()
					}
					return simpleVolume, cleanup, nil
				}
			}
		}
		comRelease(sessionControl2)
	}

	cleanupEnum()
	return nil, nil, fmt.Errorf("audio session for process %s not found", processName)
}

// GetMuteStatus returns the current mute status of the given process.
func GetMuteStatus(processName string) (muted bool, isRunning bool) {
	simpleVolume, cleanup, err := getAudioVolumeForProcess(processName)
	if err != nil || simpleVolume == nil {
		return false, false
	}
	defer cleanup()

	muted, err = iSimpleAudioVolume_GetMute(simpleVolume)
	if err != nil {
		return false, false
	}
	return muted, true
}

// ToggleMute toggles the mute state of the target process and returns the new state and success status.
func ToggleMute(processName string) (newMute bool, success bool) {
	simpleVolume, cleanup, err := getAudioVolumeForProcess(processName)
	if err != nil || simpleVolume == nil {
		return false, false
	}
	defer cleanup()

	currentMute, err := iSimpleAudioVolume_GetMute(simpleVolume)
	if err != nil {
		return false, false
	}

	targetMute := !currentMute
	if err := iSimpleAudioVolume_SetMute(simpleVolume, targetMute); err != nil {
		return false, false
	}

	return targetMute, true
}
