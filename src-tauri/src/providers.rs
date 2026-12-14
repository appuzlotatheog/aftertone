use crate::{
    library,
    media::{self, error, Result},
};
use reqwest::{blocking::Client, Url};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    time::{Duration, Instant},
};

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Recording {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub url: String,
    pub stream_url: Option<String>,
    pub duration: Option<f64>,
}
#[derive(Serialize)]
pub struct Capabilities {
    pub catalogue: bool,
    pub acquisition: bool,
    pub playback: bool,
    pub lyrics: bool,
    pub observation: bool,
}
pub trait CatalogueProvider {
    fn catalogue(&self, url: &str) -> Result<Vec<Recording>>;
}
pub struct Http;
impl Http {
    fn client() -> Result<Client> {
        Client::builder()
            .timeout(Duration::from_secs(600))
            .connect_timeout(Duration::from_secs(6))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| "Could not create HTTP client".into())
    }
    pub fn url(raw: &str) -> Result<Url> {
        if raw.len() > 2048 {
            return Err("URL is too long".into());
        }
        let url = Url::parse(raw).map_err(|_| "Enter a valid HTTPS URL or local HTTP URL")?;
        let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
        if !(url.scheme() == "https" || local && url.scheme() == "http")
            || url.host().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
            || url.query().is_some()
        {
            return Err(
                "Use HTTPS or local HTTP without credentials, query parameters, or fragments"
                    .into(),
            );
        }
        Ok(url)
    }
    pub fn capabilities() -> Capabilities {
        Capabilities {
            catalogue: true,
            acquisition: true,
            playback: true,
            lyrics: false,
            observation: true,
        }
    }
}
impl CatalogueProvider for Http {
    fn catalogue(&self, url: &str) -> Result<Vec<Recording>> {
        let response = Self::client()?
            .get(Self::url(url)?)
            .timeout(Duration::from_secs(12))
            .send()
            .and_then(|res| res.error_for_status())
            .map_err(|_| "Catalogue server is unavailable")?;
        let mut data = Vec::new();
        response
            .take(512 * 1024 + 1)
            .read_to_end(&mut data)
            .map_err(|_| "Could not read catalogue")?;
        if data.len() > 512 * 1024 {
            return Err("Catalogue is too large".into());
        }
        let list: Vec<Recording> = serde_json::from_slice(&data)
            .map_err(|_| "Catalogue JSON does not match the expected schema")?;
        if list.len() > 2500
            || list.iter().any(|r| {
                r.title.len() > 256
                    || r.artist.len() > 256
                    || r.album.len() > 256
                    || Self::url(&r.url).is_err()
                    || r.stream_url
                        .as_ref()
                        .is_some_and(|url| Self::url(url).is_err())
                    || r.duration
                        .is_some_and(|seconds| !(0.05..=86_400.0).contains(&seconds))
                    || (r.stream_url.is_some() && r.duration.is_none())
            })
        {
            return Err("Catalogue contains unsupported entries".into());
        }
        Ok(list)
    }
}
#[derive(Serialize)]
pub struct Transfer {
    pub id: i64,
    pub title: String,
    pub state: String,
    pub bytes: u64,
    pub total: Option<u64>,
    pub file: Option<i64>,
    pub rate: Option<u64>,
}
pub fn list(db: &Connection) -> Result<Vec<Transfer>> {
    let mut statement = db
        .prepare(
            "SELECT id,title,state,bytes,total,file_id,bytes_per_second FROM transfers ORDER BY id DESC LIMIT 300",
        )
        .map_err(error)?;
    let result = statement
        .query_map([], |row| {
            Ok(Transfer {
                id: row.get(0)?,
                title: row.get(1)?,
                state: row.get(2)?,
                bytes: row.get::<_, i64>(3)? as u64,
                total: row.get::<_, Option<i64>>(4)?.map(|n| n as u64),
                file: row.get(5)?,
                rate: row.get::<_, Option<i64>>(6)?.map(|n| n as u64),
            })
        })
        .map_err(error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(error)?;
    Ok(result)
}
pub fn begin(db: &Connection, title: &str) -> Result<i64> {
    if title.trim().is_empty() || title.len() > 256 {
        return Err("Enter a track name up to 256 bytes".into());
    }
    db.execute(
        "INSERT INTO transfers(title,state) VALUES(?,'starting')",
        [title],
    )
    .map_err(error)?;
    Ok(db.last_insert_rowid())
}
pub fn finish(db: &Connection, id: i64, state: &str, file: Option<i64>) -> Result<()> {
    db.execute(
        "UPDATE transfers SET state=?,file_id=? WHERE id=?",
        params![state, file, id],
    )
    .map_err(error)?;
    Ok(())
}
pub fn progress(db: &Connection, id: i64, bytes: u64, total: Option<u64>) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;
    let _ = db.execute(
        "UPDATE transfers SET state='downloading',bytes=?1,total=?2,observed_ms=?3,
         bytes_per_second=CASE WHEN observed_ms IS NULL OR ?3-observed_ms<70 THEN bytes_per_second
         ELSE CAST(COALESCE(bytes_per_second,1000*(?1-bytes)/(?3-observed_ms))*0.75+
                   (1000*(?1-bytes)/(?3-observed_ms))*0.25 AS INTEGER) END WHERE id=?4",
        params![bytes as i64, total.map(|n| n as i64), now, id],
    );
}

#[cfg(unix)]
fn available_storage(root: &Path) -> u64 {
    rustix::fs::statvfs(root)
        .map(|stat| stat.f_bavail.saturating_mul(stat.f_frsize))
        .unwrap_or(0)
        .saturating_sub(64 * 1024 * 1024)
}
#[cfg(not(unix))]
fn available_storage(_root: &Path) -> u64 {
    u64::MAX
}

pub fn acquire(
    db: &mut Connection,
    root: &Path,
    id: i64,
    raw: &str,
    cancel: &AtomicBool,
) -> Result<i64> {
    let url = Http::url(raw)?;
    let limit = (library::settings(db)?.cache_mb as u64 * 1024 * 1024).min(1024 * 1024 * 1024);
    let occupied:i64=db.query_row("SELECT COALESCE(sum(f.size),0) FROM cache_entries c JOIN audio_files f ON f.id=c.file_id",[],|row|row.get(0)).map_err(error)?;
    let budget = limit
        .saturating_sub(occupied as u64)
        .min(available_storage(root));

    if budget == 0 {
        return Err("Managed storage is full".into());
    }
    let part = root.join(format!("transfer-{id}.part"));
    let result = (|| {
        let client = Http::client()?;
        let mut response = None;
        for attempt in 0..3 {
            if cancel.load(Relaxed) {
                return Err("Cancelled".into());
            }
            match client.get(url.clone()).send() {
                Ok(res) if res.status().is_success() => {
                    response = Some(res);
                    break;
                }
                Ok(res) if !res.status().is_server_error() => {
                    return Err("The server rejected the download".into())
                }
                _ if attempt < 2 => std::thread::sleep(Duration::from_millis(200_u64 << attempt)),
                _ => {}
            }
        }
        let mut response = response.ok_or("The music server is unavailable")?;
        let total = response.content_length();
        if total.is_some_and(|size| size > budget) {
            return Err("The file exceeds available cache space".into());
        }
        let mut out = std::fs::File::options()
            .create_new(true)
            .write(true)
            .open(&part)
            .map_err(|_| "Could not allocate a download file")?;
        let mut last = Instant::now();
        let mut bytes = 0_u64;
        let mut buffer = [0; 65_536];
        loop {
            if cancel.load(Relaxed) {
                return Err("Cancelled".into());
            }
            let count = response
                .read(&mut buffer)
                .map_err(|_| "Download interrupted")?;
            if count == 0 {
                break;
            }
            bytes += count as u64;
            if bytes > budget {
                return Err("The file exceeds available cache space".into());
            }
            out.write_all(&buffer[..count])
                .map_err(|_| "Could not write the download")?;
            if last.elapsed() >= Duration::from_millis(220) {
                progress(db, id, bytes, total);
                last = Instant::now();
            }
        }
        if total.is_some_and(|size| size != bytes) {
            return Err("Transfer length did not match".into());
        }
        progress(db, id, bytes, total);
        out.sync_all().map_err(|_| "Could not save the download")?;
        drop(out);
        media::verify(&part, || cancel.load(Relaxed))?;
        let parsed =
            media::inspect(&part).map_err(|_| "The downloaded file failed audio validation")?;
        let ext = match parsed.codec.as_str() {
            "FLAC" => "flac",
            "WAV" => "wav",
            "MP3" => "mp3",
            "AAC" => "aac",
            "MP4 audio" | "ALAC" => "m4a",
            "Vorbis" => "ogg",
            _ => return Err("Unsupported download codec".into()),
        };
        if cancel.load(Relaxed) {
            return Err("Cancelled".into());
        }
        let target = root.join(format!("track-{id}.{ext}"));
        std::fs::rename(&part, &target).map_err(|_| "Could not finalize the download")?;
        match library::index(db, &target, "managed") {
            Ok(Some(file)) => Ok(file),
            _ => {
                let _ = std::fs::remove_file(target);
                Err("Could not index the completed download".into())
            }
        }
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(part);
    }
    result
}
pub fn recover(db: &Connection, root: &Path) -> Result<()> {
    db.execute(
        "UPDATE transfers SET state='interrupted' WHERE state IN ('starting','downloading')",
        [],
    )
    .map_err(error)?;
    if let Ok(files) = std::fs::read_dir(root) {
        for file in files.flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            if name
                .strip_prefix("transfer-")
                .and_then(|n| n.strip_suffix(".part"))
                .is_some_and(|n| n.parse::<i64>().is_ok())
                && file.file_type().is_ok_and(|kind| kind.is_file())
            {
                let _ = std::fs::remove_file(file.path());
            }
        }
    }
    Ok(())
}
pub fn cache_dir(data: &Path) -> Result<PathBuf> {
    let path = data.join("managed-audio");
    std::fs::create_dir_all(&path).map_err(error)?;
    if path.symlink_metadata().map_err(error)?.is_symlink() {
        return Err("Managed directory cannot be a symlink".into());
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_credentialed_and_insecure_urls() {
        for url in [
            "file:///tmp/audio",
            "https://name:password@example.org/track",
            "http://example.org/track",
            "https://example.org/track?k=secret",
        ] {
            assert!(Http::url(url).is_err());
        }
        assert!(Http::url("http://127.0.0.1:8000/catalog.json").is_ok());
    }
    #[test]
    fn provider_failure_surfaces_without_network() {
        assert!(Http.catalogue("file:///bad").is_err());
    }
    #[test]
    fn restart_recovers_only_managed_partial_names() {
        let root = std::env::temp_dir().join(format!("aftertone-recovery-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let db = library::open(Path::new(":memory:")).unwrap();
        let id = begin(&db, "Test track").unwrap();
        let partial = root.join(format!("transfer-{id}.part"));
        let external = root.join("original.part");
        std::fs::write(&partial, b"incomplete").unwrap();
        std::fs::write(&external, b"keep me").unwrap();
        recover(&db, &root).unwrap();
        assert_eq!(list(&db).unwrap()[0].state, "interrupted");
        assert!(!partial.exists());
        assert!(external.is_file());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "requires a private loopback listener"]
    fn authorized_catalogue_range_and_download() {
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let server_url = endpoint.clone();
        let root = std::env::temp_dir().join(format!("aftertone-http-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let audio = std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/audio/pale-current.flac"),
        )
        .unwrap();
        let size = audio.len();
        let server = std::thread::spawn(move || {
            for _ in 0..3 {
                let (mut connection, _) = listener.accept().unwrap();
                let mut request = Vec::new();
                loop {
                    let mut byte = [0_u8; 1];
                    if connection.read(&mut byte).unwrap() == 0 {
                        break;
                    }
                    request.push(byte[0]);
                    if request.ends_with(b"\r\n\r\n") {
                        break;
                    }
                }
                let request = String::from_utf8(request).unwrap().to_ascii_lowercase();
                let (status, content, extra) = if request.starts_with("get /catalogue ") {
                    ("200 OK",serde_json::json!([{"title":"Pale Current","artist":"Kite Season","album":"Pale Current",
                        "url":format!("{server_url}/audio"),"stream_url":format!("{server_url}/audio"),"duration":8}]).to_string().into_bytes(),String::new())
                } else if request.contains("range: bytes=0-") {
                    (
                        "206 Partial Content",
                        audio.clone(),
                        format!("Content-Range: bytes 0-{}/{size}\r\n", size - 1),
                    )
                } else {
                    ("200 OK", audio.clone(), String::new())
                };
                write!(
                    connection,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n",
                    content.len()
                )
                .unwrap();
                connection.write_all(&content).unwrap();
            }
        });
        let items = Http.catalogue(&format!("{endpoint}/catalogue")).unwrap();
        assert_eq!(items[0].title, "Pale Current");
        let mut stream =
            crate::http_audio::RangeAudio::open(items[0].stream_url.as_ref().unwrap()).unwrap();
        let mut magic = [0; 4];
        stream.read_exact(&mut magic).unwrap();
        assert_eq!(&magic, b"fLaC");
        let mut db = library::open(Path::new(":memory:")).unwrap();
        let id = begin(&db, &items[0].title).unwrap();
        let file = acquire(&mut db, &root, id, &items[0].url, &AtomicBool::new(false)).unwrap();
        assert_eq!(library::get(&db, file).unwrap().codec, "FLAC");
        std::fs::remove_dir_all(root).unwrap();
        server.join().unwrap();
    }
}
