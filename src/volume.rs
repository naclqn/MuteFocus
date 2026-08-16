use std::collections::HashMap;
use windows::core::ComInterface;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioSessionControl2, IAudioSessionEnumerator, IAudioSessionManager2,
    IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MuteError {
    NoTarget,
    ProcessNotFound,
    SessionNotFound,
    ComFailed,
}

impl MuteError {
    pub fn message(self) -> &'static str {
        match self {
            Self::NoTarget => "対象プロセスが未選択です",
            Self::ProcessNotFound => "対象プロセスが起動していません",
            Self::SessionNotFound => "オーディオセッションが見つかりません",
            Self::ComFailed => "オーディオ制御に失敗しました",
        }
    }
}

fn parse_exe_name(sz_exe_file: &[u16]) -> String {
    let len = sz_exe_file.iter().position(|&x| x == 0).unwrap_or(sz_exe_file.len());
    String::from_utf16_lossy(&sz_exe_file[..len])
}

fn for_each_process<F>(mut visit: F) -> bool
where
    F: FnMut(u32, &str),
{
    unsafe {
        let snapshot = match CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            Ok(handle) => handle,
            Err(_) => return false,
        };
        let _guard = SafeHandle(snapshot);

        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };

        if Process32FirstW(snapshot, &mut entry).is_err() {
            return false;
        }
        loop {
            let name = parse_exe_name(&entry.szExeFile);
            visit(entry.th32ProcessID, &name);
            if Process32NextW(snapshot, &mut entry).is_err() {
                break;
            }
        }
    }
    true
}

fn process_names_by_pid() -> HashMap<u32, String> {
    let mut map = HashMap::new();
    let _ = for_each_process(|pid, name| {
        if !name.is_empty() {
            map.insert(pid, name.to_string());
        }
    });
    map
}

pub fn get_process_pids(process_name: &str) -> Vec<u32> {
    if process_name.is_empty() {
        return Vec::new();
    }
    let target = process_name.to_ascii_lowercase();
    let mut pids = Vec::new();
    let _ = for_each_process(|pid, name| {
        if name.to_ascii_lowercase() == target {
            pids.push(pid);
        }
    });
    pids
}

pub fn get_process_pid(process_name: &str) -> Option<u32> {
    get_process_pids(process_name).into_iter().next()
}

fn get_session_enumerator() -> Option<IAudioSessionEnumerator> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None).ok()?;
        manager.GetSessionEnumerator().ok()
    }
}

fn collect_sessions_for_pids(pids: &[u32]) -> Result<Vec<ISimpleAudioVolume>, MuteError> {
    let session_enumerator = get_session_enumerator().ok_or(MuteError::ComFailed)?;
    let mut volumes = Vec::new();
    unsafe {
        let count = session_enumerator.GetCount().map_err(|_| MuteError::ComFailed)?;
        for i in 0..count {
            let Ok(session_control) = session_enumerator.GetSession(i) else {
                continue;
            };
            let Ok(session_control2) = session_control.cast::<IAudioSessionControl2>() else {
                continue;
            };
            let Ok(pid) = session_control2.GetProcessId() else {
                continue;
            };
            if pids.contains(&pid) {
                if let Ok(simple_volume) = session_control2.cast::<ISimpleAudioVolume>() {
                    volumes.push(simple_volume);
                }
            }
        }
    }
    Ok(volumes)
}

pub fn get_audio_process_list() -> Vec<String> {
    let names = process_names_by_pid();
    let mut list = Vec::new();
    if let Some(session_enumerator) = get_session_enumerator() {
        unsafe {
            if let Ok(count) = session_enumerator.GetCount() {
                for i in 0..count {
                    if let Ok(session_control) = session_enumerator.GetSession(i) {
                        if let Ok(session_control2) = session_control.cast::<IAudioSessionControl2>() {
                            if let Ok(pid) = session_control2.GetProcessId() {
                                if pid != 0 {
                                    if let Some(name) = names.get(&pid) {
                                        if !name.is_empty() && !list.contains(name) {
                                            list.push(name.clone());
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
    list.sort();
    list
}

pub fn get_mute_status(process_name: &str) -> Option<bool> {
    if process_name.is_empty() {
        return None;
    }
    let pids = get_process_pids(process_name);
    if pids.is_empty() {
        return None;
    }
    let volumes = collect_sessions_for_pids(&pids).ok()?;
    if volumes.is_empty() {
        return None;
    }
    let mut all_muted = true;
    unsafe {
        for volume in volumes {
            match volume.GetMute() {
                Ok(muted) if !muted.as_bool() => all_muted = false,
                Ok(_) => {}
                Err(_) => return None,
            }
        }
    }
    Some(all_muted)
}

/// 一致した全セッションを同じ mute 状態にする。
/// 1つでもミュートでなければ全体をミュートし、すべてミュートなら解除する。
pub fn toggle_mute(process_name: &str) -> Result<bool, MuteError> {
    if process_name.is_empty() {
        return Err(MuteError::NoTarget);
    }
    let pids = get_process_pids(process_name);
    if pids.is_empty() {
        return Err(MuteError::ProcessNotFound);
    }
    let volumes = collect_sessions_for_pids(&pids)?;
    if volumes.is_empty() {
        return Err(MuteError::SessionNotFound);
    }

    unsafe {
        let mut any_unmuted = false;
        for volume in &volumes {
            match volume.GetMute() {
                Ok(muted) if !muted.as_bool() => any_unmuted = true,
                Ok(_) => {}
                Err(_) => return Err(MuteError::ComFailed),
            }
        }
        let new_mute = any_unmuted;
        let mut any_ok = false;
        for volume in volumes {
            if volume.SetMute(new_mute, std::ptr::null()).is_ok() {
                any_ok = true;
            }
        }
        if any_ok {
            Ok(new_mute)
        } else {
            Err(MuteError::ComFailed)
        }
    }
}
