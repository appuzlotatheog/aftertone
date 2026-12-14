use crate::{library, media};
use serde::Deserialize;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};
use walkdir::WalkDir;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Event {
    version: u8,
    kind: String,
    path: PathBuf,
}
fn parse(bytes: &[u8]) -> Option<Event> {
    if bytes.len() > 8192 {
        return None;
    }
    let event: Event = serde_json::from_slice(bytes).ok()?;
    (event.version == 1 && event.kind == "completed" && event.path.is_absolute()).then_some(event)
}
pub fn inbox(root: &Path) -> media::Result<PathBuf> {
    let dir = root.join("companion-v1");
    std::fs::create_dir_all(&dir).map_err(media::error)?;
    let metadata = dir.symlink_metadata().map_err(media::error)?;
    if !metadata.is_dir() || metadata.is_symlink() {
        return Err("Companion inbox must be a private directory".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))
            .map_err(media::error)?;
    }
    Ok(dir)
}

#[derive(Clone, Copy, PartialEq)]
struct FileStamp {
    size: u64,
    modified: SystemTime,
}
fn stamp(path: &Path) -> Option<FileStamp> {
    let meta = path.symlink_metadata().ok()?;
    meta.is_file().then(|| FileStamp {
        size: meta.len(),
        modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
    })
}
pub fn watch(db_path: PathBuf, inbox: PathBuf, updated: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let Ok(mut db) = library::open(&db_path) else {
            return;
        };
        let mut last_root = None;
        let mut files: HashMap<PathBuf, (FileStamp, bool)> = HashMap::new();
        loop {
            std::thread::sleep(Duration::from_secs(3));
            let root = library::settings(&db)
                .ok()
                .and_then(|settings| settings.watch_folder)
                .and_then(|root| root.canonicalize().ok());
            if last_root != root {
                files.clear();
                last_root = root.clone();
            }
            let Some(root) = root else { continue };
            let mut candidates: Vec<_> = WalkDir::new(&root)
                .follow_links(false)
                .max_depth(16)
                .into_iter()
                .filter_map(std::result::Result::ok)
                .filter(|entry| {
                    entry.file_type().is_file()
                        && media::supported_name(entry.path())
                        && !entry
                            .file_name()
                            .to_string_lossy()
                            .starts_with("INCOMPLETE")
                })
                .take(50_000)
                .map(walkdir::DirEntry::into_path)
                .collect();
            if let Ok(messages) = std::fs::read_dir(&inbox) {
                for message in messages.flatten().take(512) {
                    let path = message.path();
                    if path.extension().is_none_or(|ext| ext != "json")
                        || !message.file_type().is_ok_and(|t| t.is_file())
                    {
                        continue;
                    }
                    if let Some(event) = stamp(&path)
                        .filter(|stamp| stamp.size <= 8192)
                        .and_then(|_| std::fs::read(&path).ok())
                        .and_then(|bytes| parse(&bytes))
                    {
                        if let Ok(path) = event.path.canonicalize() {
                            if path.starts_with(&root)
                                && media::supported_name(&path)
                                && !event.path.is_symlink()
                            {
                                candidates.push(path);
                            }
                        }
                    }
                    let _ = std::fs::remove_file(path);
                }
            }
            candidates.sort_unstable();
            candidates.dedup();
            files.retain(|path, _| candidates.binary_search(path).is_ok());
            let mut changed = false;
            for path in candidates {
                let Some(current) = stamp(&path) else {
                    continue;
                };
                let Some(observed) = files.get_mut(&path) else {
                    files.insert(path, (current, false));
                    continue;
                };
                if observed.0 != current {
                    *observed = (current, false);
                    continue;
                }
                if observed.1
                    || current.size == 0
                    || current
                        .modified
                        .elapsed()
                        .ok()
                        .is_some_and(|age| age < Duration::from_secs(4))
                {
                    continue;
                }
                observed.1 = true;
                if media::verify(&path, || false).is_err() {
                    continue;
                }
                if let Ok(Some(id)) = library::index(&mut db, &path, "nicotine") {
                    if let Ok(track) = library::get(&db, id) {
                        if let Ok(transfer) = crate::providers::begin(&db, &track.title) {
                            let _ = crate::providers::finish(&db, transfer, "recognized", Some(id));
                        }
                    }
                    changed = true;
                }
            }
            if changed {
                updated();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_schema_and_version() {
        for invalid in [
            r#"{"version":2,"kind":"completed","path":"/a"}"#,
            r#"{"version":1,"kind":"download","path":"/a"}"#,
            r#"{"version":1,"kind":"completed","path":"a"}"#,
            r#"{"version":1,"kind":"completed","path":"/a","user":"x"}"#,
        ] {
            assert!(parse(invalid.as_bytes()).is_none());
        }
        #[cfg(unix)]
        assert!(parse(br#"{"version":1,"kind":"completed","path":"/a"}"#).is_some());
    }
}
