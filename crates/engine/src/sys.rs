//! Small Win32 helpers: process names, default-device and per-app routing (undocumented but stable
//! interfaces also used by EarTrumpet and SoundVolumeView), named-pipe server.
use std::collections::HashMap;
use std::ffi::c_void;
use windows::core::{Interface, GUID, HRESULT, HSTRING, IUnknown, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, PROPERTYKEY};
use windows::Win32::Media::Audio::{eCapture, eCommunications, eConsole, eMultimedia, eRender, EDataFlow, ERole};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};

pub fn com_init() { unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); } }

/// pid -> executable name.
pub fn processes() -> HashMap<u32, String> {
    let mut m = HashMap::new();
    // SAFETY: documented ToolHelp usage; the handle is closed below.
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return m };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
            m.insert(e.th32ProcessID, String::from_utf16_lossy(&e.szExeFile[..n]));
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    m
}

const CLSID_POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
const IID_POLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);

#[repr(C)]
struct PolicyConfigVtbl {
    _unknown: [usize; 3],
    _before: [usize; 8], // GetMixFormat .. SetShareMode
    get_property_value: unsafe extern "system" fn(*mut c_void, PCWSTR, i32, *const PROPERTYKEY, *mut PropVar) -> HRESULT,
    set_property_value: unsafe extern "system" fn(*mut c_void, PCWSTR, i32, *const PROPERTYKEY, *const PropVar) -> HRESULT,
    set_default_endpoint: unsafe extern "system" fn(*mut c_void, PCWSTR, ERole) -> HRESULT,
    set_endpoint_visibility: unsafe extern "system" fn(*mut c_void, PCWSTR, i32) -> HRESULT,
}

/// Calls `f` with IPolicyConfig. The interface is released when `f` returns.
fn with_policy_config<T>(f: impl FnOnce(*mut c_void, &PolicyConfigVtbl) -> windows::core::Result<T>) -> windows::core::Result<T> {
    // SAFETY: IPolicyConfig vtable layout as published since Windows 7.
    unsafe {
        let unk: IUnknown = CoCreateInstance(&CLSID_POLICY_CONFIG, None, CLSCTX_ALL)?;
        let mut p = std::ptr::null_mut();
        unk.query(&IID_POLICY_CONFIG, &mut p).ok()?;
        let iface = IUnknown::from_raw(p); // releases on drop
        f(iface.as_raw(), &**(p as *const *const PolicyConfigVtbl))
    }
}

/// PROPVARIANT holding only VT_EMPTY or VT_LPWSTR, which is all the FX store needs here.
#[repr(C)]
struct PropVar { vt: u16, _r: [u16; 3], ptr: *mut u16, _pad: usize }
const VT_LPWSTR: u16 = 31;

/// The endpoint-effect CLSID slot Sonar's APO is registered in (PKEY_FX_EndpointEffectClsid).
const FX_ENDPOINT_EFFECT: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xd04e05a6_594b_4fb6_a80d_01af5eed7d1d), pid: 7 };
pub const NULL_CLSID: &str = "{00000000-0000-0000-0000-000000000000}";

/// Reads the endpoint-effect CLSID of render endpoint `device_id` (FX store).
pub fn endpoint_effect(device_id: &str) -> Option<String> {
    let id = HSTRING::from(device_id);
    with_policy_config(|me, vt| {
        let mut v = PropVar { vt: 0, _r: [0; 3], ptr: std::ptr::null_mut(), _pad: 0 };
        // SAFETY: valid interface, id and out-param; an LPWSTR result is CoTaskMem-allocated and freed below.
        unsafe {
            (vt.get_property_value)(me, PCWSTR(id.as_ptr()), 1, &FX_ENDPOINT_EFFECT, &mut v).ok()?;
            if v.vt != VT_LPWSTR || v.ptr.is_null() { return Ok(None); }
            let s = PCWSTR(v.ptr).to_string().ok();
            windows::Win32::System::Com::CoTaskMemFree(Some(v.ptr as _));
            Ok(s)
        }
    }).ok().flatten()
}

/// Writes the endpoint-effect CLSID (use `NULL_CLSID` to detach the effect).
pub fn set_endpoint_effect(device_id: &str, clsid: &str) -> windows::core::Result<()> {
    let (id, val) = (HSTRING::from(device_id), HSTRING::from(clsid));
    let v = PropVar { vt: VT_LPWSTR, _r: [0; 3], ptr: val.as_ptr() as *mut u16, _pad: 0 };
    // SAFETY: `val` outlives the call; the service copies the string.
    with_policy_config(|me, vt| unsafe { (vt.set_property_value)(me, PCWSTR(id.as_ptr()), 1, &FX_ENDPOINT_EFFECT, &v) }.ok())
}

/// Hides and shows an endpoint so Windows rebuilds its audio pipeline (picks up FX changes).
pub fn bounce_endpoint(device_id: &str) {
    let id = HSTRING::from(device_id);
    // SAFETY: valid interface pointer and NUL-terminated id.
    let _ = with_policy_config(|me, vt| unsafe {
        (vt.set_endpoint_visibility)(me, PCWSTR(id.as_ptr()), 0).ok()?;
        (vt.set_endpoint_visibility)(me, PCWSTR(id.as_ptr()), 1).ok()
    });
}

/// Sonar's APO keeps routing a virtual endpoint to the headset with GG's last settings even when GG
/// is closed; true for its CLSIDs (`Sonar APO ...` classes all start 4B7758).
pub fn is_sonar_apo(clsid: &str) -> bool { clsid.to_ascii_uppercase().starts_with("{4B7758") }

/// Shows or hides the Sonar endpoints: `want` gets each friendly name. GG hides them when it quits, and so do we:
/// an app routed to an endpoint nobody reads is silent, while a hidden one sends it to the Windows default and
/// keeps its route. Returns how many changed.
pub fn show_sonar_endpoints(want: impl Fn(&str) -> bool) -> usize {
    use windows::Win32::Media::Audio::{eAll, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE, DEVICE_STATE_ACTIVE, DEVICE_STATE_DISABLED};
    use windows::Win32::System::Com::STGM_READ;
    const FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };
    let mut n = 0;
    // SAFETY: documented MMDevice API; COM objects release on drop.
    unsafe {
        let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return 0 };
        let Ok(col) = en.EnumAudioEndpoints(eAll, DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_DISABLED.0)) else { return 0 };
        for i in 0..col.GetCount().unwrap_or(0) {
            let Ok(d) = col.Item(i) else { continue };
            let name = d.OpenPropertyStore(STGM_READ).and_then(|ps| ps.GetValue(&FRIENDLY_NAME)).map(|v| v.to_string()).unwrap_or_default();
            if !name.contains("SteelSeries Sonar") || name.contains("Stream") { continue; }
            let show = want(&name);
            if d.GetState().is_ok_and(|s| (s == DEVICE_STATE_ACTIVE) == show) { continue; }
            let Ok(id) = d.GetId() else { continue };
            let ok = with_policy_config(|me, vt| (vt.set_endpoint_visibility)(me, PCWSTR(id.0), show as i32).ok()).is_ok();
            windows::Win32::System::Com::CoTaskMemFree(Some(id.0 as _));
            if ok { n += 1; }
        }
    }
    n
}

/// Makes `device_id` the Windows default for the given roles.
pub fn set_default_device(device_id: &str, roles: &[ERole]) -> windows::core::Result<()> {
    let id = HSTRING::from(device_id);
    // SAFETY: valid interface pointer and NUL-terminated id for the duration of the call.
    with_policy_config(|me, vt| { for r in roles { unsafe { (vt.set_default_endpoint)(me, PCWSTR(id.as_ptr()), *r) }.ok()?; } Ok(()) })
}

pub const ALL_ROLES: [ERole; 3] = [eConsole, eMultimedia, eCommunications];
pub const MEDIA_ROLES: [ERole; 2] = [eConsole, eMultimedia];
pub const COMMS_ROLE: [ERole; 1] = [eCommunications];

// Windows.Media.Internal.AudioPolicyConfig: IID changed in 21H2.
const IID_APCF: [GUID; 2] = [GUID::from_u128(0xab3d4648_e242_459f_b02f_541c70306324), GUID::from_u128(0x2a59116d_6c4f_45e0_a74f_707e3fef9258)];

#[repr(C)]
struct PolicyFactoryVtbl {
    _inspectable: [usize; 6],
    _before: [usize; 19], // add_CtxVolumeChange .. remove_ChatContextChanged
    set_persisted: unsafe extern "system" fn(*mut c_void, u32, EDataFlow, ERole, *mut c_void) -> HRESULT,
    get_persisted: unsafe extern "system" fn(*mut c_void, u32, EDataFlow, ERole, *mut HSTRING) -> HRESULT,
}

/// Calls `f` with IAudioPolicyConfigFactory (released when `f` returns).
fn with_policy_factory<T>(f: impl FnOnce(*mut c_void, &PolicyFactoryVtbl) -> windows::core::Result<T>) -> windows::core::Result<T> {
    use windows::Win32::System::WinRT::RoGetActivationFactory;
    // SAFETY: vtable layout matches the published IAudioPolicyConfigFactory.
    unsafe {
        let f0: IUnknown = RoGetActivationFactory(&HSTRING::from("Windows.Media.Internal.AudioPolicyConfig"))?;
        let mut p = std::ptr::null_mut();
        IID_APCF.iter().find(|iid| f0.query(*iid, &mut p).is_ok()).ok_or_else(|| windows::core::Error::from(HRESULT(0x80004002u32 as i32)))?;
        let iface = IUnknown::from_raw(p);
        f(iface.as_raw(), &**(p as *const *const PolicyFactoryVtbl))
    }
}

/// The endpoint id in a device interface path (inverse of `device_path`).
fn path_to_id(path: &str) -> Option<String> {
    let rest = path.split_once("MMDEVAPI#")?.1;
    Some(rest.rsplit_once("#{").map_or(rest, |(id, _)| id).to_string())
}

/// pid -> render endpoint id the app was routed to (Windows "App volume and device preferences").
pub fn routed_outputs(pids: &[u32]) -> HashMap<u32, String> {
    let mut m = HashMap::new();
    let _ = with_policy_factory(|me, vt| {
        for &pid in pids {
            let mut h = HSTRING::new();
            // SAFETY: out-param HSTRING is owned by `h` and released on drop.
            if unsafe { (vt.get_persisted)(me, pid, eRender, eConsole, &mut h) }.is_ok() {
                if let Some(id) = path_to_id(&h.to_string_lossy()) { m.insert(pid, id); }
            }
        }
        Ok(())
    });
    m
}

/// The device interface path AudioPolicyConfig expects, e.g. `\\?\SWD#MMDEVAPI#{0.0.0.00000000}.{guid}#{class}`.
fn device_path(id: &str, class: &str) -> String { format!(r"\\?\SWD#MMDEVAPI#{id}#{class}") }

/// Sends one process's audio to `device_id` (`None` = back to the Windows default).
pub fn route_process(pid: u32, device_id: Option<&str>, capture: bool) -> windows::core::Result<()> {
    if pid == 0 { return Err(windows::core::Error::new(HRESULT(0x80070057u32 as i32), "System sounds cannot be moved")); }
    let class = if capture { "{2eef81be-33fa-4800-9670-1cd474972c3f}" } else { "{e6327cad-dcec-4949-ae8a-991e976a79d2}" };
    let hs = device_id.map(|id| HSTRING::from(device_path(id, class)));
    let flow = if capture { eCapture } else { eRender };
    with_policy_factory(|me, vt| {
        // SAFETY: HSTRING is a transparent handle; `hs` outlives the calls.
        let raw: *mut c_void = hs.as_ref().map_or(std::ptr::null_mut(), |h| unsafe { std::mem::transmute_copy(h) });
        for role in [eConsole, eMultimedia] { unsafe { (vt.set_persisted)(me, pid, flow, role, raw) }.ok()?; }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn device_path_has_the_win32_device_prefix() {
        let p = super::device_path("{0.0.0.00000000}.{abc}", "{e6327cad-dcec-4949-ae8a-991e976a79d2}");
        assert_eq!(p, r"\\?\SWD#MMDEVAPI#{0.0.0.00000000}.{abc}#{e6327cad-dcec-4949-ae8a-991e976a79d2}");
        assert_eq!(super::path_to_id(&p).as_deref(), Some("{0.0.0.00000000}.{abc}"));
    }
}
