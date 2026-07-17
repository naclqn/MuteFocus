use windows::core::ComInterface;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED};
use windows::Win32::Media::Audio::{
    IMMDeviceEnumerator, MMDeviceEnumerator, eRender, eConsole, IAudioSessionManager2,
    IAudioSessionControl2, ISimpleAudioVolume,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};

pub fn get_valorant_pid() -> Option<u32> {
    unsafe {
        let snapshot = match CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            Ok(handle) => handle,
            Err(e) => {
                println!("CreateToolhelp32Snapshot failed: {:?}", e);
                return None;
            }
        };
        
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };

        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let len = entry.szExeFile.iter().position(|&x| x == 0).unwrap_or(entry.szExeFile.len());
                let exe_name = String::from_utf16_lossy(&entry.szExeFile[..len]).to_lowercase();
                if exe_name == "valorant-win64-shipping.exe" {
                    let _ = windows::Win32::Foundation::CloseHandle(snapshot);
                    return Some(entry.th32ProcessID);
                }
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = windows::Win32::Foundation::CloseHandle(snapshot);
    }
    None
}

fn main() {
    unsafe {
        let com_init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        println!("CoInitializeEx result: {:?}", com_init);

        let pid = get_valorant_pid();
        println!("Valorant PID found: {:?}", pid);

        let enumerator: Result<IMMDeviceEnumerator, _> = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL);
        let enumerator = match enumerator {
            Ok(inst) => {
                println!("IMMDeviceEnumerator created successfully.");
                inst
            }
            Err(e) => {
                println!("Failed to create IMMDeviceEnumerator: {:?}", e);
                return;
            }
        };

        let device = match enumerator.GetDefaultAudioEndpoint(eRender, eConsole) {
            Ok(dev) => {
                println!("Default audio endpoint acquired.");
                dev
            }
            Err(e) => {
                println!("Failed to get default audio endpoint: {:?}", e);
                return;
            }
        };

        let manager: Result<IAudioSessionManager2, _> = device.Activate(CLSCTX_ALL, None);
        let manager = match manager {
            Ok(mgr) => {
                println!("IAudioSessionManager2 activated successfully.");
                mgr
            }
            Err(e) => {
                println!("Failed to activate IAudioSessionManager2: {:?}", e);
                return;
            }
        };

        let session_enumerator = match manager.GetSessionEnumerator() {
            Ok(enum_) => {
                println!("Session enumerator obtained.");
                enum_
            }
            Err(e) => {
                println!("Failed to get session enumerator: {:?}", e);
                return;
            }
        };

        let count = match session_enumerator.GetCount() {
            Ok(cnt) => {
                println!("Audio session count: {}", cnt);
                cnt
            }
            Err(e) => {
                println!("Failed to get session count: {:?}", e);
                return;
            }
        };

        if let Some(target_pid) = pid {
            let mut found = false;
            for i in 0..count {
                if let Ok(session_control) = session_enumerator.GetSession(i) {
                    if let Ok(session_control2) = session_control.cast::<IAudioSessionControl2>() {
                        if let Ok(spid) = session_control2.GetProcessId() {
                            println!("Session {}: PID={}", i, spid);
                            if spid == target_pid {
                                found = true;
                                println!("Matched Valorant audio session!");
                                if let Ok(simple_volume) = session_control2.cast::<ISimpleAudioVolume>() {
                                    if let Ok(mute) = simple_volume.GetMute() {
                                        println!("Current mute status of session: {:?}", mute);
                                    } else {
                                        println!("Failed to get mute status from simple volume.");
                                    }
                                } else {
                                    println!("Failed to cast session to ISimpleAudioVolume.");
                                }
                            }
                        }
                    }
                }
            }
            if !found {
                println!("Valorant audio session was not found in the sessions list.");
            }
        } else {
            println!("Skipping audio session search because Valorant process was not detected.");
        }
    }
}
