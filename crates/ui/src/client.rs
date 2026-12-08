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
