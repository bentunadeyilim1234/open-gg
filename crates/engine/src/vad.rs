//! The Sonar virtual audio driver (VAD) without GG: install it from GG's folder or from a local copy the
//! user kept before uninstalling GG. Only the device driver is installed, never Sonar's APO extension
//! (that is what routes audio behind our back, see docs/re-notes.md).
use std::path::{Path, PathBuf};

const INF: &str = "SteelSeries-Sonar-VAD.inf";
const FILES: [&str; 3] = [INF, "SteelSeries-Sonar-VAD.cat", "SteelSeries-Sonar-VAD.sys"];
const HWID: &str = r"ROOT\VEN_SSGG&DEV_0001";

pub fn gg_dir() -> Option<PathBuf> {
    let pf = std::env::var_os("ProgramFiles")?;
    let d = PathBuf::from(pf).join(r"SteelSeries\GG\apps\sonar\driver\vad");
    FILES.iter().all(|f| d.join(f).is_file()).then_some(d)
}

pub fn local_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_else(|| ".".into())).join(r"OpenGG\vad")
}
pub fn has_local_copy() -> bool { FILES.iter().all(|f| local_dir().join(f).is_file()) }

/// Copies the user's own GG driver files (signed .inf/.cat/.sys, unchanged) so GG can be uninstalled.
pub fn keep_local_copy() -> Result<(), String> {
    let src = gg_dir().ok_or("SteelSeries GG driver files not found")?;
    let dst = local_dir();
    std::fs::create_dir_all(&dst).map_err(|e| e.to_string())?;
    for f in FILES { std::fs::copy(src.join(f), dst.join(f)).map_err(|e| format!("{f}: {e}"))?; }
    Ok(())
}

/// Starts `open-gg-engine.exe --install-vad <inf>` elevated (UAC prompt) and waits for it.
pub fn install() -> Result<(), String> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    let dir = if has_local_copy() { local_dir() } else { gg_dir().ok_or("No driver files: install GG once or keep a local copy")? };
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let (verb, file, args) = (HSTRING::from("runas"), HSTRING::from(exe.as_os_str()), HSTRING::from(format!("--install-vad \"{}\"", dir.join(INF).display())));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: PCWSTR(verb.as_ptr()), lpFile: PCWSTR(file.as_ptr()), lpParameters: PCWSTR(args.as_ptr()), nShow: 0, ..Default::default()
    };
    // SAFETY: strings outlive the call; the process handle is waited on and closed.
    unsafe {
        ShellExecuteExW(&mut info).map_err(|e| e.to_string())?; // cancelled UAC prompt lands here
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 1u32;
        let _ = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = windows::Win32::Foundation::CloseHandle(info.hProcess);
        if code == 0 { Ok(()) } else { Err(format!("driver install failed (code {code:#x})")) }
    }
}

/// Elevated side: creates the root-enumerated device and installs the driver on it (like `devcon install`).
/// Returns the process exit code: 0 ok, else the Win32 error.
pub fn install_elevated(inf: &Path) -> u32 {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Devices::DeviceAndDriverInstallation::*;
    use windows::Win32::Foundation::GetLastError;
    let err = || unsafe { GetLastError().0.max(1) };
    let media = windows::core::GUID::from_u128(0x4d36e96c_e325_11ce_bfc1_08002be10318);
    // SAFETY: documented SetupAPI sequence; the info list is destroyed on every path.
    unsafe {
        let Ok(set) = SetupDiCreateDeviceInfoList(Some(&media), None) else { return err() };
        let mut dev = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
        let hwid: Vec<u16> = HWID.encode_utf16().chain([0, 0]).collect(); // REG_MULTI_SZ
        let bytes = std::slice::from_raw_parts(hwid.as_ptr().cast::<u8>(), hwid.len() * 2);
        let ok = SetupDiCreateDeviceInfoW(set, &HSTRING::from("MEDIA"), &media, None, None, DICD_GENERATE_ID, Some(&mut dev)).is_ok()
            && SetupDiSetDeviceRegistryPropertyW(set, &mut dev, SPDRP_HARDWAREID, Some(bytes)).is_ok()
            && SetupDiCallClassInstaller(DIF_REGISTERDEVICE, set, Some(&dev)).is_ok();
        let code = if ok { 0 } else { err() };
        let _ = SetupDiDestroyDeviceInfoList(set);
        if code != 0 { return code; }
        let inf = HSTRING::from(inf.as_os_str());
        match UpdateDriverForPlugAndPlayDevicesW(None, &HSTRING::from(HWID), PCWSTR(inf.as_ptr()), INSTALLFLAG_FORCE, None) {
            Ok(()) => 0,
            Err(_) => err(),
        }
    }
}
