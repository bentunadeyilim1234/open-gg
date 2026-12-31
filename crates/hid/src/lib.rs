//! SteelSeries Arctis Nova 5 / 5X base-station protocol (facts in docs/re-notes.md).
use hidapi::{HidApi, HidDevice};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

const VID: u16 = 0x1038;
const PIDS: [u16; 2] = [0x2232, 0x2253];
const USAGE_PAGE: u16 = 0xFFC0;
const MSG: usize = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Status {
    pub connected: bool,
    pub battery: u8,
    pub charging: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Settings { pub mic_volume: u8, pub sidetone: u8, pub volume_limiter: bool }

pub fn cmd(bytes: &[u8]) -> [u8; MSG] {
    let mut b = [0u8; MSG];
    b[1..1 + bytes.len()].copy_from_slice(bytes); // b[0] is the HID report id (0)
    b
}

pub fn parse_status(r: &[u8]) -> Option<Status> {
    if r.len() < 5 || r[0] != 0xB0 { return None; }
    Some(Status { connected: r[1] != 0x02, battery: r[3].min(100), charging: r[4] == 0x01 })
}

pub fn parse_settings(r: &[u8]) -> Option<Settings> {
    if r.len() < 64 || r[0] != 0x20 { return None; }
    Some(Settings { mic_volume: r[61], sidetone: r[62], volume_limiter: r[63] != 0 })
}

pub struct Headset { dev: HidDevice, pub product: String }

impl Headset {
    pub fn open() -> Option<Self> {
        let api = HidApi::new().ok()?;
        let info = api.device_list().find(|d| d.vendor_id() == VID && PIDS.contains(&d.product_id()) && d.usage_page() == USAGE_PAGE)?;
        let dev = info.open_device(&api).ok()?;
        Some(Self { product: info.product_string().unwrap_or("Arctis").to_string(), dev })
    }

    fn send(&self, bytes: &[u8]) -> hidapi::HidResult<()> { self.dev.write(&cmd(bytes)).map(|_| ()) }

    /// Sends `req` and waits for a report starting with `tag`; other reports (GG polling too) are skipped.
    fn query(&self, req: u8, tag: u8) -> hidapi::HidResult<Option<[u8; 128]>> {
        let mut buf = [0u8; 128];
        // Every open handle gets every report (other apps' queries too): drop what queued up before asking,
        // or an old settings frame is taken for the answer.
        while self.dev.read_timeout(&mut buf, 0)? > 0 {}
        self.send(&[req])?;
        let deadline = Instant::now() + Duration::from_millis(500);
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            let n = self.dev.read_timeout(&mut buf, left.as_millis() as i32)?;
            if n == 0 { break; }
            if buf[0] == tag { return Ok(Some(buf)); }
        }
        Ok(None)
    }

    pub fn status(&self) -> hidapi::HidResult<Option<Status>> { Ok(self.query(0xB0, 0xB0)?.and_then(|b| parse_status(&b))) }
    pub fn settings(&self) -> hidapi::HidResult<Option<Settings>> { Ok(self.query(0x20, 0x20)?.and_then(|b| parse_settings(&b))) }

    /// Stores the current settings in the base station's memory. Separate from the setters: writing memory
    /// can briefly disturb the headset's audio, so callers save once after a burst of changes.
    pub fn save(&self) -> hidapi::HidResult<()> { self.send(&[0x09])?; self.send(&[0x35, 0x01]) }
    pub fn set_sidetone(&self, level: u8) -> hidapi::HidResult<()> { self.send(&[0x39, level.min(10)]) }
    pub fn set_mic_volume(&self, level: u8) -> hidapi::HidResult<()> { self.send(&[0x37, level.min(15)]) }
    /// Brightness of the mute light (lit while the mic is muted), as the headset takes it: 0 off, 1 low, 4 medium, 10 high.
    pub fn set_mic_led(&self, value: u8) -> hidapi::HidResult<()> { self.send(&[0xAE, value.min(10)]) }
    pub fn set_volume_limiter(&self, on: bool) -> hidapi::HidResult<()> { self.send(&[0x27, on as u8]) }
    pub fn set_inactive_minutes(&self, m: u8) -> hidapi::HidResult<()> { self.send(&[0xA3, m]) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn status_codec() {
        let mut r = [0u8; 16];
        r[..7].copy_from_slice(&[0xB0, 0x03, 0, 85, 1, 100, 40]);
        assert_eq!(parse_status(&r), Some(Status { connected: true, battery: 85, charging: true }));
        r[1] = 0x02;
        assert!(!parse_status(&r).unwrap().connected);
    }
}
