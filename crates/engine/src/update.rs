//! Updates from GitHub releases, through the curl.exe and tar.exe that ship with Windows 10+
//! (no HTTP or zip code in the engine).
use ogg_core::ipc::UpdateInfo;
use std::os::windows::process::CommandExt;
use std::path::Path;

const LATEST: &str = "https://api.github.com/repos/bentunadeyilim1234/open-gg/releases/latest";
/// Only release assets of this repository are downloaded and installed.
const DOWNLOADS: &str = "https://github.com/bentunadeyilim1234/open-gg/releases/download/";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// "v1.2.3" -> [1, 2, 3]; anything after a '-' (pre-release) is ignored.
fn parse(v: &str) -> Vec<u32> {
    v.trim().trim_start_matches(['v', 'V']).split('-').next().unwrap_or("").split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

pub fn newer(remote: &str, local: &str) -> bool { parse(remote) > parse(local) }

fn run(exe: &str, args: &[&str]) -> Result<Vec<u8>, String> {
    // By full path: a bare name is looked up next to our exe first, often the Downloads folder.
    let path = Path::new(&std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join("System32").join(exe);
    let out = std::process::Command::new(path).args(args).creation_flags(CREATE_NO_WINDOW).output().map_err(|e| format!("{exe}: {e}"))?;
    if out.status.success() { Ok(out.stdout) } else { Err(format!("{exe} {}: {}", out.status, String::from_utf8_lossy(&out.stderr).trim())) }
}

/// The latest release if it is newer than `local`. `OPENGG_UPDATE_URL` overrides the API URL
/// (curl also reads file:// URLs).
pub fn check(local: &str) -> Result<Option<UpdateInfo>, String> {
    let url = std::env::var("OPENGG_UPDATE_URL").unwrap_or_else(|_| LATEST.into());
    let body = run("curl.exe", &["-sSfL", "--max-time", "15", "-H", "Accept: application/vnd.github+json", "-A", "OpenGG-update-check", &url])?;
    let j: serde_json::Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    let version = j["tag_name"].as_str().ok_or("no tag_name in the GitHub reply")?.trim_start_matches(['v', 'V']).to_string();
    if !newer(&version, local) { return Ok(None); }
    let asset_url = j["assets"].as_array().and_then(|a| a.iter().find_map(|x| x["browser_download_url"].as_str().filter(|u| u.ends_with(".zip")).map(String::from)));
    Ok(Some(UpdateInfo { version, notes: j["body"].as_str().unwrap_or("").to_string(), url: j["html_url"].as_str().unwrap_or("").to_string(), asset_url }))
}

/// Downloads the release zip and puts its files into `dir`. Files in use (the running exes) are renamed to
/// `*.old` first, which Windows allows; on any failure every file goes back as it was.
pub fn install(url: &str, dir: &Path) -> Result<(), String> {
    if !url.starts_with(DOWNLOADS) || !url.ends_with(".zip") { return Err(format!("refusing to install from {url}")); }
    let tmp = std::env::temp_dir().join(format!("opengg-update-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let r = (|| {
        let zip = tmp.join("update.zip");
        run("curl.exe", &["-sSfL", "--max-time", "300", "-A", "OpenGG-update", "-o", &zip.to_string_lossy(), url])?;
        run("tar.exe", &["-xf", &zip.to_string_lossy(), "-C", &tmp.to_string_lossy()])?;
        // The zip holds one folder (OpenGG-vX-windows-x64) with the files.
        let src = std::fs::read_dir(&tmp).map_err(|e| e.to_string())?.flatten().map(|e| e.path())
            .find(|p| p.join("open-gg-engine.exe").is_file()).ok_or("the download has no open-gg-engine.exe")?;
        replace(&src, dir)
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    r
}

fn replace(src: &Path, dir: &Path) -> Result<(), String> {
    let mut done: Vec<(std::path::PathBuf, bool)> = Vec::new(); // (installed file, an old one was kept)
    let undo = |done: &[(std::path::PathBuf, bool)]| for (dest, had_old) in done.iter().rev() {
        let _ = std::fs::remove_file(dest);
        if *had_old { let _ = std::fs::rename(old_name(dest), dest); }
    };
    for f in std::fs::read_dir(src).map_err(|e| e.to_string())?.flatten().filter(|f| f.path().is_file()) {
        let dest = dir.join(f.file_name());
        let had_old = dest.exists();
        let step = (|| {
            if had_old {
                let _ = std::fs::remove_file(old_name(&dest));
                std::fs::rename(&dest, old_name(&dest))?;
            }
            std::fs::copy(f.path(), &dest).map(|_| ())
        })();
        if let Err(e) = step {
            if had_old && !dest.exists() { let _ = std::fs::rename(old_name(&dest), &dest); }
            undo(&done);
            return Err(format!("{}: {e}", dest.display()));
        }
        done.push((dest, had_old));
    }
    Ok(())
}

fn old_name(p: &Path) -> std::path::PathBuf { let mut s = p.as_os_str().to_owned(); s.push(".old"); s.into() }

/// Removes the `*.old` files a previous update left (they were in use until that version quit).
pub fn cleanup(dir: &Path) {
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if f.path().extension().is_some_and(|e| e == "old") { let _ = std::fs::remove_file(f.path()); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compares_versions() {
        assert!(newer("v0.2.0", "0.1.9"));
        assert!(newer("1.0.0", "0.9"));
        assert!(newer("0.1.10", "0.1.9"));
        assert!(!newer("v0.1.0", "0.1.0"));
        assert!(!newer("0.1.0-beta", "0.1.0"));
        assert!(!newer("garbage", "0.1.0"));
    }

    #[test]
    fn replace_rolls_back_on_failure() {
        let base = std::env::temp_dir().join(format!("opengg-replace-test-{}", std::process::id()));
        let (src, dir) = (base.join("src"), base.join("dir"));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(src.join("a.txt"), "new").unwrap();
        std::fs::write(dir.join("a.txt"), "old").unwrap();
        replace(&src, &dir).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(dir.join("a.txt.old")).unwrap(), "old");
        cleanup(&dir);
        assert!(!dir.join("a.txt.old").exists());
        // A file that cannot be written (a directory is in the way) undoes the files before it.
        std::fs::write(src.join("b.txt"), "new").unwrap();
        std::fs::write(dir.join("a.txt"), "old").unwrap();
        std::fs::create_dir_all(dir.join("b.txt.old")).unwrap();
        std::fs::write(dir.join("b.txt"), "old").unwrap();
        std::fs::write(dir.join("b.txt.old").join("x"), "").unwrap();
        assert!(replace(&src, &dir).is_err());
        assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "old");
        assert_eq!(std::fs::read_to_string(dir.join("b.txt")).unwrap(), "old");
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// Smoke test against the real GitHub release: `cargo test -p ogg-engine -- --ignored github`.
    #[test]
    #[ignore]
    fn github_release_installs() {
        let u = check("0.0.1").unwrap().expect("a release newer than 0.0.1");
        let dir = std::env::temp_dir().join(format!("opengg-install-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("open-gg.exe"), "old").unwrap();
        install(u.asset_url.as_deref().expect("zip asset"), &dir).unwrap();
        assert!(std::fs::metadata(dir.join("open-gg.exe")).unwrap().len() > 1_000_000);
        assert!(dir.join("open-gg-engine.exe").is_file() && dir.join("LICENSE").is_file());
        assert!(dir.join("open-gg.exe.old").is_file());
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(install("https://example.com/x.zip", &dir).is_err());
        println!("installed v{}", u.version);
    }
}
