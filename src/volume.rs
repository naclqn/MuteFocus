use windows::core::ComInterface;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED};
use windows::Win32::Media::Audio::{
    IMMDeviceEnumerator, MMDeviceEnumerator, eRender, eConsole, IAudioSessionManager2,
    IAudioSessionControl2, ISimpleAudioVolume, IAudioSessionEnumerator,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::Foundation::HANDLE;

// RAII wrapper to ensure handles are closed when dropped
struct SafeHandle(HANDLE);
impl Drop for SafeHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(self.0);
            }
        }
    }
}

// Helper to convert Windows szExeFile to String
fn parse_exe_name(sz_exe_file: &[u16]) -> String {
    let len = sz_exe_file.iter().position(|&x| x == 0).unwrap_or(sz_exe_file.len());
    String::from_utf16_lossy(&sz_exe_file[..len])
}

// Helper to retrieve the audio session enumerator
fn get_session_enumerator() -> Option<IAudioSessionEnumerator> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None).ok()?;
        manager.GetSessionEnumerator().ok()
    }
}

pub fn get_process_pid(process_name: &str) -> Option<u32> {
    let target = process_name.to_lowercase();
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let _guard = SafeHandle(snapshot);
        
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };

        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let exe_name = parse_exe_name(&entry.szExeFile).to_lowercase();
                if exe_name == target {
                    return Some(entry.th32ProcessID);
                }
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
    }
    None
}

pub fn get_process_name_by_pid(pid: u32) -> Option<String> {
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let _guard = SafeHandle(snapshot);
        
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };

        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                if entry.th32ProcessID == pid {
                    return Some(parse_exe_name(&entry.szExeFile));
                }
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
    }
    None
}

pub fn get_audio_process_list() -> Vec<String> {
    let mut list = Vec::new();
    if let Some(session_enumerator) = get_session_enumerator() {
        unsafe {
            if let Ok(count) = session_enumerator.GetCount() {
                for i in 0..count {
                    if let Ok(session_control) = session_enumerator.GetSession(i) {
                        if let Ok(session_control2) = session_control.cast::<IAudioSessionControl2>() {
                            if let Ok(pid) = session_control2.GetProcessId() {
                                if pid != 0 {
                                    if let Some(name) = get_process_name_by_pid(pid) {
                                        if !name.is_empty() && !list.contains(&name) {
                                            list.push(name);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    list
}

pub fn get_audio_session(process_name: &str) -> Option<ISimpleAudioVolume> {
    let session_enumerator = get_session_enumerator()?;
    let target_pid = get_process_pid(process_name)?;

    unsafe {
        let count = session_enumerator.GetCount().ok()?;
        for i in 0..count {
            if let Ok(session_control) = session_enumerator.GetSession(i) {
                if let Ok(session_control2) = session_control.cast::<IAudioSessionControl2>() {
                    if let Ok(pid) = session_control2.GetProcessId() {
                        if pid == target_pid {
                            if let Ok(simple_volume) = session_control2.cast::<ISimpleAudioVolume>() {
                                return Some(simple_volume);
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

pub fn get_mute_status(process_name: &str) -> Option<bool> {
    let session = get_audio_session(process_name)?;
    unsafe {
        session.GetMute().ok().map(|m| m.as_bool())
    }
}

pub fn toggle_mute(process_name: &str) -> (Option<bool>, bool) {
    if let Some(session) = get_audio_session(process_name) {
        unsafe {
            if let Ok(current_mute) = session.GetMute() {
                let new_mute = !current_mute.as_bool();
                let success = session.SetMute(new_mute, std::ptr::null()).is_ok();
                (Some(new_mute), success)
            } else {
                (None, false)
            }
        }
    } else {
        (None, false)
    }
}


