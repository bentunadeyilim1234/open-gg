# Reverse-engineering notes (SteelSeries GG 2026, Sonar 1.108)

Observed = seen on this machine / in shipped files. Inferred = reasoning, not yet measured.

## Sonar layout (observed)
- `apps\sonar\SteelSeriesSonar.exe`: .NET 8 ASP.NET host (Swagger, websocket-sharp, SQLite via EF).
- `apps\sonar\driver\vad\SteelSeries-Sonar-VAD.sys` (signed, 15.7.9.759, `ROOT\MEDIA\0000`): virtual endpoints
  Gaming / Chat / Media / Aux (render) and Microphone (render **and** capture).
- `apps\sonar\driver\apoDriverPackage\Sonar.APO.dll`: A-Volute APO, registered for Mic, Chat, Engine-Chat,
  Game and Engine-Render endpoint effects. AI NC via `DnnProcessor.dll` + onnxruntime + DirectML.
- `Sonar.APOAPI.dll` only exports COM entry points (`DllGetClassObject` …) — control is a COM interface, no flat C API.

## VAD microphone is a loopback cable (observed, `crates/engine/examples/vadprobe.rs`)
440 Hz tone at RMS 0.354 written to render "SteelSeries Sonar - Microphone" comes back from the capture endpoint of
the same name at RMS 0.3536 (bit-level unity). Measured while SteelSeriesSonar.exe was running.
Still to check: behaviour with SteelSeriesSonar.exe stopped.

## Presets (observed)
`C:\ProgramData\SteelSeries\GG\apps\sonar\db\database.db`
- `configs(id, name, vad, data JSON, schema_version, is_preset, default_data, image, is_favorite, favorite_position, …)`
- `selected_config(vad, config_id)`; vad: 1 game, 2 chat render, 3 mic, 4 media, 5 aux.
- `key_value`: device selection (`LAST_SELECTED_*`), volumes (`CLASSIC_*_VOLUME/MUTE`), routing, mode.

## EQ (observed names, inferred math)
`SoundStage.Models.dll` FilterType names: LowPass, HighPass, LowShelving, HighShelving, PeakingEQ, NotchFilter,
BandPassPeak0dB, BandPassPeakQ. These are exactly the RBJ Audio-EQ-Cookbook filter set, so `dsp::Biquad` uses
RBJ formulas. Bass/Voice/Treble macros ("Bas/Ses/Tiz") are computed inside Sonar.APO.dll; their corner
frequencies are **not yet recovered** — `dsp` uses low-shelf 100 Hz / peaking 2.5 kHz / high-shelf 8 kHz as an
approximation (see `shortcut:` in `crates/dsp/src/eq.rs`).

## Preset sharing (observed)
`SoundStage.Services.dll` has `GetConfigToShare`, `SharedConfigResponse.ShareUrl`: sharing goes through a
SteelSeries web service. Not reproduced; we import/export the preset JSON instead.

## Arctis Nova 5 HID (public facts, HeadsetControl docs/headers; no code copied)
VID 0x1038, PID 0x2232 (5X: 0x2253). Interface 3, usage page 0xFFC0. 64-byte output reports, report id 0.
- Status: write `00 B0`, read up to 128 bytes: `[1]==2` headset offline, `[3]` battery %, `[4]==1` charging,
  `[5]` game dial 0..100, `[6]` chat dial 0..100 (hardware ChatMix).
- Settings frame: write `00 20`, reply starts `20`: 10 EQ bands × 6 bytes at 1, mic volume @61, sidetone @62,
  volume limiter @63. Unsolicited `B0` reports may arrive first.
- Sidetone `00 39 n` (n 0..10), mic volume `00 37 n` (0..15), mic LED `00 AE n` (0,1,4,10),
  volume limiter `00 27 b`, inactive minutes `00 A3 m`.
- On-device EQ `00 33` + 10 × [freq LE u16, type (1 peak,2 LP,3 HP,4 LS,5 HS), gain (dB+10)*2, Q*1000 LE u16],
  disabled band freq 20001.
- Persist: `00 09` then `00 35 01`.
`.edevice` specs in `apps\engine\deviceSpecifications` are encrypted; not needed for the above.

## Sonar APO keeps routing after GG quits (observed, `vadprobe ... loop sweep`)
With GG, SteelSeriesSonar.exe and open-gg all stopped, a multi-tone played into "Sonar - Gaming" still reaches the
Arctis output with GG's last EQ (the "Custom" curve to ±0.1 dB); Media/Aux/Chat do the same with their last presets.
The Sonar APO classes (`{4B7758E3-…}` EFX on Game/Media/Aux, `{4B7758D2-…}` on Chat, all `{4B7758…}`) sit in each
virtual render endpoint's FX store as PKEY_FX_EndpointEffectClsid `{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},7`;
`Disable_SysFx = 1` does not stop them. Result before the fix: double audio, and open-gg presets inaudible.
Fix (`devices::detach_sonar_apo`): write GUID_NULL there through IPolicyConfig::SetPropertyValue (no admin needed),
hide/show the endpoint so audiodg rebuilds the pipeline, keep the old CLSIDs in state.json `apo_backup`, write them back
on quit or when SteelSeriesSonar.exe appears.

## VAD loopback gain (observed)
Loopback of "Sonar - Gaming", "- Media", "- Aux" returns −13.48 dB (×0.212) of what was played; "- Chat" and the
physical Arctis return 0 dB; all Windows endpoint volumes are 100 %. Not Windows ducking (that is −13.98 dB). Source
not found in Sonar's DB; Sonar's APO hid it by routing pre-attenuation. `audio::loopback_gain` measures it per endpoint
at worker start (−40 dBFS 997 Hz tone for 160 ms before our output starts) and compensates.
Music playing during that tone spoils the reading; it is then retried, and after three tries the nearer known loss
(0 or −13.48 dB) is used without keeping it.

## Hidden endpoints
GG disables its endpoints when it quits; Windows then plays apps routed there on the default device and keeps the route.
OpenGG does the same (`sys::show_sonar_endpoints`): all of them on quit, Chat/Media/Aux in Single EQ mode. Otherwise a
routed app plays into an endpoint nobody reads.
After both fixes: Flat = 0 ±0.4 dB below 5 kHz; Custom − Flat matches `ChainParams::response_db` within 0.3 dB.

## Sonar VAD driver package (for installing without GG)
`%ProgramFiles%\SteelSeries\GG\apps\sonar\driver\vad\`: `SteelSeries-Sonar-VAD.inf/.cat/.sys` (the device driver,
MEDIA class, hardware id `ROOT\VEN_SSGG&DEV_0001`, devnode `ROOT\MEDIA\0000`) and `SteelSeries-Sonar-VAD-Extension.inf`
(Extension class: adds the Game/Chat APO interfaces — the APO leak). OpenGG copies only the three device-driver files
to `%LOCALAPPDATA%\OpenGG\vad` and installs them like `devcon install` (SetupDiCreateDeviceInfo + DIF_REGISTERDEVICE +
UpdateDriverForPlugAndPlayDevices) from an elevated `open-gg-engine.exe --install-vad <inf>`. Not yet run on a PC
without the VAD.

## "Studio Voice" model search
No open, redistributable, real-time 48 kHz enhancement model heavier than DeepFilterNet3 was found: the known ones
(Resemble Enhance, VoiceFixer, MossFormer2_SE_48K, Miipher) are offline/non-causal and GPU-sized. "Studio voice" is
DeepFilterNet3 (`deep-filter-rt`, embedded model, ~11 MB, ~2% of a core) plus `dsp::voice::StudioVoice`.
