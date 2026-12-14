use crate::media::{self, error, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

#[derive(Clone, Serialize, Deserialize)]
pub struct Track {
    pub id: i64,
    pub recording: i64,
    pub album_id: i64,
    pub artist_id: i64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: f64,
    pub codec: String,
    pub rate: Option<u32>,
    pub depth: Option<u8>,
    pub channels: Option<u8>,
    pub favourite: bool,
    pub artwork: bool,
    #[serde(default)]
    pub remote_artwork: Option<String>,
    pub origin: String,
    pub added: i64,
    pub played: Option<i64>,
    #[serde(skip)]
    pub path: PathBuf,
    #[serde(skip)]
    pub stream: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub onboarded: bool,
    pub theme: String,
    pub quality: String,
    pub strict: bool,
    pub custom_rate: u32,
    pub custom_depth: u8,
    pub behaviour: String,
    pub direct: bool,
    pub device: Option<String>,
    pub music_folder: Option<PathBuf>,
    pub watch_folder: Option<PathBuf>,
    pub cache_mb: u32,
    pub grace_hours: u32,
    pub auto_cache: bool,
    pub metered: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            onboarded: false,
            theme: "dark".into(),
            quality: "any".into(),
            strict: false,
            custom_rate: 96_000,
            custom_depth: 24,
            behaviour: "local".into(),
            direct: false,
            device: None,
            music_folder: None,
            watch_folder: None,
            cache_mb: 2048,
            grace_hours: 24,
            auto_cache: true,
            metered: false,
        }
    }
}

#[derive(Serialize)]
pub struct Playlist {
    pub id: i64,
    pub name: String,
    pub items: Vec<i64>,
}
#[derive(Serialize)]
pub struct Snapshot {
    pub tracks: Vec<Track>,
    pub playlists: Vec<Playlist>,
    pub settings: Settings,
}

pub fn open(path: &Path) -> Result<Connection> {
    let mut db = Connection::open(path).map_err(error)?;
    db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA busy_timeout=5000;")
        .map_err(error)?;
    let version: u32 = db
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(error)?;
    let migrations = [
        include_str!("../migrations/001.sql"),
        include_str!("../migrations/002.sql"),
        include_str!("../migrations/003.sql"),
    ];
    if version as usize > migrations.len() {
        return Err("This library was created with a newer version".into());
    }
    if (version as usize) < migrations.len() {
        let transaction = db.transaction().map_err(error)?;
        for migration in &migrations[version as usize..] {
            transaction.execute_batch(migration).map_err(error)?;
        }
        transaction.commit().map_err(error)?;
    }
    Ok(db)
}

const SELECT: &str = "SELECT f.id,r.id,a.id,ar.id,r.title,ar.name,a.title,p.duration,p.codec,p.sample_rate,
  p.bit_depth,p.channels,EXISTS(SELECT 1 FROM favourites WHERE recording_id=r.id),
  EXISTS(SELECT 1 FROM artwork_cache WHERE track_id=t.id),f.origin,f.added,
  (SELECT max(played) FROM playback_history WHERE file_id=f.id),f.path
  FROM audio_files f JOIN audio_properties p ON p.file_id=f.id JOIN tracks t ON t.id=f.track_id
  JOIN recordings r ON r.id=t.recording_id JOIN albums a ON a.id=t.album_id JOIN artists ar ON ar.id=r.artist_id";

fn track(row: &rusqlite::Row<'_>) -> rusqlite::Result<Track> {
    Ok(Track {
        id: row.get(0)?,
        recording: row.get(1)?,
        album_id: row.get(2)?,
        artist_id: row.get(3)?,
        title: row.get(4)?,
        artist: row.get(5)?,
        album: row.get(6)?,
        duration: row.get(7)?,
        codec: row.get(8)?,
        rate: row.get(9)?,
        depth: row.get(10)?,
        channels: row.get(11)?,
        favourite: row.get(12)?,
        artwork: row.get(13)?,
        remote_artwork: None,
        origin: row.get(14)?,
        added: row.get(15)?,
        played: row.get(16)?,
        path: PathBuf::from(row.get::<_, String>(17)?),
        stream: None,
    })
}
pub fn get(db: &Connection, id: i64) -> Result<Track> {
    db.query_row(&format!("{SELECT} WHERE f.id=?"), [id], track)
        .map_err(|_| "Track is unavailable".into())
}
pub fn variants(db: &Connection, track: &Track) -> Result<Vec<Track>> {
    let mut statement = db
        .prepare(&format!("{SELECT} WHERE r.id=? AND a.id=?"))
        .map_err(error)?;
    let rows = statement
        .query_map(params![track.recording, track.album_id], self::track)
        .map_err(error)?;
    rows.collect::<rusqlite::Result<_>>().map_err(error)
}

pub fn settings(db: &Connection) -> Result<Settings> {
    let data: Option<String> = db
        .query_row(
            "SELECT value FROM application_settings WHERE id=1",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(error)?;
    data.map(|value| serde_json::from_str(&value).map_err(error))
        .unwrap_or_else(|| Ok(Settings::default()))
}
pub fn save_settings(db: &Connection, settings: &Settings) -> Result<()> {
    if !["dark", "light"].contains(&settings.theme.as_str())
        || !["any", "cd", "24", "hires", "highest", "custom"].contains(&settings.quality.as_str())
        || !["local", "instant", "wait"].contains(&settings.behaviour.as_str())
        || !(64..=1_048_576).contains(&settings.cache_mb)
        || settings.grace_hours > 720
        || !(8_000..=384_000).contains(&settings.custom_rate)
        || ![16, 24, 32].contains(&settings.custom_depth)
    {
        return Err("Check the settings values and try again".into());
    }
    db.execute(
        "INSERT OR REPLACE INTO application_settings VALUES(1,?)",
        [serde_json::to_string(settings).map_err(error)?],
    )
    .map_err(error)?;
    Ok(())
}
pub fn snapshot(db: &Connection) -> Result<Snapshot> {
    let mut statement = db
        .prepare(&format!(
            "{SELECT} ORDER BY a.title COLLATE NOCASE,t.disc,t.number,r.title LIMIT 50000"
        ))
        .map_err(error)?;
    let tracks = statement
        .query_map([], track)
        .map_err(error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(error)?;
    let mut statement = db
        .prepare("SELECT id,name FROM playlists ORDER BY id")
        .map_err(error)?;
    let mut playlists = statement
        .query_map([], |row| {
            Ok(Playlist {
                id: row.get(0)?,
                name: row.get(1)?,
                items: Vec::new(),
            })
        })
        .map_err(error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(error)?;
    let mut items = db
        .prepare("SELECT file_id FROM playlist_items WHERE playlist_id=? ORDER BY id")
        .map_err(error)?;
    for playlist in &mut playlists {
        playlist.items = items
            .query_map([playlist.id], |row| row.get(0))
            .map_err(error)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(error)?;
    }
    Ok(Snapshot {
        tracks,
        playlists,
        settings: settings(db)?,
    })
}

pub fn index(db: &mut Connection, path: &Path, origin: &str) -> Result<Option<i64>> {
    let path = path
        .canonicalize()
        .map_err(|_| "File is unavailable".to_string())?;
    let key = path.to_str().ok_or("Unsupported file path")?;
    let meta = path
        .metadata()
        .map_err(|_| "File is unavailable".to_string())?;
    if !meta.is_file() || meta.len() > 2 * 1024 * 1024 * 1024 {
        return Err("Unsupported file size".into());
    }
    let modified = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|time| time.as_millis() as i64)
        .unwrap_or(0);
    let prior: Option<i64> = db
        .query_row(
            "SELECT id FROM audio_files WHERE path=? AND modified=? AND size=?",
            params![key, modified, meta.len() as i64],
            |row| row.get(0),
        )
        .optional()
        .map_err(error)?;
    if prior.is_some() {
        return Ok(None);
    }
    let media = media::inspect(&path).map_err(|_| "Could not validate audio".to_string())?;
    let grace = if origin == "managed" {
        Some(settings(db)?.grace_hours * 3600)
    } else {
        None
    };
    let tx = db.transaction().map_err(error)?;
    let artist = |name: &str| -> rusqlite::Result<i64> {
        tx.execute("INSERT OR IGNORE INTO artists(name) VALUES(?)", [name])?;
        tx.query_row("SELECT id FROM artists WHERE name=?", [name], |row| {
            row.get(0)
        })
    };
    let artist_id = artist(&media.artist).map_err(error)?;
    let album_artist = artist(&media.album_artist).map_err(error)?;
    tx.execute(
        "INSERT OR IGNORE INTO albums(artist_id,title) VALUES(?,?)",
        params![album_artist, media.album],
    )
    .map_err(error)?;
    let album_id: i64 = tx
        .query_row(
            "SELECT id FROM albums WHERE artist_id=? AND title=?",
            params![album_artist, media.album],
            |row| row.get(0),
        )
        .map_err(error)?;
    let identity = media.identity();
    tx.execute(
        "INSERT OR IGNORE INTO recordings(artist_id,title,identity) VALUES(?,?,?)",
        params![artist_id, media.title, identity],
    )
    .map_err(error)?;
    let rec: i64 = tx
        .query_row(
            "SELECT id FROM recordings WHERE identity=?",
            [identity],
            |row| row.get(0),
        )
        .map_err(error)?;
    tx.execute(
        "INSERT OR IGNORE INTO tracks(recording_id,album_id,disc,number) VALUES(?,?,?,?)",
        params![rec, album_id, media.disc, media.number],
    )
    .map_err(error)?;
    let track: i64 = tx
        .query_row(
            "SELECT id FROM tracks WHERE recording_id=? AND album_id=?",
            params![rec, album_id],
            |row| row.get(0),
        )
        .map_err(error)?;
    let file: i64 = tx.query_row("INSERT INTO audio_files(track_id,path,size,modified,origin) VALUES(?,?,?,?,?) ON CONFLICT(path) DO UPDATE SET
        track_id=excluded.track_id,size=excluded.size,modified=excluded.modified RETURNING id",
        params![track,key,meta.len() as i64,modified,origin], |row| row.get(0)).map_err(error)?;
    tx.execute(
        "INSERT OR REPLACE INTO audio_properties VALUES(?,?,?,?,?,?)",
        params![
            file,
            media.codec,
            media.duration,
            media.rate,
            media.depth,
            media.channels
        ],
    )
    .map_err(error)?;
    if let Some(image) = media.art {
        tx.execute(
            "INSERT OR REPLACE INTO artwork_cache VALUES(?,?)",
            params![track, image],
        )
        .map_err(error)?;
    }
    if let Some(grace) = grace {
        tx.execute(
            "INSERT OR IGNORE INTO cache_entries(file_id, grace_until) VALUES(?, unixepoch()+?)",
            params![file, grace],
        )
        .map_err(error)?;
    }
    tx.commit().map_err(error)?;
    Ok(Some(file))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migration_and_duplicate_import() {
        let mut db = open(Path::new(":memory:")).unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/audio/atlas.flac");
        assert!(index(&mut db, &fixture, "import").unwrap().is_some());
        assert!(index(&mut db, &fixture, "import").unwrap().is_none());
        assert_eq!(snapshot(&db).unwrap().tracks.len(), 1);
        assert!(!settings(&db).unwrap().onboarded);
    }
    #[test]
    #[ignore = "synthetic 25,000 track performance check"]
    fn synthetic_library_snapshot() {
        let db = open(Path::new(":memory:")).unwrap();
        db.execute_batch("INSERT INTO artists VALUES(1,'Synthetic artist');
            INSERT INTO albums VALUES(1,1,'Synthetic album');
            WITH RECURSIVE series(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM series WHERE n<25000)
            INSERT INTO recordings SELECT n,1,'Synthetic track '||n,'test:'||n FROM series;
            INSERT INTO tracks SELECT id,id,1,1,id FROM recordings;
            INSERT INTO audio_files(id,track_id,path,size,modified,origin) SELECT id,id,'/fictional/'||id,10000,0,'import' FROM tracks;
            INSERT INTO audio_properties SELECT id,'FLAC',200,96000,24,2 FROM audio_files;").unwrap();
        let start = std::time::Instant::now();
        let result = snapshot(&db).unwrap();
        let bytes = serde_json::to_vec(&result).unwrap().len();
        assert_eq!(result.tracks.len(), 25000);
        println!(
            "25,000 track snapshot and serialization: {:?}, {} bytes",
            start.elapsed(),
            bytes
        );
    }
}
