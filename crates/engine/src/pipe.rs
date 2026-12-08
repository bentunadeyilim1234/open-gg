//! Named-pipe server: one JSON request per line, one JSON reply per line.
use ogg_core::ipc::{Reply, Request, PIPE};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::io::FromRawHandle;
use windows::core::HSTRING;
use windows::Win32::Foundation::{ERROR_PIPE_CONNECTED, GetLastError, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
use windows::Win32::System::Pipes::*;

fn create(first: bool) -> Option<std::fs::File> {
    let mode = PIPE_ACCESS_DUPLEX | if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { Default::default() };
    // shortcut: default pipe DACL (owner/admins full, others read-only) + no remote clients; add an
    // owner-only security descriptor if other local users are a concern.
    let h = unsafe { CreateNamedPipeW(&HSTRING::from(PIPE), mode, PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, PIPE_UNLIMITED_INSTANCES, 1 << 16, 1 << 16, 0, None) };
    if h == INVALID_HANDLE_VALUE { return None; }
    // SAFETY: fresh, owned handle.
    Some(unsafe { std::fs::File::from_raw_handle(h.0) })
}

/// Claims the pipe name; `None` means another engine already runs.
pub fn claim() -> Option<std::fs::File> { create(true) }

pub fn serve(first: std::fs::File, handle: impl Fn(Request) -> Reply + Send + Sync + Clone + 'static) {
    let mut next = Some(first);
    loop {
        let Some(f) = next.take().or_else(|| create(false)) else { std::thread::sleep(std::time::Duration::from_secs(1)); continue };
        use std::os::windows::io::AsRawHandle;
        let h = windows::Win32::Foundation::HANDLE(f.as_raw_handle());
        let ok = unsafe { ConnectNamedPipe(h, None) }.is_ok() || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;
        if !ok { continue; }
        let handle = handle.clone();
        std::thread::spawn(move || {
            let mut w = f.try_clone().expect("pipe handle");
            for line in BufReader::new(f).lines() {
                let Ok(line) = line else { break };
                let reply = match serde_json::from_str::<Request>(&line) { Ok(r) => handle(r), Err(e) => Reply::Err(e.to_string()) };
                let mut out = serde_json::to_vec(&reply).unwrap();
                out.push(b'\n');
                if w.write_all(&out).is_err() { break; }
            }
        });
    }
}
