#[cfg(not(windows))]
fn main() {
    eprintln!("diagnose is Windows-only. Usage: diagnose <process.exe>");
    std::process::exit(2);
}

#[cfg(windows)]
fn main() {
    windows_diag::run();
}

#[cfg(windows)]
mod windows_diag {
    use windows::core::ComInterface;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Media::Audio::{
        eConsole, eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
        ISimpleAudioVolume, MMDeviceEnumerator,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };

    fn get_process_pid(process_name: &str) -> Option<u32> {
        let target = process_name.to_ascii_lowercase();
        unsafe {
            let snapshot = match CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
                Ok(handle) => handle,
                Err(e) => {
                    println!("CreateToolhelp32Snapshot failed: {e:?}");
                    return None;
                }
            };

            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };

            if Process32FirstW(snapshot, &mut entry).is_ok() {
                loop {
                    let len = entry
                        .szExeFile
                        .iter()
                        .position(|&x| x == 0)
                        .unwrap_or(entry.szExeFile.len());
                    let exe_name =
                        String::from_utf16_lossy(&entry.szExeFile[..len]).to_ascii_lowercase();
                    if exe_name == target {
                        let _ = CloseHandle(snapshot);
                        return Some(entry.th32ProcessID);
                    }
                    if Process32NextW(snapshot, &mut entry).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snapshot);
        }
        None
    }

    pub fn run() {
        let target = std::env::args().nth(1).unwrap_or_else(|| {
            eprintln!("usage: diagnose <process.exe>");
            std::process::exit(2);
        });

        unsafe {
            let com_init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            println!("CoInitializeEx result: {com_init:?}");

            let pid = get_process_pid(&target);
            println!("PID for {target}: {pid:?}");

            let enumerator: Result<IMMDeviceEnumerator, _> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL);
            let enumerator = match enumerator {
                Ok(inst) => {
                    println!("IMMDeviceEnumerator created successfully.");
                    inst
                }
                Err(e) => {
                    println!("Failed to create IMMDeviceEnumerator: {e:?}");
                    return;
                }
            };

            let device = match enumerator.GetDefaultAudioEndpoint(eRender, eConsole) {
                Ok(dev) => {
                    println!("Default audio endpoint acquired.");
                    dev
                }
                Err(e) => {
                    println!("Failed to get default audio endpoint: {e:?}");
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
                    println!("Failed to activate IAudioSessionManager2: {e:?}");
                    return;
                }
            };

            let session_enumerator = match manager.GetSessionEnumerator() {
                Ok(enum_) => {
                    println!("Session enumerator obtained.");
                    enum_
                }
                Err(e) => {
                    println!("Failed to get session enumerator: {e:?}");
                    return;
                }
            };

            let count = match session_enumerator.GetCount() {
                Ok(cnt) => {
                    println!("Audio session count: {cnt}");
                    cnt
                }
                Err(e) => {
                    println!("Failed to get session count: {e:?}");
                    return;
                }
            };

            if let Some(target_pid) = pid {
                let mut found = false;
                for i in 0..count {
                    if let Ok(session_control) = session_enumerator.GetSession(i) {
                        if let Ok(session_control2) = session_control.cast::<IAudioSessionControl2>() {
                            if let Ok(spid) = session_control2.GetProcessId() {
                                println!("Session {i}: PID={spid}");
                                if spid == target_pid {
                                    found = true;
                                    println!("Matched audio session for {target}!");
                                    if let Ok(simple_volume) =
                                        session_control2.cast::<ISimpleAudioVolume>()
                                    {
                                        if let Ok(mute) = simple_volume.GetMute() {
                                            println!("Current mute status of session: {mute:?}");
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
                    println!("Audio session for {target} was not found in the sessions list.");
                }
            } else {
                println!("Skipping audio session search because {target} was not detected.");
            }
        }
    }
}
