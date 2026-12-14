use crate::media::Result;
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

const USER_AGENT: &str = "Aftertone/0.1.0 (desktop music client)";
const APPLE: &str = "https://itunes.apple.com";
const AUDIUS: &str = "https://api.audius.co";
const PAGE: usize = 15;

#[derive(Clone, Deserialize, Serialize)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: Option<f64>,
    pub date: Option<String>,
    pub artwork: Option<String>,
    pub playable: bool,
    pub number: Option<u32>,
}

#[derive(Clone, Serialize)]
pub struct Page {
    pub items: Vec<Item>,
    pub more: bool,
}

type Cache = HashMap<String, (Instant, Vec<Item>)>;
pub struct Online {
    client: Client,
    cache: Mutex<Cache>,
}

impl Online {
    pub fn new() -> reqwest::Result<Self> {
        Ok(Self {
            client: Client::builder()
                .user_agent(USER_AGENT)
                .timeout(Duration::from_secs(10))
                .connect_timeout(Duration::from_secs(4))
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
            cache: Mutex::new(HashMap::new()),
        })
    }

    async fn request<T: serde::de::DeserializeOwned>(
        &self,
        url: &str,
        fields: &[(&str, &str)],
    ) -> Result<T> {
        let mut response = self
            .client
            .get(url)
            .query(fields)
            .send()
            .await
            .map_err(|_| "Catalogue service is unreachable")?;
        if !response.status().is_success() {
            return Err(format!(
                "Catalogue returned HTTP {}",
                response.status().as_u16()
            ));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| "Catalogue response was interrupted")?
        {
            if bytes.len() + chunk.len() > 2 * 1024 * 1024 {
                return Err("Catalogue response is too large".into());
            }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).map_err(|_| "Catalogue response could not be read".into())
    }

    pub async fn catalogue(&self, mode: &str, query: &str, page: usize) -> Result<Page> {
        let query = query.trim();
        if query.len() > 150 || page >= 5 {
            return Err("Search is outside the supported range".into());
        }
        let (url, entity, lookup) = match mode {
            "track" => ("search", "song", false),
            "album" => ("search", "album", false),
            "artist" => ("search", "musicArtist", false),
            "tracklist" => ("lookup", "song", true),
            "discography" => ("lookup", "album", true),
            _ => return Err("Unknown online search type".into()),
        };
        if lookup && (query.is_empty() || !query.bytes().all(|byte| byte.is_ascii_digit())) {
            return Err("Invalid catalogue identifier".into());
        }
        let key = format!("{mode}:{}", query.to_lowercase());
        let cached = self
            .cache
            .lock()
            .unwrap()
            .get(&key)
            .filter(|(when, _)| when.elapsed() < Duration::from_secs(600))
            .map(|(_, list)| list.clone());
        let items = if let Some(cached) = cached {
            cached
        } else {
            let argument = if lookup { "id" } else { "term" };
            let raw: AppleResults = self
                .request(
                    &format!("{APPLE}/{url}"),
                    &[
                        (argument, query),
                        ("entity", entity),
                        ("media", "music"),
                        ("limit", "75"),
                        ("country", "US"),
                    ],
                )
                .await?;
            let items: Vec<_> = raw
                .results
                .into_iter()
                .filter_map(|entry| entry.item(entity))
                .collect();
            self.remember(key, items.clone());
            items
        };
        Ok(Page {
            more: items.len() > (page + 1) * PAGE,
            items: items.into_iter().skip(page * PAGE).take(PAGE).collect(),
        })
    }

    pub async fn audius(&self, query: &str, page: usize) -> Result<Page> {
        if query.len() > 150 || page >= 20 {
            return Err("Search is outside the supported range".into());
        }
        let key = format!("audius:{page}:{}", query.trim().to_lowercase());
        if let Some(items) = self
            .cache
            .lock()
            .unwrap()
            .get(&key)
            .filter(|(when, _)| when.elapsed() < Duration::from_secs(600))
            .map(|(_, list)| list.clone())
        {
            return Ok(Page {
                more: items.len() == PAGE,
                items,
            });
        }
        let route = if query.trim().is_empty() {
            "trending"
        } else {
            "search"
        };
        let result: Audius<Vec<AudiusTrack>> = self
            .request(
                &format!("{AUDIUS}/v1/tracks/{route}"),
                &[
                    ("query", query.trim()),
                    ("app_name", "Aftertone"),
                    ("limit", "15"),
                    ("offset", &(PAGE * page).to_string()),
                ],
            )
            .await?;
        let items: Vec<_> = result
            .data
            .into_iter()
            .filter_map(AudiusTrack::item)
            .collect();
        self.remember(key, items.clone());
        Ok(Page {
            more: items.len() == PAGE,
            items,
        })
    }

    pub async fn playable(&self, id: &str) -> Result<Item> {
        if !valid_id(id) {
            return Err("Invalid Audius track identifier".into());
        }
        let result: Audius<AudiusTrack> = self
            .request(
                &format!("{AUDIUS}/v1/tracks/{id}"),
                &[("app_name", "Aftertone")],
            )
            .await?;
        result
            .data
            .item()
            .filter(|track| track.id == id && track.playable)
            .ok_or_else(|| "This Audius track is unavailable for streaming".into())
    }

    pub fn queued(&self, ids: &[String]) -> Vec<Item> {
        let cache = self.cache.lock().unwrap();
        let available: HashMap<_, _> = cache
            .iter()
            .filter(|(key, (time, _))| {
                key.starts_with("audius:") && time.elapsed() < Duration::from_secs(600)
            })
            .flat_map(|(_, (_, list))| list.iter())
            .filter(|item| item.playable)
            .map(|item| (item.id.as_str(), item))
            .collect();
        ids.iter()
            .take(30)
            .filter_map(|id| available.get(id.as_str()).map(|item| (*item).clone()))
            .collect()
    }

    fn remember(&self, key: String, list: Vec<Item>) {
        let mut cache = self.cache.lock().unwrap();
        if cache.len() >= 48 {
            if let Some(oldest) = cache
                .iter()
                .min_by_key(|(_, v)| v.0)
                .map(|(key, _)| key.clone())
            {
                cache.remove(&oldest);
            }
        }
        cache.insert(key, (Instant::now(), list));
    }
}

#[derive(Deserialize)]
struct AppleResults {
    results: Vec<AppleItem>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AppleItem {
    wrapper_type: String,
    kind: Option<String>,
    artist_id: Option<u64>,
    collection_id: Option<u64>,
    track_id: Option<u64>,
    track_name: Option<String>,
    collection_name: Option<String>,
    artist_name: Option<String>,
    release_date: Option<String>,
    track_time_millis: Option<u32>,
    track_number: Option<u32>,
}
impl AppleItem {
    fn item(self, entity: &str) -> Option<Item> {
        let (id, title) = match entity {
            "song" if self.kind.as_deref() == Some("song") => (self.track_id?, self.track_name?),
            "album" if self.wrapper_type == "collection" => {
                (self.collection_id?, self.collection_name.clone()?)
            }
            "musicArtist" if self.wrapper_type == "artist" => {
                (self.artist_id?, self.artist_name.clone()?)
            }
            _ => return None,
        };
        Some(Item {
            id: id.to_string(),
            title,
            artist: self.artist_name.unwrap_or_default(),
            album: self.collection_name.unwrap_or_default(),
            duration: self.track_time_millis.map(|ms| ms as f64 / 1000.0),
            date: self.release_date,
            artwork: None,
            playable: false,
            number: self.track_number,
        })
    }
}

#[derive(Deserialize)]
struct Audius<T> {
    data: T,
}
#[derive(Deserialize)]
struct AudiusUser {
    name: String,
}
#[derive(Deserialize)]
struct AudiusArtwork {
    #[serde(rename = "150x150")]
    small: Option<String>,
}
#[derive(Deserialize)]
struct AudiusTrack {
    id: String,
    title: String,
    user: AudiusUser,
    duration: Option<f64>,
    artwork: Option<AudiusArtwork>,
    release_date: Option<String>,
    #[serde(default)]
    is_streamable: bool,
    #[serde(default)]
    is_stream_gated: bool,
}
impl AudiusTrack {
    fn item(self) -> Option<Item> {
        if !valid_id(&self.id) {
            return None;
        }
        let duration = self
            .duration
            .filter(|seconds| (0.05..=86_400.0).contains(seconds));
        Some(Item {
            id: self.id,
            title: self.title.chars().take(200).collect(),
            artist: self.user.name.chars().take(180).collect(),
            album: String::new(),
            duration,
            date: self.release_date,
            artwork: self
                .artwork
                .and_then(|art| art.small)
                .filter(|url| artwork_url(url)),
            playable: self.is_streamable && !self.is_stream_gated && duration.is_some(),
            number: None,
        })
    }
}

fn valid_id(id: &str) -> bool {
    (1..=32).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_alphanumeric())
}
pub fn stream_url(id: &str) -> Result<Url> {
    if !valid_id(id) {
        return Err("Invalid Audius track identifier".into());
    }
    Url::parse(&format!(
        "{AUDIUS}/v1/tracks/{id}/stream?app_name=Aftertone"
    ))
    .map_err(crate::media::error)
}
fn artwork_url(raw: &str) -> bool {
    Url::parse(raw).is_ok_and(|url| {
        url.scheme() == "https"
            && url.port().is_none()
            && url.path().starts_with("/content/")
            && url.username().is_empty()
            && url.password().is_none()
            && url.host_str().is_some_and(|host| {
                host == "audius.co"
                    || host.ends_with(".audius.co")
                    || host.ends_with(".audius.foundation")
                    || host.ends_with(".figment.io")
                    || host.ends_with(".audiusindex.org")
                    || host == "v.monophonic.digital"
                    || host.ends_with(".open-audio-validator.com")
                    || host.ends_with(".theblueprint.xyz")
                    || host == "audius-nodes.com"
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separates_catalogue_rows_from_stream_authorization() {
        let raw: AppleItem=serde_json::from_value(serde_json::json!({"wrapperType":"track","kind":"song","trackId":13,"trackName":"Echoes","artistName":"Pink Floyd","previewUrl":"https://example.com/p","trackTimeMillis":9000})).unwrap();
        let row = raw.item("song").unwrap();
        assert!(!row.playable);
        assert_eq!(row.duration, Some(9.0));
        let row: AudiusTrack=serde_json::from_value(serde_json::json!({"id":"Song1","title":"Track","user":{"name":"Artist"},"duration":5,"is_streamable":true,"is_stream_gated":true})).unwrap();
        assert!(!row.item().unwrap().playable);
        assert!(stream_url("../track").is_err());
    }
    #[test]
    #[ignore = "queries live public online catalogues"]
    fn live_public_catalogue() {
        tauri::async_runtime::block_on(async {
            let service = Online::new().unwrap();
            for (query, artist, title) in [
                ("Pink Floyd Echoes", "Pink Floyd", "Echoes"),
                ("Tame Impala Let It Happen", "Tame Impala", "Let It Happen"),
                (
                    "The Strokes Call It Fate Call It Karma",
                    "The Strokes",
                    "Call It Fate, Call It Karma",
                ),
            ] {
                let data = service.catalogue("track", query, 0).await.unwrap();
                assert!(data
                    .items
                    .iter()
                    .any(|item| item.title == title && item.artist == artist && !item.playable));
                println!("{artist} — {title}: found");
            }
            let tracks = service.audius("ambient", 0).await.unwrap();
            assert!(tracks.items.iter().any(|track| track.playable));
            let row = service.playable("mWB22").await.unwrap();
            println!("Audius: {} — {}", row.artist, row.title);
        });
    }
}
