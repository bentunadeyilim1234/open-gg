//! App icons for the mixer chips: the process's exe icon as RGBA, via Win32.
use windows::core::PWSTR;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Graphics::Gdi::{DeleteObject, GetDC, GetDIBits, ReleaseDC, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ};
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Shell::ExtractIconExW;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

/// (side, RGBA) of `pid`'s small exe icon, or None (no access, no icon).
pub fn app_icon(pid: u32) -> Option<(usize, Vec<u8>)> {
    // SAFETY: handles are closed/destroyed on every path; buffers are sized for the calls.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(h);
        if !ok { return None; }
        buf[n as usize] = 0;
        let mut large = HICON::default();
        if ExtractIconExW(windows::core::PCWSTR(buf.as_ptr()), 0, Some(&mut large), None, 1) == 0 || large.is_invalid() { return None; }
        let rgba = icon_rgba(large);
        let _ = DestroyIcon(large);
        rgba
    }
}

unsafe fn icon_rgba(icon: HICON) -> Option<(usize, Vec<u8>)> {
    // SAFETY: caller passes a valid icon; bitmaps from GetIconInfo are deleted here.
    unsafe {
        let mut info = ICONINFO::default();
        GetIconInfo(icon, &mut info).ok()?;
        let side = 32usize;
        let mut bmi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: side as i32, biHeight: -(side as i32), biPlanes: 1, biBitCount: 32,
            biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
        let mut px = vec![0u8; side * side * 4];
        let dc = GetDC(None);
        let got = GetDIBits(dc, info.hbmColor, 0, side as u32, Some(px.as_mut_ptr().cast()), &mut bmi, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        let _ = DeleteObject(HGDIOBJ(info.hbmColor.0));
        let _ = DeleteObject(HGDIOBJ(info.hbmMask.0));
        if got == 0 { return None; }
        let has_alpha = px.chunks_exact(4).any(|p| p[3] != 0);
        for p in px.chunks_exact_mut(4) { p.swap(0, 2); if !has_alpha { p[3] = 255; } } // BGRA -> RGBA
        Some((side, px))
    }
}
