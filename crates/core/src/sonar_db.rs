//! Read-only import from SteelSeries Sonar's SQLite database. We never write to it.
use crate::{Channel, Preset, PresetData};
use rusqlite::{Connection, OpenFlags};
use std::path::{Path, PathBuf};

pub fn default_path() -> PathBuf {
    let pd = std::env::var_os("ProgramData").unwrap_or_else(|| "C:\\ProgramData".into());
    Path::new(&pd).join("SteelSeries\\GG\\apps\\sonar\\db\\database.db")
}

pub struct SonarImport {
    pub presets: Vec<Preset>,
    /// Preset id Sonar had selected per channel.
    pub selected: Vec<(Channel, String)>,
    /// Rows whose JSON did not parse (id, error).
    pub skipped: Vec<(String, String)>,
}

pub fn import(path: &Path) -> rusqlite::Result<SonarImport> {
    // Sonar keeps the file open; read-only open avoids taking a write lock.
    let c = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    let mut presets = Vec::new();
    let mut skipped = Vec::new();
    let mut st = c.prepare("SELECT id, name, vad, data, is_favorite FROM configs ORDER BY vad, name")?;
    let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?, r.get::<_, bool>(4)?)))?;
    for row in rows {
        let (id, name, vad, data, favorite) = row?;
        let Some(channel) = Channel::from_vad(vad) else { continue };
        match serde_json::from_str::<PresetData>(&data) {
            Ok(data) => presets.push(Preset { id, name, channel, favorite, data }),
            Err(e) => skipped.push((id, e.to_string())),
        }
    }
    let mut st = c.prepare("SELECT vad, config_id FROM selected_config")?;
    let selected = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
        .filter_map(|r| r.ok().and_then(|(v, id)| Some((Channel::from_vad(v)?, id))))
        .collect();
    Ok(SonarImport { presets, selected, skipped })
}

/// Imports from a temporary copy (Sonar may hold the file open), with the newest changes: while GG runs they
/// can still be in the write-ahead log next to the database.
pub fn import_copy(path: &Path) -> Result<SonarImport, String> {
    let with = |p: &Path, end: &str| { let mut s = p.as_os_str().to_owned(); s.push(end); PathBuf::from(s) };
    let tmp = std::env::temp_dir().join(format!("open-gg-sonar-import-{}.db", crate::new_id()));
    // The log first: if GG merges it in between, the database copy already has the same changes.
    let wal = with(path, "-wal");
    let r = if wal.exists() { std::fs::copy(&wal, with(&tmp, "-wal")).map(|_| ()) } else { Ok(()) }
        .and_then(|()| std::fs::copy(path, &tmp)).map_err(|e| e.to_string())
        .and_then(|_| import(&tmp).map_err(|e| e.to_string()));
    for end in ["", "-wal", "-shm"] { let _ = std::fs::remove_file(with(&tmp, end)); }
    r
}

#[cfg(test)]
mod tests {
    #[test]
    fn copy_includes_changes_still_in_the_write_ahead_log() {
        let src = std::env::temp_dir().join(format!("ogg-wal-test-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&src);
        let c = rusqlite::Connection::open(&src).unwrap();
        c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;
            CREATE TABLE configs(id TEXT, name TEXT, vad INTEGER, data TEXT, is_favorite INTEGER); CREATE TABLE selected_config(vad INTEGER, config_id TEXT);
            INSERT INTO configs VALUES('a','Good',1,'{}',0),('b','Bad',1,'nope',0);").unwrap();
        let imp = super::import_copy(&src).unwrap();
        assert_eq!((imp.presets.len(), imp.skipped.len()), (1, 1));
        drop(c);
        let _ = std::fs::remove_file(&src);
    }

    /// Runs against the real Sonar DB when present (copied first so Sonar's lock never matters).
    #[test]
    fn imports_installed_sonar_db_losslessly() {
        let src = super::default_path();
        if !src.exists() { return; }
        let tmp = std::env::temp_dir().join("ogg-sonar-test.db");
        std::fs::copy(&src, &tmp).unwrap();
        let imp = super::import(&tmp).unwrap();
        assert!(imp.skipped.is_empty(), "{:?}", imp.skipped);
        assert!(!imp.presets.is_empty());
        // Every row re-serializes to the same JSON value Sonar stored.
        let c = rusqlite::Connection::open(&tmp).unwrap();
        for p in &imp.presets {
            let raw: String = c.query_row("SELECT data FROM configs WHERE id=?1", [&p.id], |r| r.get(0)).unwrap();
            let a: serde_json::Value = serde_json::from_str(&raw).unwrap();
            assert!(crate::json_eq(&serde_json::to_value(&p.data).unwrap(), &a), "preset {}", p.name);
        }
        let _ = std::fs::remove_file(tmp);
    }
}
