//! Update check against the GitHub releases API, through the curl.exe that ships with Windows 10+
//! (no HTTP stack in the engine). Only reads; installing is the user's click in the browser.
use ogg_core::ipc::UpdateInfo;
use std::os::windows::process::CommandExt;

const LATEST: &str = "https://api.github.com/repos/bentunadeyilim1234/open-gg/releases/latest";

/// "v1.2.3" -> [1, 2, 3]; anything after a '-' (pre-release) is ignored.
fn parse(v: &str) -> Vec<u32> {
    v.trim().trim_start_matches(['v', 'V']).split('-').next().unwrap_or("").split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

pub fn newer(remote: &str, local: &str) -> bool { parse(remote) > parse(local) }

/// The latest release if it is newer than this build. `OPENGG_UPDATE_URL` overrides the API URL
/// (curl also reads file:// URLs, which the tests of this feature use).
pub fn check() -> Option<UpdateInfo> {
    let url = std::env::var("OPENGG_UPDATE_URL").unwrap_or_else(|_| LATEST.into());
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("curl.exe")
        .args(["-sfL", "--max-time", "15", "-H", "Accept: application/vnd.github+json", "-A", "OpenGG-update-check", &url])
        .creation_flags(CREATE_NO_WINDOW).output().ok()?;
    if !out.status.success() { return None; }
    let j: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let version = j["tag_name"].as_str()?.trim_start_matches(['v', 'V']).to_string();
    if !newer(&version, env!("CARGO_PKG_VERSION")) { return None; }
    let asset_url = j["assets"].as_array().and_then(|a| a.iter().find_map(|x| x["browser_download_url"].as_str().filter(|u| u.ends_with(".zip")).map(String::from)));
    Some(UpdateInfo { version, notes: j["body"].as_str().unwrap_or("").to_string(), url: j["html_url"].as_str().unwrap_or("").to_string(), asset_url })
}

#[cfg(test)]
mod tests {
    use super::newer;
    #[test]
    fn compares_versions() {
        assert!(newer("v0.2.0", "0.1.9"));
        assert!(newer("1.0.0", "0.9"));
        assert!(newer("0.1.10", "0.1.9"));
        assert!(!newer("v0.1.0", "0.1.0"));
        assert!(!newer("0.1.0-beta", "0.1.0"));
        assert!(!newer("garbage", "0.1.0"));
    }
}
