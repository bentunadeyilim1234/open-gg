use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// Sonar channel. Discriminants are Sonar's `vad` ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Channel { Game = 1, Chat = 2, Mic = 3, Media = 4, Aux = 5 }

impl Channel {
    pub const ALL: [Channel; 5] = [Channel::Game, Channel::Chat, Channel::Media, Channel::Aux, Channel::Mic];
    pub const RENDER: [Channel; 4] = [Channel::Game, Channel::Chat, Channel::Media, Channel::Aux];
    pub fn from_vad(v: i64) -> Option<Self> {
        Some(match v { 1 => Self::Game, 2 => Self::Chat, 3 => Self::Mic, 4 => Self::Media, 5 => Self::Aux, _ => return None })
    }
    pub fn vad(self) -> i64 { self as i64 }
    /// Substring of the Sonar VAD endpoint friendly name.
    pub fn vad_endpoint(self) -> &'static str {
        match self {
            Self::Game => "Sonar - Gaming", Self::Chat => "Sonar - Chat", Self::Media => "Sonar - Media",
            Self::Aux => "Sonar - Aux", Self::Mic => "Sonar - Microphone",
        }
    }
}

/// RBJ cookbook filter set, spelled like Sonar's JSON.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum FilterType {
    LowPass, HighPass, LowShelving, HighShelving,
    #[default]
    #[serde(rename = "peakingEQ")]
    PeakingEq,
    NotchFilter,
    #[serde(rename = "bandPassPeak0dB")]
    BandPassPeak0Db,
    BandPassPeakQ,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Filter {
    pub enabled: bool,
    pub q_factor: f64,
    pub frequency: f64,
    pub gain: f64,
    #[serde(rename = "type")]
    pub kind: FilterType,
}

impl Default for Filter {
    fn default() -> Self { Self { enabled: true, q_factor: 0.7071, frequency: 1000.0, gain: 0.0, kind: FilterType::PeakingEq } }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ParametricEq {
    pub enabled: bool,
    /// Keys are Sonar's "filter1".."filter10".
    #[serde(flatten)]
    pub filters: BTreeMap<String, Filter>,
}

impl ParametricEq {
    /// Filters in band order (filter1, filter2, ...).
    pub fn ordered(&self) -> Vec<(usize, Filter)> {
        let mut v: Vec<_> = self.filters.iter()
            .filter_map(|(k, f)| k.strip_prefix("filter")?.parse::<usize>().ok().map(|i| (i, *f)))
            .collect();
        v.sort_by_key(|(i, _)| *i);
        v
    }
    pub fn set(&mut self, band: usize, f: Filter) { self.filters.insert(format!("filter{band}"), f); }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Toggle { pub enabled: bool, pub value: f64 }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmartVolume { pub enabled: bool, pub volume_level: f64, pub loudness: String }

/// One Sonar preset body (`configs.data`). Every field is optional so render and mic presets share
/// the type, and unknown fields are kept so export is lossless.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PresetData {
    #[serde(skip_serializing_if = "Option::is_none")] pub global_enable_state: Option<bool>,
    #[serde(rename = "parametricEQ", skip_serializing_if = "Option::is_none")] pub parametric_eq: Option<ParametricEq>,
    #[serde(skip_serializing_if = "Option::is_none")] pub general_gain: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")] pub bass_boost_state: Option<Toggle>,
    #[serde(skip_serializing_if = "Option::is_none")] pub treble_boost_state: Option<Toggle>,
    #[serde(skip_serializing_if = "Option::is_none")] pub voice_clarity_state: Option<Toggle>,
    #[serde(skip_serializing_if = "Option::is_none")] pub smart_volume: Option<SmartVolume>,
    #[serde(skip_serializing_if = "Option::is_none")] pub virtual_surround_state: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")] pub virtual_surround_channels: Option<BTreeMap<String, SurroundChannel>>,
    #[serde(rename = "reverbGainDB", skip_serializing_if = "Option::is_none")] pub reverb_gain_db: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")] pub noise_reduction_state: Option<Toggle>,
    #[serde(skip_serializing_if = "Option::is_none")] pub volume_stabilizer_state: Option<Toggle>,
    #[serde(skip_serializing_if = "Option::is_none")] pub noise_gate_state: Option<Toggle>,
    #[serde(skip_serializing_if = "Option::is_none")] pub automatic_noise_gate_state: Option<Toggle>,
    #[serde(skip_serializing_if = "Option::is_none")] pub impact_noise_reduction_state: Option<Toggle>,
    #[serde(skip_serializing_if = "Option::is_none")] pub noise_canceling_state: Option<Toggle>,
    /// open-gg only (Sonar ignores it): the Studio voice chain, strength 0..1.
    #[serde(skip_serializing_if = "Option::is_none")] pub open_gg_studio_voice: Option<Toggle>,
    #[serde(flatten)] pub extra: Map<String, Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SurroundChannel { pub position: f64, pub gain: f64 }

impl PresetData {
    pub fn enabled(&self) -> bool { self.global_enable_state.unwrap_or(true) }
    /// A flat preset of the kind Sonar uses for render channels.
    pub fn flat() -> Self {
        let mut eq = ParametricEq { enabled: true, ..Default::default() };
        for (i, f) in [32.0, 64.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0].into_iter().enumerate() {
            eq.set(i + 1, Filter { frequency: f, ..Default::default() });
        }
        Self { global_enable_state: Some(true), parametric_eq: Some(eq), general_gain: Some(0.0), virtual_surround_state: Some(false), ..Default::default() }
    }

    /// Sonar's flat voice preset (Mic and Chat): flat EQ, every voice feature present but off.
    pub fn flat_voice() -> Self {
        let off = |value| Some(Toggle { enabled: false, value });
        Self {
            noise_reduction_state: off(0.0), volume_stabilizer_state: off(0.0), noise_gate_state: off(-60.0),
            automatic_noise_gate_state: off(0.0), impact_noise_reduction_state: off(0.0), noise_canceling_state: off(0.0),
            ..Self::flat()
        }
    }
}

/// A named preset, as stored by open-gg and as exported to a `.json` file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub channel: Channel,
    #[serde(default)] pub favorite: bool,
    pub data: PresetData,
}

/// Sonar-shaped export: `{ "name", "vad", "data" }`.
#[derive(Serialize, Deserialize)]
struct SonarExport { name: String, vad: i64, data: PresetData }

impl Preset {
    pub fn to_sonar_json(&self) -> String {
        serde_json::to_string_pretty(&SonarExport { name: self.name.clone(), vad: self.channel.vad(), data: self.data.clone() }).unwrap()
    }
    /// Accepts our export format or a bare Sonar `data` object (channel then defaults to `fallback`).
    pub fn from_json(s: &str, fallback: Channel) -> Result<Self, serde_json::Error> {
        if let Ok(e) = serde_json::from_str::<SonarExport>(s) {
            return Ok(Self { id: new_id(), name: e.name, channel: Channel::from_vad(e.vad).unwrap_or(fallback), favorite: false, data: e.data });
        }
        let data: PresetData = serde_json::from_str(s)?;
        // Every field is optional, so any JSON object parses.
        if data == (PresetData { extra: data.extra.clone(), ..Default::default() }) { return Err(serde::de::Error::custom("not a Sonar preset")); }
        Ok(Self { id: new_id(), name: "Imported".into(), channel: fallback, favorite: false, data })
    }
}

/// JSON equality that treats 0 and 0.0 as equal (Sonar writes both).
pub fn json_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(x, y)| json_eq(x, y)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| json_eq(v, w))),
        _ => a == b,
    }
}

pub fn new_id() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    format!("ogg-{:x}", SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos())
}

#[cfg(test)]
mod tests {
    use super::*;
    const GAME: &str = r#"{"bassBoostState":{"enabled":true,"value":0},"generalGain":0,"parametricEQ":{"enabled":true,
      "filter1":{"enabled":true,"qFactor":0.7071,"frequency":20,"gain":-4,"type":"lowShelving"},
      "filter2":{"enabled":true,"qFactor":0.6,"frequency":140,"gain":3.5,"type":"peakingEQ"}},
      "virtualSurroundState":false,"reverbGainDB":-6,"formFactor":"headphones","globalEnableState":true,"newField":[1,2]}"#;

    #[test]
    fn sonar_json_round_trips_losslessly() {
        let d: PresetData = serde_json::from_str(GAME).unwrap();
        assert_eq!(d.parametric_eq.as_ref().unwrap().ordered()[0].1.kind, FilterType::LowShelving);
        let back: Value = serde_json::to_value(&d).unwrap();
        assert!(json_eq(&back, &serde_json::from_str::<Value>(GAME).unwrap()));
    }

    #[test]
    fn export_import() {
        let p = Preset { id: "x".into(), name: "Test".into(), channel: Channel::Media, favorite: false, data: PresetData::flat() };
        let q = Preset::from_json(&p.to_sonar_json(), Channel::Game).unwrap();
        assert_eq!((q.name.as_str(), q.channel, &q.data), ("Test", Channel::Media, &p.data));
        assert_eq!(Preset::from_json(GAME, Channel::Aux).unwrap().channel, Channel::Aux);
        assert!(Preset::from_json(r#"{"name":"some-package","version":"1.0"}"#, Channel::Game).is_err());
    }
}
