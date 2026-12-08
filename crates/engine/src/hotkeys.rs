//! System-wide hotkeys (RegisterHotKey) on a thread with its own message loop.
use ogg_core::hotkey::{Action, Binding};
use std::sync::{mpsc, Arc, Mutex};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_NOREPEAT};
use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, PostThreadMessageW, MSG, WM_APP, WM_HOTKEY};

const WM_SET: u32 = WM_APP + 1;

/// Handle to the hotkey thread.
pub struct Hotkeys { thread: u32, next: Arc<Mutex<Vec<Binding>>>, done: mpsc::Receiver<Vec<Action>> }

impl Hotkeys {
    pub fn spawn(on_key: impl Fn(Action) + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel();
        let (done_tx, done) = mpsc::channel();
        let next: Arc<Mutex<Vec<Binding>>> = Arc::default();
        let n = next.clone();
        std::thread::Builder::new().name("ogg-hotkeys".into()).spawn(move || {
            let mut active: Vec<Binding> = Vec::new();
            // SAFETY: plain Win32 calls on this thread's own message queue.
            unsafe {
                let mut msg = MSG::default();
                let _ = tx.send(GetCurrentThreadId());
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    match msg.message {
                        WM_SET => {
                            for i in 0..active.len() { let _ = UnregisterHotKey(None, i as i32); }
                            active = n.lock().unwrap().iter().filter(|b| b.vk != 0).copied().collect();
                            // Taken by another app (or bound twice): reported back so Settings can say so.
                            let failed = active.iter().enumerate()
                                .filter(|(i, b)| RegisterHotKey(None, *i as i32, HOT_KEY_MODIFIERS(b.mods) | MOD_NOREPEAT, b.vk).is_err())
                                .map(|(_, b)| b.action).collect();
                            let _ = done_tx.send(failed);
                        }
                        WM_HOTKEY => if let Some(b) = active.get(msg.wParam.0) { on_key(b.action) },
                        _ => {}
                    }
                }
            }
        }).unwrap();
        Self { thread: rx.recv().unwrap_or(0), next, done }
    }

    /// Registers exactly `bindings` (empty = none). Returns the actions whose keys could not be registered.
    pub fn set(&self, bindings: &[Binding]) -> Vec<Action> {
        *self.next.lock().unwrap() = bindings.to_vec();
        // SAFETY: posting to a thread that runs a message loop for the process lifetime.
        unsafe { let _ = PostThreadMessageW(self.thread, WM_SET, WPARAM(0), LPARAM(0)); }
        self.done.recv_timeout(std::time::Duration::from_secs(1)).unwrap_or_default()
    }
}
