//! Pipe client. Starts the engine if it is not running.
use ogg_core::ipc::{Reply, Request, PIPE};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::time::{Duration, Instant};

pub struct Client { r: BufReader<File>, w: File }

impl Client {
    /// Connects to a running engine only.
    pub fn open() -> Option<Self> {
        let f = OpenOptions::new().read(true).write(true).open(PIPE).ok()?;
        // Another Windows user could create the pipe first; only talk to an engine running as us.
        if !same_user(&f) { return None; }
        Some(Self { w: f.try_clone().ok()?, r: BufReader::new(f) })
    }

    pub fn connect() -> Option<Self> {
        if let Some(c) = Self::open() { return Some(c); }
        let engine = std::env::current_exe().ok()?.parent()?.join("open-gg-engine.exe");
        std::process::Command::new(engine).arg("--hidden").spawn().ok()?;
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(100));
            if let Some(c) = Self::open() { return Some(c); }
        }
        None
    }

    pub fn call(&mut self, req: &Request) -> Option<Reply> {
        let mut line = serde_json::to_vec(req).ok()?;
        line.push(b'\n');
        self.w.write_all(&line).ok()?;
        let mut s = String::new();
        self.r.read_line(&mut s).ok()?;
        serde_json::from_str(&s).ok()
    }
}

/// The process serving the pipe runs as the current Windows user.
fn same_user(pipe: &File) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::Pipes::GetNamedPipeServerProcessId;
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    let mut pid = 0;
    // SAFETY: the handle is the open pipe; `pid` is a valid out pointer.
    if unsafe { GetNamedPipeServerProcessId(HANDLE(pipe.as_raw_handle()), &mut pid) }.is_err() { return false; }
    // SAFETY: plain query-only handle, closed below.
    let Ok(p) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else { return false };
    let ok = user_sid(p).is_some_and(|s| Some(s) == user_sid(unsafe { GetCurrentProcess() }));
    unsafe { let _ = CloseHandle(p); }
    ok
}

/// The user SID of a process's token, as bytes.
fn user_sid(process: windows::Win32::Foundation::HANDLE) -> Option<Vec<u8>> {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Security::{GetLengthSid, GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
    use windows::Win32::System::Threading::OpenProcessToken;
    let mut tok = HANDLE::default();
    // SAFETY: standard two-call token query; the buffer is sized by the first call and freed on return.
    unsafe {
        OpenProcessToken(process, TOKEN_QUERY, &mut tok).ok()?;
        let mut len = 0;
        let _ = GetTokenInformation(tok, TokenUser, None, 0, &mut len);
        let mut buf = vec![0u64; (len as usize).div_ceil(8)];
        let r = GetTokenInformation(tok, TokenUser, Some(buf.as_mut_ptr().cast()), len, &mut len);
        let _ = CloseHandle(tok);
        r.ok()?;
        let sid = (*(buf.as_ptr() as *const TOKEN_USER)).User.Sid;
        Some(std::slice::from_raw_parts(sid.0 as *const u8, GetLengthSid(sid) as usize).to_vec())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn own_sid_is_readable() {
        // SAFETY: pseudo-handle of this process.
        assert!(super::user_sid(unsafe { windows::Win32::System::Threading::GetCurrentProcess() }).is_some_and(|s| s.len() >= 12));
    }

    /// With our own engine running, the user check lets the connection through.
    #[test]
    fn own_engine_passes_user_check() {
        // Skipped when no engine runs (CI). Opening the pipe directly: a separate exists() check would use up the free instance.
        if let Ok(f) = std::fs::OpenOptions::new().read(true).write(true).open(ogg_core::ipc::PIPE) { assert!(super::same_user(&f)); }
    }
}
