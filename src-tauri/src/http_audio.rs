use crate::{media::Result, providers::Http};
use reqwest::{blocking::Client, header, StatusCode, Url};
use std::{
    io::{self, Read, Seek, SeekFrom},
    time::Duration,
};

const BLOCK: u64 = 512 * 1024;
const MAX_SIZE: u64 = 1024 * 1024 * 1024;

pub struct RangeAudio {
    client: Client,
    url: Url,
    len: u64,
    position: u64,
    block_start: u64,
    block: Vec<u8>,
    validator: Option<String>,
}
impl RangeAudio {
    pub fn open(raw: &str) -> Result<Self> {
        Self::open_url(Http::url(raw)?, false)
    }

    pub fn audius(id: &str) -> Result<Self> {
        Self::open_url(crate::online::stream_url(id)?, true)
    }

    fn open_url(url: Url, audius: bool) -> Result<Self> {
        let redirects = if audius {
            reqwest::redirect::Policy::custom(|attempt| {
                let url = attempt.url();
                let host = url.host_str().unwrap_or_default();
                if attempt.previous().len() <= 5
                    && url.scheme() == "https"
                    && url.username().is_empty()
                    && url.password().is_none()
                    && url.port().is_none()
                    && (host.ends_with(".audius.co")
                        || host.ends_with(".audius.foundation")
                        || host.ends_with(".r2.cloudflarestorage.com")
                        || host.ends_with(".audius.org"))
                {
                    attempt.follow()
                } else {
                    attempt.error("Audius redirected to an unsupported host")
                }
            })
        } else {
            reqwest::redirect::Policy::none()
        };
        let client = Client::builder()
            .user_agent("Aftertone/0.1.0 (desktop music client)")
            .connect_timeout(Duration::from_secs(4))
            .timeout(Duration::from_secs(12))
            .redirect(redirects)
            .build()
            .map_err(|_| "Could not start the stream client")?;
        let mut reader = Self {
            client,
            url,
            len: 0,
            position: 0,
            block_start: 0,
            block: Vec::new(),
            validator: None,
        };
        reader.load(0).map_err(|e| e.to_string())?;
        Ok(reader)
    }
    pub fn len(&self) -> u64 {
        self.len
    }
    fn load(&mut self, start: u64) -> io::Result<()> {
        let last = if self.len == 0 {
            start + BLOCK - 1
        } else {
            (start + BLOCK - 1).min(self.len - 1)
        };
        let mut request = self
            .client
            .get(self.url.clone())
            .header(header::RANGE, format!("bytes={start}-{last}"));
        if let Some(validator) = &self.validator {
            request = request.header(header::IF_RANGE, validator);
        }
        let response = request
            .send()
            .map_err(|_| io::Error::other("Stream server unavailable"))?;
        if response.status() != StatusCode::PARTIAL_CONTENT {
            return Err(io::Error::other(
                "The stream server must support HTTP byte ranges",
            ));
        }
        let range = response
            .headers()
            .get(header::CONTENT_RANGE)
            .and_then(|value| value.to_str().ok())
            .and_then(parse_range)
            .ok_or_else(|| io::Error::other("Invalid stream range response"))?;
        if !valid_range(range, start, last, self.len) {
            return Err(io::Error::other(
                "The stream changed or exceeds the size limit",
            ));
        }
        let validator = response
            .headers()
            .get(header::ETAG)
            .and_then(|value| value.to_str().ok())
            .filter(|tag| !tag.starts_with("W/"))
            .or_else(|| {
                response
                    .headers()
                    .get(header::LAST_MODIFIED)
                    .and_then(|value| value.to_str().ok())
            })
            .map(str::to_owned);
        if self.validator.is_some() && self.validator != validator {
            return Err(io::Error::other("The stream changed during playback"));
        }
        let count = range.1 - range.0 + 1;
        let mut data = Vec::with_capacity(count as usize);
        response
            .take(count + 1)
            .read_to_end(&mut data)
            .map_err(|_| io::Error::other("Stream transfer interrupted"))?;
        if data.len() as u64 != count {
            return Err(io::Error::other("Incomplete stream range"));
        }
        self.block = data;
        self.block_start = start;
        self.len = range.2;
        if self.validator.is_none() {
            self.validator = validator;
        }
        Ok(())
    }
}
fn parse_range(value: &str) -> Option<(u64, u64, u64)> {
    let (span, total) = value.strip_prefix("bytes ")?.split_once('/')?;
    let (start, end) = span.split_once('-')?;
    Some((start.parse().ok()?, end.parse().ok()?, total.parse().ok()?))
}
fn valid_range(
    (start, end, total): (u64, u64, u64),
    expected: u64,
    last: u64,
    previous: u64,
) -> bool {
    start == expected
        && (1..=MAX_SIZE).contains(&total)
        && end == last.min(total - 1)
        && end >= start
        && (previous == 0 || previous == total)
}
impl Read for RangeAudio {
    fn read(&mut self, target: &mut [u8]) -> io::Result<usize> {
        if target.is_empty() || self.position >= self.len {
            return Ok(0);
        }
        if self.position < self.block_start
            || self.position >= self.block_start + self.block.len() as u64
        {
            self.load(self.position / BLOCK * BLOCK)?;
        }
        let offset = (self.position - self.block_start) as usize;
        let count = target.len().min(self.block.len() - offset);
        target[..count].copy_from_slice(&self.block[offset..offset + count]);
        self.position += count as u64;
        Ok(count)
    }
}
impl Seek for RangeAudio {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let position = match to {
            SeekFrom::Start(pos) => Some(pos),
            SeekFrom::End(offset) => self.len.checked_add_signed(offset),
            SeekFrom::Current(offset) => self.position.checked_add_signed(offset),
        }
        .ok_or_else(|| io::Error::other("Invalid stream offset"))?;
        self.position = position;
        Ok(position)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_malformed_or_changed_ranges() {
        assert_eq!(parse_range("bytes 0-31/32"), Some((0, 31, 32)));
        assert_eq!(parse_range("bytes 0-31/*"), None);
        assert!(valid_range((0, 31, 32), 0, 511, 0));
        assert!(!valid_range((0, 31, 32), 0, 511, 37));
        assert!(!valid_range((0, 35, 32), 0, 511, 0));
    }
}
