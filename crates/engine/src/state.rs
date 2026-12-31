//! Persistent engine state (presets, selections, volumes) in %APPDATA%\open-gg\state.json.
use ogg_core::ipc::{AppSettings, ChannelState, DenoiserKind, Mode, PresetSummary};
use ogg_core::{Channel, Preset, PresetData};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize)]
pub struct State {
    pub mode: Mode,
    pub enabled: bool,
    pub master: ChannelState,
    pub channels: BTreeMap<Channel, ChannelState>,
    pub chatmix: f32,
    pub output_device: Option<String>,
    pub mic_device: Option<String>,
    /// The Windows defaults from before OpenGG replaced them, used while nothing is chosen above.
    #[serde(default)]
    pub default_output: Option<String>,
    #[serde(default)]
    pub default_mic: Option<String>,
    pub denoiser: DenoiserKind,
    pub presets: Vec<Preset>,
    /// Sonar APO CLSIDs we detached, by endpoint id; written back on quit (and after a crash, at next start).
    #[serde(default)]
    pub settings: AppSettings,
    #[serde(default)]
    pub apo_backup: BTreeMap<String, String>,
    /// Headset values that cannot be read back: mic light, idle-off minutes.
    #[serde(default)]
    pub mic_led: Option<u8>,
    #[serde(default)]
    pub inactive_minutes: Option<u8>,
}

/// Reads GG's Sonar database.
pub fn read_sonar() -> Result<ogg_core::sonar_db::SonarImport, String> {
    let path = ogg_core::sonar_db::default_path();
    if !path.exists() { return Err("SteelSeries Sonar database not found".into()); }
    ogg_core::sonar_db::import_copy(&path)
}

/// Keeps the previous save as `state.json.bak` and one copy per day in `backups/` (last 7), so a bad edit is recoverable.
fn backup(dir: &Path, cur: &Path) {
    if !cur.exists() { return; }
    let _ = std::fs::copy(cur, dir.join("state.json.bak"));
    let b = dir.join("backups");
    let day = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86_400);
    let f = b.join(format!("state-{day}.json"));
    if f.exists() || std::fs::create_dir_all(&b).is_err() { return; }
    let _ = std::fs::copy(cur, &f);
    let mut old: Vec<_> = std::fs::read_dir(&b).into_iter().flatten().filter_map(|e| e.ok().map(|e| e.path())).collect();
    old.sort();
    for p in old.iter().rev().skip(7) { let _ = std::fs::remove_file(p); }
}

impl Default for State {
    fn default() -> Self {
        Self {
            mode: Mode::Single, enabled: true, master: ChannelState::default(),
            channels: Channel::ALL.iter().map(|c| (*c, ChannelState::default())).collect(),
            chatmix: 0.0, output_device: None, mic_device: None, default_output: None, default_mic: None, denoiser: DenoiserKind::Rnnoise, presets: Vec::new(), apo_backup: BTreeMap::new(), settings: AppSettings::default(), mic_led: None, inactive_minutes: None,
        }
    }
}

pub fn dir() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_else(|| ".".into())).join("open-gg")
}

impl State {
    pub fn load() -> Self { Self::load_from(&dir()) }

    fn load_from(d: &Path) -> Self {
        let read = |p: &Path| -> std::io::Result<State> { Ok(serde_json::from_slice(&std::fs::read(p)?)?) };
        let p = d.join("state.json");
        let mut s = read(&p).ok().or_else(|| {
            // Unreadable: set it aside, so the next save cannot replace a good backup with it, and use the newest backup.
            let _ = std::fs::rename(&p, d.join("state.json.broken"));
            let mut old: Vec<_> = std::fs::read_dir(d.join("backups")).into_iter().flatten().filter_map(|e| e.ok().map(|e| e.path())).collect();
            old.sort();
            old.push(d.join("state.json.bak"));
            old.iter().rev().find_map(|p| read(p).ok())
        }).unwrap_or_else(|| {
            let mut s = State::default();
            let _ = s.import_sonar(); // first run: start from what the user had in Sonar
            s
        });
        for c in Channel::ALL { s.channels.entry(c).or_default(); }
        s.ensure_presets();
        s
    }

    /// Atomic save: a crash mid-write never leaves a truncated state file.
    pub fn save(&self) {
        let d = dir();
        let _ = std::fs::create_dir_all(&d);
        let tmp = d.join("state.json.tmp");
        let cur = d.join("state.json");
        // Flushed before the rename: after a power cut the new name must not point at an empty file.
        let write = || { let mut f = std::fs::File::create(&tmp)?; f.write_all(&serde_json::to_vec(self).unwrap())?; f.sync_all() };
        if write().is_ok() {
            backup(&d, &cur);
            let _ = std::fs::rename(&tmp, &cur);
        }
    }

    /// Imports every Sonar preset not already present (by id) and adopts Sonar's selection for unset channels.
    /// Returns how many presets could not be read.
    pub fn import_sonar(&mut self) -> Result<usize, String> {
        let imp = read_sonar()?;
        for p in imp.presets {
            if !self.presets.iter().any(|q| q.id == p.id) { self.presets.push(p); }
        }
        for (ch, id) in imp.selected {
            let st = self.channels.entry(ch).or_default();
            if st.preset_id.is_none() { st.preset_id = Some(id); }
        }
        Ok(imp.skipped.len())
    }

    /// Every channel has a valid selected preset (a flat one is created if needed).
    fn ensure_presets(&mut self) {
        for ch in Channel::ALL {
            let sel = self.channels[&ch].preset_id.clone();
            if sel.is_some_and(|id| self.presets.iter().any(|p| p.id == id)) { continue; }
            let id = match self.presets.iter().find(|p| p.channel == ch && p.name.eq_ignore_ascii_case("flat")) {
                Some(p) => p.id.clone(),
                None => {
                    let data = if matches!(ch, Channel::Mic | Channel::Chat) { PresetData::flat_voice() } else { PresetData::flat() };
                    let p = Preset { id: ogg_core::new_id(), name: "Flat".into(), channel: ch, favorite: false, data };
                    let id = p.id.clone(); self.presets.push(p); id
                }
            };
            self.channels.get_mut(&ch).unwrap().preset_id = Some(id);
        }
    }

    pub fn preset(&self, id: &str) -> Option<&Preset> { self.presets.iter().find(|p| p.id == id) }
    pub fn preset_mut(&mut self, id: &str) -> Option<&mut Preset> { self.presets.iter_mut().find(|p| p.id == id) }
    pub fn selected(&self, ch: Channel) -> Option<&Preset> { self.channels[&ch].preset_id.as_deref().and_then(|id| self.preset(id)) }
    pub fn summaries(&self) -> Vec<PresetSummary> {
        self.presets.iter().map(|p| PresetSummary { id: p.id.clone(), name: p.name.clone(), channel: p.channel, favorite: p.favorite }).collect()
    }
    pub fn delete_preset(&mut self, id: &str) {
        self.presets.retain(|p| p.id != id);
        self.ensure_presets();
    }
    /// Render channels that carry audio in the current mode.
    pub fn active_render(&self) -> &'static [Channel] {
        match self.mode { Mode::Single => &[Channel::Game], Mode::Multi => &Channel::RENDER }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_unreadable_state_falls_back_to_the_newest_backup() {
        let d = std::env::temp_dir().join(format!("opengg-state-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("backups")).unwrap();
        let saved = |chatmix| serde_json::to_vec(&State { chatmix, ..Default::default() }).unwrap();
        std::fs::write(d.join("state.json"), saved(0.5)).unwrap();
        assert_eq!(State::load_from(&d).chatmix, 0.5);

        std::fs::write(d.join("backups").join("state-1.json"), saved(0.1)).unwrap();
        std::fs::write(d.join("backups").join("state-2.json"), saved(0.2)).unwrap();
        std::fs::write(d.join("state.json"), "{\"mode\":").unwrap();
        std::fs::write(d.join("state.json.bak"), "").unwrap();
        assert_eq!(State::load_from(&d).chatmix, 0.2);
        assert!(d.join("state.json.broken").exists() && !d.join("state.json").exists());

        std::fs::write(d.join("state.json.bak"), saved(0.3)).unwrap();
        assert_eq!(State::load_from(&d).chatmix, 0.3);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
