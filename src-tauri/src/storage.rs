use crate::{
    library,
    media::{error, Result},
};
use rusqlite::Connection;
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Serialize)]
pub struct Entry {
    pub id: i64,
    pub title: String,
    pub size: u64,
    pub pinned: bool,
    pub eligible: bool,
    pub reason: String,
    pub score: i64,
}
#[derive(Serialize)]
pub struct Storage {
    pub bytes: u64,
    pub limit: u64,
    pub entries: Vec<Entry>,
}

fn protected_file(root: &Path, file: &Path) -> Result<PathBuf> {
    let root = root
        .canonicalize()
        .map_err(|_| "Cache directory is unavailable")?;
    let metadata = file
        .symlink_metadata()
        .map_err(|_| "Cache file is unavailable")?;
    if metadata.is_symlink() || !metadata.is_file() {
        return Err("Cache entry is not a regular file".into());
    }
    let path = file
        .canonicalize()
        .map_err(|_| "Cache file is unavailable")?;
    if path.parent() != Some(root.as_path()) {
        return Err("Cache entry is outside managed storage".into());
    }
    Ok(path)
}

pub fn usage(db: &Connection, current: Option<i64>) -> Result<Storage> {
    let mut statement = db
        .prepare(
            "SELECT f.id,r.title,f.size,c.pinned,c.grace_until>unixepoch(),
      EXISTS(SELECT 1 FROM favourites WHERE recording_id=r.id),
      EXISTS(SELECT 1 FROM playlist_items WHERE file_id=f.id),
      (SELECT COUNT(*) FROM playback_history WHERE file_id=f.id),
      EXISTS(SELECT 1 FROM playback_history WHERE file_id=f.id AND played>=unixepoch()-604800)
      FROM cache_entries c JOIN audio_files f ON f.id=c.file_id JOIN tracks t ON t.id=f.track_id
      JOIN recordings r ON r.id=t.recording_id WHERE f.origin='managed'",
        )
        .map_err(error)?;
    let mut entries = statement
        .query_map([], |row| {
            let id = row.get(0)?;
            let pinned: bool = row.get(3)?;
            let grace: bool = row.get(4)?;
            let fav: bool = row.get(5)?;
            let in_list: bool = row.get(6)?;
            let plays: i64 = row.get(7)?;
            let recent: bool = row.get(8)?;
            let reason = if Some(id) == current {
                "Currently selected"
            } else if pinned {
                "Pinned for offline"
            } else if grace {
                "Grace period"
            } else {
                "Managed copy outside its grace period"
            };
            Ok(Entry {
                id,
                title: row.get(1)?,
                size: row.get::<_, i64>(2)? as u64,
                pinned,
                eligible: Some(id) != current && !pinned && !grace,
                reason: reason.into(),
                score: plays.min(30) * 3
                    + i64::from(recent) * 30
                    + i64::from(fav) * 40
                    + i64::from(in_list) * 20,
            })
        })
        .map_err(error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(error)?;
    entries.sort_by_key(|entry| (entry.score, entry.id));
    Ok(Storage {
        bytes: entries.iter().map(|entry| entry.size).sum(),
        limit: library::settings(db)?.cache_mb as u64 * 1024 * 1024,
        entries,
    })
}
pub fn cleanup(db: &Connection, root: &Path, current: Option<i64>, manual: bool) -> Result<usize> {
    let storage = usage(db, current)?;
    if !manual && storage.bytes < storage.limit * 95 / 100 {
        return Ok(0);
    }
    let target = if manual { 0 } else { storage.limit * 85 / 100 };
    let mut remaining = storage.bytes;
    let mut count = 0;
    for entry in storage.entries.iter().filter(|entry| entry.eligible) {
        if remaining <= target {
            break;
        }
        let file = library::get(db, entry.id)?;
        if let Ok(path) = protected_file(root, &file.path) {
            std::fs::remove_file(path).map_err(|_| "Could not remove a managed cache entry")?;
            db.execute("DELETE FROM audio_files WHERE id=?", [entry.id])
                .map_err(error)?;
            remaining = remaining.saturating_sub(entry.size);
            count += 1;
        }
    }
    Ok(count)
}

pub fn save_permanently(db: &mut Connection, id: i64) -> Result<()> {
    let track = library::get(db, id)?;
    if track.origin != "managed" {
        return Err("This track is already outside the managed cache".into());
    }
    let destination = library::settings(db)?
        .music_folder
        .ok_or("Choose a permanent music folder in Settings")?;
    let root = destination
        .canonicalize()
        .map_err(|_| "The permanent music folder is unavailable")?;
    let filename = track
        .path
        .file_name()
        .ok_or("The source file has no name")?;
    let destination = root.join(filename);
    let mut input = std::fs::File::open(&track.path).map_err(|_| "Cached file is unavailable")?;
    let mut output = std::fs::File::options()
        .create_new(true)
        .write(true)
        .open(&destination)
        .map_err(|_| "A file with that name already exists or the folder cannot be written")?;
    let result = (|| {
        std::io::copy(&mut input, &mut output).map_err(error)?;
        output.sync_all().map_err(error)?;
        library::index(db, &destination, "permanent")?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(destination);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_outside_and_symlinks() {
        let root =
            std::env::temp_dir().join(format!("aftertone-cache-test-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let good = root.join("entry");
        std::fs::write(&good, b"ok").unwrap();
        assert!(protected_file(&root, &good).is_ok());
        assert!(protected_file(
            &root,
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("Cargo.toml")
                .as_path()
        )
        .is_err());
        #[cfg(unix)]
        {
            let bad = root.join("link");
            std::os::unix::fs::symlink(&good, &bad).unwrap();
            assert!(protected_file(&root, &bad).is_err());
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
