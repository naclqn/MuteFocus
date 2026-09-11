package volume

import (
	"syscall"
	"unsafe"

	"golang.org/x/sys/windows"
)

var (
	modOle32             = windows.NewLazySystemDLL("ole32.dll")
	procCoInitializeEx   = modOle32.NewProc("CoInitializeEx")
	procCoUninitialize   = modOle32.NewProc("CoUninitialize")
	procCoCreateInstance = modOle32.NewProc("CoCreateInstance")
)

const (
	COINIT_APARTMENTTHREADED = 0x2
	CLSCTX_ALL               = 23 // CLSCTX_INPROC_SERVER | CLSCTX_INPROC_HANDLER | CLSCTX_LOCAL_SERVER | CLSCTX_REMOTE_SERVER
	eRender                  = 0
	eConsole                 = 0
)

var (
	CLSID_MMDeviceEnumerator, _ = windows.GUIDFromString("{BCDE0395-E52F-467C-8E3D-C4579291692E}")
	IID_IMMDeviceEnumerator, _  = windows.GUIDFromString("{A95664D2-9614-4F35-A746-DE8DB63617E6}")
	IID_IAudioSessionManager2, _ = windows.GUIDFromString("{77AA99A0-1BD6-484F-8BC7-2C654C9A9B6F}")
	IID_IAudioSessionControl2, _ = windows.GUIDFromString("{bfb7ff88-7239-4fc9-8fa2-07c950be9c6d}")
	IID_ISimpleAudioVolume, _   = windows.GUIDFromString("{87CE5498-68D6-44E5-9215-6DA47EF883D8}")
)

type comObject struct {
	lpVtbl *[100]uintptr
}

func coInitialize() {
	_, _, _ = procCoInitializeEx.Call(0, COINIT_APARTMENTTHREADED)
}

func coUninitialize() {
	_, _, _ = procCoUninitialize.Call()
}

func coCreateInstance(clsid *windows.GUID, iid *windows.GUID) (unsafe.Pointer, error) {
	var pv unsafe.Pointer
	hr, _, _ := procCoCreateInstance.Call(
		uintptr(unsafe.Pointer(clsid)),
		0,
		CLSCTX_ALL,
		uintptr(unsafe.Pointer(iid)),
		uintptr(unsafe.Pointer(&pv)),
	)
	if hr != 0 {
		return nil, windows.Errno(hr)
	}
	return pv, nil
}

func comRelease(this unsafe.Pointer) {
	if this == nil {
		return
	}
	obj := (*comObject)(this)
	_, _, _ = syscall.SyscallN(obj.lpVtbl[2], uintptr(this)) // IUnknown::Release
}

func comQueryInterface(this unsafe.Pointer, iid *windows.GUID) (unsafe.Pointer, error) {
	if this == nil {
		return nil, windows.ERROR_INVALID_HANDLE
	}
	var pv unsafe.Pointer
	obj := (*comObject)(this)
	hr, _, _ := syscall.SyscallN(
		obj.lpVtbl[0], // IUnknown::QueryInterface
		uintptr(this),
		uintptr(unsafe.Pointer(iid)),
		uintptr(unsafe.Pointer(&pv)),
	)
	if hr != 0 {
		return nil, windows.Errno(hr)
	}
	return pv, nil
}

// IMMDeviceEnumerator::GetDefaultAudioEndpoint
func immDeviceEnumerator_GetDefaultAudioEndpoint(this unsafe.Pointer, dataFlow int32, role int32) (unsafe.Pointer, error) {
	var device unsafe.Pointer
	obj := (*comObject)(this)
	hr, _, _ := syscall.SyscallN(
		obj.lpVtbl[4], // GetDefaultAudioEndpoint
		uintptr(this),
		uintptr(dataFlow),
		uintptr(role),
		uintptr(unsafe.Pointer(&device)),
	)
	if hr != 0 {
		return nil, windows.Errno(hr)
	}
	return device, nil
}

// IMMDevice::Activate
func immDevice_Activate(this unsafe.Pointer, iid *windows.GUID, clsCtx uint32) (unsafe.Pointer, error) {
	var pv unsafe.Pointer
	obj := (*comObject)(this)
	hr, _, _ := syscall.SyscallN(
		obj.lpVtbl[3], // Activate
		uintptr(this),
		uintptr(unsafe.Pointer(iid)),
		uintptr(clsCtx),
		0,
		uintptr(unsafe.Pointer(&pv)),
	)
	if hr != 0 {
		return nil, windows.Errno(hr)
	}
	return pv, nil
}

// IAudioSessionManager2::GetSessionEnumerator
func iAudioSessionManager2_GetSessionEnumerator(this unsafe.Pointer) (unsafe.Pointer, error) {
	var sessionEnum unsafe.Pointer
	obj := (*comObject)(this)
	hr, _, _ := syscall.SyscallN(
		obj.lpVtbl[5], // GetSessionEnumerator
		uintptr(this),
		uintptr(unsafe.Pointer(&sessionEnum)),
	)
	if hr != 0 {
		return nil, windows.Errno(hr)
	}
	return sessionEnum, nil
}

// IAudioSessionEnumerator::GetCount
func iAudioSessionEnumerator_GetCount(this unsafe.Pointer) (int32, error) {
	var count int32
	obj := (*comObject)(this)
	hr, _, _ := syscall.SyscallN(
		obj.lpVtbl[3], // GetCount
		uintptr(this),
		uintptr(unsafe.Pointer(&count)),
	)
	if hr != 0 {
		return 0, windows.Errno(hr)
	}
	return count, nil
}

// IAudioSessionEnumerator::GetSession
func iAudioSessionEnumerator_GetSession(this unsafe.Pointer, index int32) (unsafe.Pointer, error) {
	var sessionControl unsafe.Pointer
	obj := (*comObject)(this)
	hr, _, _ := syscall.SyscallN(
		obj.lpVtbl[4], // GetSession
		uintptr(this),
		uintptr(index),
		uintptr(unsafe.Pointer(&sessionControl)),
	)
	if hr != 0 {
		return nil, windows.Errno(hr)
	}
	return sessionControl, nil
}

// IAudioSessionControl2::GetProcessId
func iAudioSessionControl2_GetProcessId(this unsafe.Pointer) (uint32, error) {
	var pid uint32
	obj := (*comObject)(this)
	hr, _, _ := syscall.SyscallN(
		obj.lpVtbl[14], // GetProcessId
		uintptr(this),
		uintptr(unsafe.Pointer(&pid)),
	)
	if hr != 0 {
		return 0, windows.Errno(hr)
	}
	return pid, nil
}

// ISimpleAudioVolume::GetMute
func iSimpleAudioVolume_GetMute(this unsafe.Pointer) (bool, error) {
	var muted int32
	obj := (*comObject)(this)
	hr, _, _ := syscall.SyscallN(
		obj.lpVtbl[6], // GetMute
		uintptr(this),
		uintptr(unsafe.Pointer(&muted)),
	)
	if hr != 0 {
		return false, windows.Errno(hr)
	}
	return muted != 0, nil
}

// ISimpleAudioVolume::SetMute
func iSimpleAudioVolume_SetMute(this unsafe.Pointer, mute bool) error {
	var val int32
	if mute {
		val = 1
	}
	obj := (*comObject)(this)
	hr, _, _ := syscall.SyscallN(
		obj.lpVtbl[5], // SetMute
		uintptr(this),
		uintptr(val),
		0, // pContext = NULL
	)
	if hr != 0 {
		return windows.Errno(hr)
	}
	return nil
}
