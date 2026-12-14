use base64::{engine::general_purpose::STANDARD, Engine};
use lofty::{
    file::{AudioFile, TaggedFileExt},
    probe::Probe,
    tag::{Accessor, ItemKey},
};
use std::{io::Cursor, path::Path};
use unicode_normalization::UnicodeNormalization;

pub type Result<T> = std::result::Result<T, String>;

pub fn error(err: impl std::fmt::Display) -> String {
    err.to_string()
}

#[derive(Debug)]
pub struct Media {
    pub title: String,
    pub artist: String,
    pub album_artist: String,
    pub album: String,
    pub disc: Option<u32>,
    pub number: Option<u32>,
    pub codec: String,
    pub duration: f64,
    pub rate: Option<u32>,
    pub depth: Option<u8>,
    pub channels: Option<u8>,
    pub art: Option<String>,
    pub recording_id: Option<String>,
}

pub fn normalize(input: &str) -> String {
    input
        .nfkc()
        .flat_map(char::to_lowercase)
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

impl Media {
    pub fn identity(&self) -> String {
        if let Some(id) = &self.recording_id {
            return format!("mbid:{}", normalize(id));
        }
        // Use release and track position as well as names. Mastering remains unverified.
        serde_json::json!([
            normalize(&self.artist),
            normalize(&self.title),
            normalize(&self.album),
            self.disc,
            self.number,
            self.duration.round()
        ])
        .to_string()
    }
}

pub fn supported_name(path: &Path) -> bool {
    path.extension()
        .and_then(|value| value.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "flac" | "wav" | "mp3" | "aac" | "m4a" | "mp4" | "alac" | "ogg" | "oga"
            )
        })
}

pub fn inspect(path: &Path) -> Result<Media> {
    let tagged = Probe::open(path)
        .map_err(error)?
        .guess_file_type()
        .map_err(error)?
        .read()
        .map_err(error)?;
    let codec = match format!("{:?}", tagged.file_type()).as_str() {
        "Flac" => "FLAC",
        "Wav" => "WAV",
        "Mpeg" => "MP3",
        "Aac" => "AAC",
        "Mp4" => match probe_audio(path)
            .ok()
            .and_then(|format| format.default_track().map(|track| track.codec_params.codec))
        {
            Some(symphonia::core::codecs::CODEC_TYPE_ALAC) => "ALAC",
            Some(symphonia::core::codecs::CODEC_TYPE_AAC) => "AAC",
            _ => "MP4 audio",
        },
        "Vorbis" => "Vorbis",
        _ => return Err("Unsupported audio format".into()),
    };
    let props = tagged.properties();
    let duration = props.duration().as_secs_f64();
    if duration <= 0.0 {
        return Err("Audio has no usable duration".into());
    }
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag());
    let artist = tag
        .and_then(Accessor::artist)
        .map(|value| value.into_owned())
        .unwrap_or_else(|| "Unknown artist".into());
    let art = tag
        .and_then(|tag| tag.pictures().first())
        .and_then(|picture| thumbnail(picture.data()));
    Ok(Media {
        codec: codec.into(),
        duration,
        title: tag
            .and_then(Accessor::title)
            .map(|value| value.into_owned())
            .unwrap_or_else(|| {
                path.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            }),
        album_artist: tag
            .and_then(|tag| tag.get_string(ItemKey::AlbumArtist))
            .map(str::to_owned)
            .unwrap_or_else(|| artist.clone()),
        artist,
        album: tag
            .and_then(Accessor::album)
            .map(|value| value.into_owned())
            .unwrap_or_else(|| "Unknown album".into()),
        disc: tag.and_then(Accessor::disk),
        number: tag.and_then(Accessor::track),
        recording_id: tag
            .and_then(|tag| tag.get_string(ItemKey::MusicBrainzRecordingId))
            .filter(|id| id.len() == 36)
            .map(str::to_owned),
        rate: props.sample_rate(),
        depth: props.bit_depth(),
        channels: props.channels(),
        art,
    })
}

fn thumbnail(bytes: &[u8]) -> Option<String> {
    if bytes.len() > 8 * 1024 * 1024 {
        return None;
    }
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(48 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?.thumbnail(640, 640).to_rgb8();
    let mut data = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, 84)
        .encode_image(&image)
        .ok()?;
    Some(format!("data:image/jpeg;base64,{}", STANDARD.encode(data)))
}

fn probe_audio(path: &Path) -> Result<Box<dyn symphonia::core::formats::FormatReader>> {
    use symphonia::core::{
        formats::FormatOptions, io::MediaSourceStream, meta::MetadataOptions, probe::Hint,
    };
    let input = std::fs::File::open(path).map_err(|_| "Audio file is unavailable")?;
    let stream = MediaSourceStream::new(Box::new(input), Default::default());
    symphonia::default::get_probe()
        .format(
            &Hint::new(),
            stream,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map(|probed| probed.format)
        .map_err(|_| "Audio container could not be verified".into())
}

pub fn is_lossless(codec: &str) -> bool {
    matches!(codec, "FLAC" | "ALAC" | "WAV")
}

pub fn verify(path: &Path, cancelled: impl Fn() -> bool) -> Result<()> {
    use symphonia::core::{codecs::DecoderOptions, errors::Error};
    let mut format = probe_audio(path)?;
    let track = format.default_track().ok_or("No audio track was found")?;
    let id = track.id;
    let expected = track.codec_params.n_frames;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions { verify: true })
        .map_err(|_| "No decoder could verify the audio")?;
    let mut decoded = 0_u64;
    loop {
        if cancelled() {
            return Err("Cancelled".into());
        }
        match format.next_packet() {
            Ok(packet) if packet.track_id() == id => {
                let output = decoder
                    .decode(&packet)
                    .map_err(|_| "Audio data failed verification")?;
                decoded = decoded.saturating_add(output.frames() as u64);
            }
            Ok(_) => {}
            Err(Error::IoError(err)) if err.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(_) => return Err("Audio container ended unexpectedly".into()),
        }
    }
    if decoded == 0
        || expected.is_some_and(|frames| decoded.saturating_add(frames / 50 + 2048) < frames)
        || decoder.finalize().verify_ok == Some(false)
    {
        return Err("Audio data is incomplete or corrupt".into());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalizes_unicode_and_whitespace() {
        assert_eq!(normalize("  ＨÉLLO\tworld "), "héllo world");
    }
    #[test]
    fn inspects_real_headers() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/audio");
        let flac = inspect(&root.join("atlas.flac")).unwrap();
        assert_eq!(
            (flac.codec.as_str(), flac.rate, flac.depth),
            ("FLAC", Some(96_000), Some(24))
        );
        assert_eq!(
            inspect(&root.join("wrong-extension.mp3")).unwrap().codec,
            "FLAC"
        );
        assert!(inspect(&root.join("corrupted.flac")).is_err());
    }
    #[test]
    fn verifies_decoded_audio_and_rejects_partial_flac() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/audio");
        verify(&root.join("atlas.flac"), || false).unwrap();
        assert!(verify(&root.join("interrupted.part"), || false).is_err());
        assert!(verify(&root.join("atlas.flac"), || true).is_err());
    }
}
