use crate::{
    audio::{self, Engine, Message, Phase, Playback},
    companion,
    library::{self, Settings, Snapshot},
    media::{self, error, Result},
    providers::{self, CatalogueProvider, Http},
    storage, transition,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        Arc, Mutex,
    },
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, State};
use walkdir::WalkDir;

type SearchJob = (String, Box<dyn FnOnce() + Send>);

struct App {
    db: PathBuf,
    soulseek: crate::soulseek::Soulseek,
    play_intent: AtomicU64,
    playback_selection: Mutex<()>,
    soulseek_play: Mutex<Option<(String, u64)>>,
    cache: PathBuf,
    inbox: PathBuf,
    engine: Engine,
    next_session: AtomicU64,
    transfers: Mutex<HashMap<i64, Arc<AtomicBool>>>,
    scanning: AtomicBool,
    fixture: Option<PathBuf>,
    online: Arc<crate::online::Online>,
    online_recorded_session: AtomicU64,
    online_searches: Mutex<HashMap<String, SearchJob>>,
}
impl App {
    fn connection(&self) -> Result<Connection> {
        library::open(&self.db)
    }
}
type Shared = Arc<App>;

#[derive(Serialize)]
struct Diagnostics {
    version: &'static str,
    os: &'static str,
    fixtures: bool,
    provider: providers::Capabilities,
}
#[tauri::command]
fn diagnostics(state: State<'_, Shared>) -> Diagnostics {
    Diagnostics {
        version: env!("CARGO_PKG_VERSION"),
        os: std::env::consts::OS,
        fixtures: state.fixture.is_some(),
        provider: Http::capabilities(),
    }
}

#[tauri::command]
async fn snapshot(state: State<'_, Shared>) -> Result<Snapshot> {
    let app = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || library::snapshot(&app.connection()?))
        .await
        .map_err(error)?
}
#[tauri::command]
fn playback(state: State<'_, Shared>) -> Playback {
    state.engine.state()
}
#[tauri::command]
async fn devices() -> Result<Vec<audio::DeviceInfo>> {
    tauri::async_runtime::spawn_blocking(audio::devices)
        .await
        .map_err(error)
}
#[tauri::command]
async fn folders() -> Result<Option<PathBuf>> {
    Ok(rfd::AsyncFileDialog::new()
        .set_title("Choose a music folder")
        .pick_folder()
        .await
        .map(|path| path.path().to_owned()))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ImportResult {
    added: usize,
    ignored: usize,
}
fn scan(app: &App, path: &Path, origin: &str) -> Result<ImportResult> {
    let path = path
        .canonicalize()
        .map_err(|_| "The folder is unavailable")?;
    if !path.is_dir() {
        return Err("Choose a music directory".into());
    }
    let mut db = app.connection()?;
    let mut result = ImportResult {
        added: 0,
        ignored: 0,
    };
    for entry in WalkDir::new(path)
        .max_depth(24)
        .follow_links(false)
        .into_iter()
        .filter_map(std::result::Result::ok)
        .filter(|entry| entry.file_type().is_file() && media::supported_name(entry.path()))
        .take(50_000)
    {
        match library::index(&mut db, entry.path(), origin) {
            Ok(Some(_)) => result.added += 1,
            Ok(None) => {}
            Err(_) => result.ignored += 1,
        }
    }
    Ok(result)
}
#[tauri::command]
async fn import_folder(
    state: State<'_, Shared>,
    handle: AppHandle,
) -> Result<Option<ImportResult>> {
    let Some(path) = folders().await? else {
        return Ok(None);
    };
    let app = state.inner().clone();
    if app.scanning.swap(true, Relaxed) {
        return Err("A library scan is already running".into());
    }
    let result = tauri::async_runtime::spawn_blocking(move || {
        let result = scan(&app, &path, "import");
        app.scanning.store(false, Relaxed);
        result
    })
    .await
    .map_err(error)??;
    let _ = handle.emit("library-changed", ());
    Ok(Some(result))
}
#[tauri::command]
fn save_settings(state: State<'_, Shared>, settings: Settings) -> Result<()> {
    let db = state.connection()?;
    let before = library::settings(&db)?;
    for dir in [&settings.watch_folder, &settings.music_folder]
        .into_iter()
        .flatten()
    {
        let actual = dir
            .canonicalize()
            .map_err(|_| "A selected folder is unavailable")?;
        if !actual.is_dir() || actual.starts_with(&state.cache) || state.cache.starts_with(actual) {
            return Err("Choose a dedicated folder outside of managed storage".into());
        }
    }
    library::save_settings(&db, &settings)?;
    if before.device != settings.device || before.direct != settings.direct {
        state
            .engine
            .send(Message::Config(settings.device, settings.direct))?;
    }
    Ok(())
}

#[tauri::command]
fn artwork(state: State<'_, Shared>, id: i64) -> Result<Option<String>> {
    let db = state.connection()?;
    db.query_row("SELECT a.image FROM artwork_cache a JOIN audio_files f ON f.track_id=a.track_id WHERE f.id=?",[id],|row|row.get(0)).optional().map_err(error)
}
#[tauri::command]
fn lyrics(state: State<'_, Shared>, id: i64) -> Result<Option<String>> {
    let db = state.connection()?;
    let track = library::get(&db, id)?;
    let path = track.path.with_extension("lrc");
    let Ok(meta) = path.symlink_metadata() else {
        return Ok(None);
    };
    if !meta.is_file() || meta.len() > 256 * 1024 {
        return Ok(None);
    }
    let content =
        std::fs::read_to_string(path).map_err(|_| "Could not read the local lyrics file")?;
    Ok(Some(content))
}

fn eligible(track: &library::Track, settings: &Settings) -> bool {
    let lossless = media::is_lossless(&track.codec);
    if !settings.strict {
        return true;
    }
    lossless
        && match settings.quality.as_str() {
            "cd" => track.rate == Some(44_100) && track.depth == Some(16),
            "24" => track.depth == Some(24),
            "hires" => track.rate == Some(96_000) && track.depth == Some(24),
            "custom" => {
                track.rate == Some(settings.custom_rate)
                    && track.depth == Some(settings.custom_depth)
            }
            _ => true,
        }
}
fn quality_rank(track: &library::Track, settings: &Settings) -> (bool, bool, u8, u32) {
    let lossless = media::is_lossless(&track.codec);
    let depth = track.depth.unwrap_or(0);
    let rate = track.rate.unwrap_or(0);
    let preferred = match settings.quality.as_str() {
        "cd" => depth == 16 && rate == 44_100,
        "24" => depth == 24,
        "hires" => depth == 24 && rate == 96_000,
        "custom" => depth == settings.custom_depth && rate == settings.custom_rate,
        _ => false,
    };
    (lossless, preferred, depth, rate)
}
fn start(app: &App, play: Playback, id: i64, position: f64, prototype: bool) -> Result<u64> {
    start_session(app, play, id, position, prototype, None)
}

fn start_session(
    app: &App,
    mut play: Playback,
    id: i64,
    position: f64,
    prototype: bool,
    expected_intent: Option<u64>,
) -> Result<u64> {
    let _selection = app.playback_selection.lock().unwrap();
    if expected_intent.is_some_and(|stamp| stamp != app.play_intent.load(Relaxed)) {
        return Err("Playback selection changed".into());
    }
    app.play_intent.fetch_add(1, Relaxed);
    let db = app.connection()?;
    let selected = library::get(&db, id)?;
    let settings = library::settings(&db)?;
    if expected_intent.is_some()
        && settings.behaviour == "wait"
        && !media::is_lossless(&selected.codec)
    {
        return Err("The downloaded recording is available in the library. Automatic playback requires lossless audio.".into());
    }
    let track = if prototype || !["import", "fixture"].contains(&selected.origin.as_str()) {
        if !prototype && !eligible(&selected, &settings) {
            return Err("This file is outside your strict quality preference".into());
        }
        selected
    } else {
        library::variants(&db, &selected)?
            .into_iter()
            .filter(|track| eligible(track, &settings) && track.path.is_file())
            .filter(|track| settings.behaviour != "wait" || media::is_lossless(&track.codec))
            .max_by_key(|track| (quality_rank(track, &settings), track.id == id))
            .ok_or("No available file matches your playback preference")?
    };
    let id = track.id;
    play.session = app.next_session.fetch_add(1, Relaxed);
    play.track = Some(id);
    play.stream_track = None;
    play.position = position;
    play.output = None;
    let session = play.session;
    app.engine.send(Message::Start(
        Box::new(track),
        Box::new(play),
        settings.device,
        settings.direct,
    ))?;
    db.execute("INSERT INTO playback_history(file_id) VALUES(?)", [id])
        .map_err(error)?;
    Ok(session)
}
#[tauri::command]
fn play_track(state: State<'_, Shared>, id: i64, queue: Vec<i64>) -> Result<()> {
    if queue.len() > 50_000 {
        return Err("The playback queue is too large".into());
    }
    let mut play = state.engine.state();
    play.online_queue.clear();
    play.queue = if queue.contains(&id) { queue } else { vec![id] };
    play.cursor = play.queue.iter().position(|item| *item == id).unwrap_or(0);
    start(&state, play, id, 0.0, false)?;
    Ok(())
}
#[tauri::command]
fn play_stream(state: State<'_, Shared>, recording: providers::Recording) -> Result<()> {
    let url = recording
        .stream_url
        .ok_or("This recording has no configured stream")?;
    Http::url(&url)?;
    let track = stream_track(
        -1,
        recording.title,
        recording.artist,
        recording.album,
        recording.duration,
        url,
        "http-stream",
    )?;
    let playback = Playback {
        volume: state.engine.state().volume,
        ..Playback::default()
    };
    start_stream(&state, track, playback)
}

#[tauri::command]
async fn online_play(
    state: State<'_, Shared>,
    id: String,
    queue: Option<Vec<String>>,
) -> Result<()> {
    let app = state.inner().clone();
    let request = app.next_session.fetch_add(1, Relaxed);
    let current = app.engine.state();
    let item = app.online.playable(&id).await?;
    if app.next_session.load(Relaxed) != request + 1
        || app.engine.state().session != current.session
    {
        return Err("Playback selection changed".into());
    }
    let mut items = app.online.queued(&queue.unwrap_or_default());
    if let Some(index) = items.iter().position(|candidate| candidate.id == id) {
        items[index] = item;
    } else {
        items.insert(0, item);
    }
    let tracks = items
        .into_iter()
        .enumerate()
        .map(|(index, item)| {
            let mut track = stream_track(
                -1 - index as i64,
                item.title,
                item.artist,
                item.album,
                item.duration,
                item.id,
                "audius",
            )?;
            track.remote_artwork = item.artwork;
            Ok(track)
        })
        .collect::<Result<Vec<_>>>()?;
    let cursor = tracks
        .iter()
        .position(|track| track.stream.as_deref() == Some(id.as_str()))
        .ok_or("Online selection changed")?;
    let selected = tracks[cursor].clone();
    let playback = Playback {
        queue: tracks.iter().map(|track| track.id).collect(),
        cursor,
        online_queue: tracks,
        volume: current.volume,
        shuffle: current.shuffle,
        repeat: current.repeat,
        ..Playback::default()
    };
    start_stream(&app, selected, playback)
}

fn stream_track(
    id: i64,
    title: String,
    artist: String,
    album: String,
    duration: Option<f64>,
    source: String,
    origin: &str,
) -> Result<library::Track> {
    let duration = duration
        .filter(|n| (0.05..=86_400.0).contains(n))
        .ok_or("Stream duration is unavailable")?;
    if [&title, &artist, &album]
        .iter()
        .any(|field| field.chars().count() > 256)
    {
        return Err("Invalid stream metadata".into());
    }
    Ok(library::Track {
        id,
        recording: id,
        artist_id: id,
        album_id: id,
        title,
        artist,
        album,
        duration,
        codec: "Stream".into(),
        rate: None,
        depth: None,
        channels: None,
        favourite: false,
        artwork: false,
        remote_artwork: None,
        origin: origin.into(),
        added: 0,
        played: None,
        path: PathBuf::new(),
        stream: Some(source),
    })
}

fn start_stream(state: &App, track: library::Track, mut next: Playback) -> Result<()> {
    let _selection = state.playback_selection.lock().unwrap();
    state.play_intent.fetch_add(1, Relaxed);
    let settings = library::settings(&state.connection()?)?;
    if settings.metered || settings.strict || settings.behaviour == "wait" {
        return Err("Your current settings require local playback or block metered streams".into());
    }
    next.session = state.next_session.fetch_add(1, Relaxed);
    next.track = Some(track.id);
    next.stream_track = Some(track.clone());
    next.position = 0.0;
    next.phase = Phase::Buffering;
    next.output = None;
    next.problem = None;
    state.engine.send(Message::Start(
        Box::new(track),
        Box::new(next),
        settings.device,
        settings.direct,
    ))
}
#[tauri::command]
fn transport(state: State<'_, Shared>, action: &str, value: Option<f64>) -> Result<()> {
    let current = state.engine.state();
    match action {
        "toggle" => {
            if matches!(
                current.phase,
                Phase::PlayingLocal
                    | Phase::PlayingStream
                    | Phase::SwitchingSource
                    | Phase::Buffering
            ) {
                state.engine.send(Message::Pause)
            } else if current.phase == Phase::Paused && current.output.is_some() {
                state.engine.send(Message::Resume)
            } else if let Some(source) = current.stream_track.clone() {
                let settings = library::settings(&state.connection()?)?;
                let mut next = current;
                next.session = state.next_session.fetch_add(1, Relaxed);
                state.engine.send(Message::Start(
                    Box::new(source),
                    Box::new(next),
                    settings.device,
                    settings.direct,
                ))
            } else if let Some(id) = current.track {
                start(&state, current.clone(), id, current.position, false).map(|_| ())
            } else {
                Ok(())
            }
        }
        "stop" => {
            let _selection = state.playback_selection.lock().unwrap();
            state.play_intent.fetch_add(1, Relaxed);
            state.engine.send(Message::Stop)
        }
        "seek" => state.engine.send(Message::Seek(
            value
                .filter(|value| value.is_finite() && *value >= 0.0)
                .ok_or("Invalid seek position")?,
        )),
        "volume" => state.engine.send(Message::Volume(
            value
                .filter(|value| (0.0..=1.0).contains(value))
                .ok_or("Invalid audio volume")? as f32,
        )),
        "shuffle" => state.engine.send(Message::Transport(
            current.queue,
            current.cursor,
            !current.shuffle,
            current.repeat,
        )),
        "repeat" => state.engine.send(Message::Transport(
            current.queue,
            current.cursor,
            current.shuffle,
            (current.repeat + 1) % 3,
        )),
        "next" | "previous" => {
            if action == "previous" && current.position > 3.0 {
                return state.engine.send(Message::Seek(0.0));
            }
            advance(
                &state,
                current,
                if action == "next" { 1 } else { -1 },
                false,
            )
        }
        _ => Err("Unsupported playback action".into()),
    }
}
fn play_queue_item(app: &App, state: Playback, id: i64) -> Result<()> {
    if id < 0 {
        let track = state
            .online_queue
            .iter()
            .find(|track| track.id == id)
            .cloned()
            .ok_or("Stream is no longer in the queue")?;
        start_stream(app, track, state)
    } else {
        start(app, state, id, 0.0, false).map(|_| ())
    }
}

fn advance(app: &App, mut state: Playback, direction: i32, automatic: bool) -> Result<()> {
    if let Some(cursor) = audio::queue_next(&state, direction, automatic) {
        state.cursor = cursor;
        let id = state.queue[cursor];
        play_queue_item(app, state, id)?;
    }
    Ok(())
}
#[tauri::command]
fn queue_edit(state: State<'_, Shared>, id: i64, action: &str, index: Option<usize>) -> Result<()> {
    let mut play = state.engine.state();
    match action {
        "add" => {
            library::get(&state.connection()?, id)?;
            if play.queue.len() >= 50_000 {
                return Err("Queue is full".into());
            }
            play.queue.push(id);
        }
        "remove" => {
            let position = index
                .filter(|pos| play.queue.get(*pos) == Some(&id))
                .ok_or("The queue changed")?;
            if position == play.cursor && play.track.is_some() {
                return Err("The current item cannot be removed".into());
            }
            play.queue.remove(position);
            if position < play.cursor {
                play.cursor -= 1;
            }
        }
        "play" => {
            let cursor = index
                .filter(|pos| play.queue.get(*pos) == Some(&id))
                .ok_or("The queue changed")?;
            play.cursor = cursor;
            return play_queue_item(&state, play, id);
        }
        _ => return Err("Invalid queue edit".into()),
    }
    state.engine.send(Message::Transport(
        play.queue,
        play.cursor,
        play.shuffle,
        play.repeat,
    ))
}
#[tauri::command]
fn favourite(state: State<'_, Shared>, id: i64) -> Result<()> {
    let mut db = state.connection()?;
    let tx = db.transaction().map_err(error)?;
    let track = library::get(&tx, id)?;
    if tx
        .execute(
            "DELETE FROM favourites WHERE recording_id=?",
            [track.recording],
        )
        .map_err(error)?
        == 0
    {
        tx.execute("INSERT INTO favourites VALUES(?)", [track.recording])
            .map_err(error)?;
    }
    tx.commit().map_err(error)
}
#[tauri::command]
fn playlist(
    state: State<'_, Shared>,
    action: &str,
    id: Option<i64>,
    file: Option<i64>,
    name: Option<&str>,
) -> Result<()> {
    let db = state.connection()?;
    let key = || id.ok_or("Choose a playlist");
    let title = || {
        name.map(str::trim)
            .filter(|value| !value.is_empty() && value.len() <= 120)
            .ok_or("Enter a valid playlist name")
    };
    match action {
        "create"=>db.execute("INSERT INTO playlists(name) VALUES(?)",[title()?]),
        "rename"=>db.execute("UPDATE playlists SET name=? WHERE id=?",params![title()?,key()?]),
        "delete"=>db.execute("DELETE FROM playlists WHERE id=?",[key()?]),
        "add"=>db.execute("INSERT INTO playlist_items(playlist_id,file_id) VALUES(?,?)",params![key()?,file.ok_or("Choose a track")?]),
        "remove"=>db.execute("DELETE FROM playlist_items WHERE id=(SELECT id FROM playlist_items WHERE playlist_id=? AND file_id=? ORDER BY id LIMIT 1)",params![key()?,file.ok_or("Choose a track")?]),
        _=>return Err("Unknown playlist action".into()),
    }.map_err(|_|"Could not update the playlist")?;
    Ok(())
}

#[tauri::command]
fn transfers(state: State<'_, Shared>) -> Result<Vec<providers::Transfer>> {
    providers::list(&state.connection()?)
}
#[tauri::command]
fn online_recent(state: State<'_, Shared>) -> Result<Vec<crate::online::Item>> {
    let db = state.connection()?;
    let mut query=db.prepare("SELECT source_id,title,artist,artwork,duration FROM online_history WHERE provider='audius' ORDER BY played DESC LIMIT 30").map_err(error)?;
    let rows = query
        .query_map([], |row| {
            Ok(crate::online::Item {
                id: row.get(0)?,
                title: row.get(1)?,
                artist: row.get(2)?,
                artwork: row.get(3)?,
                duration: row.get(4)?,
                album: String::new(),
                date: None,
                number: None,
                playable: true,
            })
        })
        .map_err(error)?;
    rows.collect::<rusqlite::Result<Vec<_>>>().map_err(error)
}

#[tauri::command]
async fn online_search(
    state: State<'_, Shared>,
    source: String,
    kind: String,
    query: String,
    page: usize,
    request: String,
) -> Result<crate::online::Page> {
    if !["audius", "catalogue"].contains(&source.as_str()) || request.len() > 100 {
        return Err("Invalid online request".into());
    }
    let provider = state.online.clone();
    let audius = source == "audius";
    let task = tauri::async_runtime::spawn(async move {
        if audius {
            provider.audius(&query, page).await
        } else {
            provider.catalogue(&kind, &query, page).await
        }
    });
    let abort = task.inner().abort_handle();
    let previous = state.online_searches.lock().unwrap().insert(
        source.clone(),
        (request.clone(), Box::new(move || abort.abort())),
    );
    if let Some((_, cancel)) = previous {
        cancel();
    }
    let result = task.await;
    let mut jobs = state.online_searches.lock().unwrap();
    if jobs.get(&source).is_some_and(|(id, _)| id == &request) {
        jobs.remove(&source);
    }
    result.map_err(|_| "Online search cancelled".to_string())?
}

#[tauri::command]
fn cancel_online(state: State<'_, Shared>, source: String, request: String) {
    let mut jobs = state.online_searches.lock().unwrap();
    if jobs.get(&source).is_some_and(|(id, _)| id == &request) {
        if let Some((_, cancel)) = jobs.remove(&source) {
            cancel();
        }
    }
}

#[tauri::command]
async fn fetch_catalogue(
    state: State<'_, Shared>,
    url: String,
) -> Result<Vec<providers::Recording>> {
    let app = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let db = app.connection()?;
        let list = Http.catalogue(&url)?;
        db.execute(
            "INSERT OR REPLACE INTO provider_configuration VALUES('http',?)",
            [url],
        )
        .map_err(error)?;
        Ok(list)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
fn catalogue_url(state: State<'_, Shared>) -> Result<Option<String>> {
    state
        .connection()?
        .query_row(
            "SELECT configuration FROM provider_configuration WHERE id='http'",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(error)
}
#[tauri::command]
fn download(
    state: State<'_, Shared>,
    handle: AppHandle,
    title: String,
    url: String,
) -> Result<i64> {
    Http::url(&url)?;
    let db = state.connection()?;
    if library::settings(&db)?.metered {
        return Err("Downloads are disabled by your metered connection setting".into());
    }
    let mut transfers = state.transfers.lock().unwrap();
    if !transfers.is_empty() {
        return Err("Only one managed transfer can run at a time".into());
    }
    let id = providers::begin(&db, &title)?;
    let cancel = Arc::new(AtomicBool::new(false));
    transfers.insert(id, cancel.clone());
    drop(transfers);
    let app = state.inner().clone();
    std::thread::spawn(move || {
        if let Ok(mut db) = app.connection() {
            let current = app.engine.state().track;
            if library::settings(&db).is_ok_and(|settings| settings.auto_cache) {
                let _ = storage::cleanup(&db, &app.cache, current, false);
            }
            let result = providers::acquire(&mut db, &app.cache, id, &url, &cancel);
            match result {
                Ok(file) => {
                    let _ = providers::finish(&db, id, "completed", Some(file));
                }
                Err(reason) => {
                    let _ = providers::finish(
                        &db,
                        id,
                        if cancel.load(Relaxed) {
                            "cancelled"
                        } else {
                            &reason
                        },
                        None,
                    );
                }
            }
        }
        app.transfers.lock().unwrap().remove(&id);
        let _ = handle.emit("library-changed", ());
    });
    Ok(id)
}
#[tauri::command]
fn cancel_transfer(state: State<'_, Shared>, id: i64) -> Result<()> {
    let transfers = state.transfers.lock().unwrap();
    let cancel = transfers.get(&id).ok_or("Transfer is no longer active")?;
    cancel.store(true, Relaxed);
    Ok(())
}
#[tauri::command]
fn storage_info(state: State<'_, Shared>) -> Result<storage::Storage> {
    storage::usage(&state.connection()?, state.engine.state().track)
}
#[tauri::command]
fn storage_action(state: State<'_, Shared>, action: &str, id: Option<i64>) -> Result<()> {
    let mut db = state.connection()?;
    match action {
        "cleanup" => {
            storage::cleanup(&db, &state.cache, state.engine.state().track, true)?;
        }
        "pin" => {
            db.execute(
                "UPDATE cache_entries SET pinned=1-pinned WHERE file_id=?",
                [id.ok_or("Choose a file")?],
            )
            .map_err(error)?;
        }
        "save" => {
            storage::save_permanently(&mut db, id.ok_or("Choose a file")?)?;
        }
        _ => return Err("Unknown cache action".into()),
    }
    Ok(())
}

#[tauri::command]
async fn soulseek_request(
    state: State<'_, Shared>,
    op: String,
    body: serde_json::Value,
) -> Result<serde_json::Value> {
    let app = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut body = body;
        let intent = if op == "download" {
            let db = app.connection()?;
            let settings = library::settings(&db)?;
            if settings.metered {
                return Err(
                    "Turn off the metered connection restriction to start a Soulseek transfer"
                        .into(),
                );
            }
            if settings.auto_cache {
                let _ = storage::cleanup(&db, &app.cache, app.engine.state().track, false);
            }
            let space = storage::usage(&db, app.engine.state().track)?;
            let payload = body.as_object_mut().ok_or("Invalid Soulseek transfer")?;
            payload.insert(
                "managed_budget".into(),
                space.limit.saturating_sub(space.bytes).into(),
            );
            if payload.get("play").and_then(serde_json::Value::as_bool) == Some(true) {
                let _selection = app.playback_selection.lock().unwrap();
                Some(app.play_intent.fetch_add(1, Relaxed) + 1)
            } else {
                None
            }
        } else {
            None
        };
        let result = app.soulseek.ui_request(&op, &body)?;
        if let (Some(stamp), Some(id)) =
            (intent, result.get("id").and_then(serde_json::Value::as_str))
        {
            let mut pending = app.soulseek_play.lock().unwrap();
            if app.play_intent.load(Relaxed) == stamp {
                *pending = Some((id.to_owned(), stamp));
            }
        }
        Ok(result)
    })
    .await
    .map_err(error)?
}

#[tauri::command]
async fn soulseek_folder(
    state: State<'_, Shared>,
    action: String,
    path: Option<PathBuf>,
) -> Result<()> {
    let selected = if action == "unshare" {
        path
    } else {
        folders().await?
    };
    let Some(selected) = selected else {
        return Ok(());
    };
    let app = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || app.soulseek.folder(&action, &selected))
        .await
        .map_err(error)?
}

fn soulseek_completed(app: &App, handle: &AppHandle) {
    let Ok(completed) = app.soulseek.completed() else {
        return;
    };
    for job in completed {
        let indexed = (|| {
            let path = job.path.canonicalize().map_err(error)?;
            let folder = job.folder.canonicalize().map_err(error)?;
            if job.path.is_symlink()
                || path.parent() != Some(folder.as_path())
                || (job.managed && app.cache.canonicalize().ok().as_ref() != Some(&folder))
            {
                return Err("The completed file is outside its transfer directory".to_string());
            }
            media::verify(&path, || false)?;
            let mut db = app.connection()?;
            if let Some(id) = library::index(
                &mut db,
                &path,
                if job.managed { "managed" } else { "soulseek" },
            )? {
                return Ok(id);
            }
            db.query_row(
                "SELECT id FROM audio_files WHERE path=?",
                [path.to_str().ok_or("Invalid file path")?],
                |row| row.get(0),
            )
            .map_err(error)
        })()
        .ok();
        app.soulseek.acknowledge(&job.id, indexed);
        if let Some(id) = indexed {
            let _ = handle.emit("library-changed", ());
            let mut pending = app.soulseek_play.lock().unwrap();
            if pending.as_ref().is_some_and(|(key, _)| key == &job.id) {
                if let Some((_, stamp)) = pending.take() {
                    drop(pending);
                    let mut playback = app.engine.state();
                    playback.queue = vec![id];
                    playback.online_queue.clear();
                    playback.cursor = 0;
                    let _ = start_session(app, playback, id, 0.0, false, Some(stamp));
                }
            }
        }
    }
}

#[tauri::command]
fn companion_path(state: State<'_, Shared>) -> String {
    state.inbox.to_string_lossy().into_owned()
}
#[tauri::command]
fn fullscreen(window: tauri::WebviewWindow, enabled: bool) -> Result<()> {
    window.set_fullscreen(enabled).map_err(error)
}

#[tauri::command]
async fn fixture_import(state: State<'_, Shared>, handle: AppHandle) -> Result<usize> {
    let app = state.inner().clone();
    let count = tauri::async_runtime::spawn_blocking(move || {
        let root = app
            .fixture
            .as_ref()
            .ok_or("Development fixtures are disabled")?;
        let mut db = app.connection()?;
        let mut count = 0;
        for name in [
            "atlas.flac",
            "pale-current.flac",
            "violet-hour.flac",
            "green-room.flac",
            "motion-study.flac",
            "soft-focus.flac",
        ] {
            if library::index(&mut db, &root.join(name), "fixture")?.is_some() {
                count += 1;
            }
        }
        Ok::<usize, String>(count)
    })
    .await
    .map_err(error)??;
    let _ = handle.emit("library-changed", ());
    Ok(count)
}
#[tauri::command]
fn transition_demo(state: State<'_, Shared>, handle: AppHandle) -> Result<()> {
    let root = state
        .fixture
        .as_ref()
        .ok_or("Development fixtures are disabled")?
        .clone();
    let mut db = state.connection()?;
    let mut transfers = state.transfers.lock().unwrap();
    if !transfers.is_empty() {
        return Err("A transfer is already running".into());
    }
    let source = root.join("atlas.mp3");
    library::index(&mut db, &source, "fixture-stream")?;
    let stream_id: i64 = db
        .query_row(
            "SELECT id FROM audio_files WHERE path=?",
            [source
                .canonicalize()
                .map_err(error)?
                .to_string_lossy()
                .as_ref()],
            |row| row.get(0),
        )
        .map_err(error)?;
    let play = Playback {
        queue: vec![stream_id],
        ..state.engine.state()
    };
    let session = start(&state, play, stream_id, 0.0, true)?;
    let id = providers::begin(&db, "Atlas · transition fixture")?;
    let cancel = Arc::new(AtomicBool::new(false));
    transfers.insert(id, cancel.clone());
    drop(transfers);
    let app = state.inner().clone();
    std::thread::spawn(move || {
        if let Ok(mut db) = app.connection() {
            let target = app.cache.join(format!("demo-{id}.flac"));
            let result = (|| {
                transition::simulated_copy(
                    &root.join("atlas.flac"),
                    &target,
                    &cancel,
                    |bytes, total| providers::progress(&db, id, bytes, Some(total)),
                )?;
                media::verify(&target, || cancel.load(Relaxed))?;
                let local =
                    library::index(&mut db, &target, "managed")?.ok_or("Fixture already exists")?;
                let track = library::get(&db, local)?;
                let stream = library::get(&db, stream_id)?;
                let alignment = transition::alignment(
                    &stream.path,
                    &track.path,
                    stream.duration,
                    track.duration,
                );
                let outcome = match alignment {
                    Ok(offset) if !cancel.load(Relaxed) => {
                        app.engine
                            .send(Message::Switch(session, Box::new(track), offset))?;
                        "verified"
                    }
                    _ => "available next play",
                };
                providers::finish(&db, id, outcome, Some(local))
            })();
            if let Err(reason) = result {
                let _ = providers::finish(&db, id, &reason, None);
            }
        }
        app.transfers.lock().unwrap().remove(&id);
        let _ = handle.emit("library-changed", ());
    });
    Ok(())
}

pub fn run() {
    tauri::Builder::default()
        .setup(|application| {
            let data = application.path().app_data_dir()?;
            #[cfg(debug_assertions)]
            let data = std::env::var_os("AFTERTONE_DEV_DATA")
                .map(PathBuf::from)
                .unwrap_or(data);
            std::fs::create_dir_all(&data)?;
            let db_path = data.join("library.sqlite3");
            let db = library::open(&db_path)?;
            let cache = providers::cache_dir(&data)?;
            providers::recover(&db, &cache)?;
            let inbox = companion::inbox(&data)?;
            let saved: Option<String> = db
                .query_row(
                    "SELECT state FROM playback_sessions WHERE id=1",
                    [],
                    |row| row.get(0),
                )
                .optional()?;
            let mut restored: Playback = saved
                .and_then(|value| serde_json::from_str(&value).ok())
                .unwrap_or_default();
            if restored.phase == Phase::Stopped {
                restored.position = 0.0;
            }
            restored.phase = if restored.track.is_some() {
                Phase::Paused
            } else {
                Phase::Idle
            };
            if restored.stream_track.take().is_some() {
                restored.track = None;
                restored.phase = Phase::Idle;
                restored.position = 0.0;
            }
            restored.queue.retain(|id| *id > 0);
            restored.cursor = restored
                .track
                .and_then(|track| restored.queue.iter().position(|id| id == &track))
                .unwrap_or(0);
            restored.online_queue.clear();
            restored.output = None;
            restored.problem = None;
            let ended_app = application.handle().clone();
            let engine = Engine::new(restored, move |ended| {
                let state = ended_app.state::<Shared>();
                if state.engine.state().session == ended.session {
                    let _ = advance(&state, ended, 1, true);
                }
            });
            let fixture = if cfg!(debug_assertions)
                && std::env::var("AFTERTONE_FIXTURES").as_deref() == Ok("1")
            {
                Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures/audio"))
            } else {
                None
            };
            let app = Arc::new(App {
                db: db_path.clone(),
                soulseek: crate::soulseek::Soulseek::new(data.join("soulseek"), cache.clone()),
                play_intent: AtomicU64::new(0),
                playback_selection: Mutex::new(()),
                soulseek_play: Mutex::new(None),
                cache,
                inbox: inbox.clone(),
                engine,
                next_session: AtomicU64::new(1),
                transfers: Mutex::new(HashMap::new()),
                scanning: AtomicBool::new(false),
                fixture,
                online: Arc::new(crate::online::Online::new()?),
                online_searches: Mutex::new(HashMap::new()),
                online_recorded_session: AtomicU64::new(0),
            });
            application.manage(app.clone());
            let handle = application.handle().clone();
            companion::watch(db_path, inbox, move || {
                let _ = handle.emit("library-changed", ());
            });
            let bridge_handle = application.handle().clone();
            let bridge_app = app.clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_millis(750));
                soulseek_completed(&bridge_app, &bridge_handle);
            });
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_secs(2));
                persist(&app);
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            diagnostics,
            snapshot,
            playback,
            devices,
            folders,
            import_folder,
            save_settings,
            artwork,
            lyrics,
            play_track,
            play_stream,
            online_search,
            cancel_online,
            online_play,
            online_recent,
            transport,
            queue_edit,
            favourite,
            playlist,
            transfers,
            fetch_catalogue,
            catalogue_url,
            download,
            cancel_transfer,
            storage_info,
            storage_action,
            companion_path,
            soulseek_request,
            soulseek_folder,
            fullscreen,
            fixture_import,
            transition_demo
        ])
        .build(tauri::generate_context!())
        .expect("Unable to start the desktop application")
        .run(|handle, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                let app = handle.state::<Shared>();
                app.soulseek.close();
                persist(&app);
            }
        });
}
fn persist(app: &App) {
    if let Ok(mut db) = app.connection() {
        let state = app.engine.state();
        if state.phase == Phase::PlayingStream
            && state.position > 0.0
            && app.online_recorded_session.load(Relaxed) != state.session
        {
            if let Some(track) = state
                .stream_track
                .as_ref()
                .filter(|track| track.origin == "audius")
            {
                if db.execute("INSERT INTO online_history VALUES('audius',?,?,?,?,?,unixepoch())
                    ON CONFLICT(provider,source_id) DO UPDATE SET title=excluded.title, artist=excluded.artist, artwork=excluded.artwork,
                    duration=excluded.duration, played=excluded.played",
                    params![track.stream,track.title,track.artist,track.remote_artwork,track.duration]).is_ok(){
                    app.online_recorded_session.store(state.session,Relaxed);
                }
            }
        }
        if let Ok(data) = serde_json::to_string(&state) {
            if let Ok(tx) = db.transaction() {
                let _ = tx.execute(
                    "INSERT OR REPLACE INTO playback_sessions VALUES(1,?)",
                    [data],
                );
                let _ = tx.execute("DELETE FROM queue_items", []);
                for (position, id) in state.queue.iter().enumerate() {
                    let _ = tx.execute(
                        "INSERT OR IGNORE INTO queue_items VALUES(?,?)",
                        params![position as i64, id],
                    );
                }
                let _ = tx.commit();
            }
        }
    }
}
