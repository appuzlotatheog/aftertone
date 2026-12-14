use crate::{http_audio::RangeAudio, library::Track, media::Result};
use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    FromSample, SampleFormat, SizedSample,
};
use rodio::{decoder::Decoder, source::UniformSourceIterator, Source};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    num::{NonZeroU16, NonZeroU32},
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed},
        mpsc, Arc, Mutex,
    },
    time::Duration,
};

#[derive(Clone, Serialize, Deserialize, Default, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Idle,
    Buffering,
    PlayingLocal,
    Paused,
    Seeking,
    Stopped,
    Failed,
    PlayingStream,
    PreparingLocal,
    SwitchingSource,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Playback {
    pub session: u64,
    pub track: Option<i64>,
    #[serde(default)]
    pub stream_track: Option<Track>,
    #[serde(default)]
    pub online_queue: Vec<Track>,
    pub phase: Phase,
    pub position: f64,
    pub queue: Vec<i64>,
    pub cursor: usize,
    pub volume: f32,
    pub shuffle: bool,
    pub repeat: u8,
    pub output: Option<Output>,
    pub problem: Option<String>,
}
impl Default for Playback {
    fn default() -> Self {
        Self {
            session: 0,
            track: None,
            stream_track: None,
            online_queue: Vec::new(),
            phase: Phase::Idle,
            position: 0.0,
            queue: Vec::new(),
            cursor: 0,
            volume: 0.8,
            shuffle: false,
            repeat: 0,
            output: None,
            problem: None,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Output {
    pub backend: String,
    pub device: String,
    pub requested_rate: u32,
    pub rate: u32,
    pub channels: u16,
    pub format: String,
    pub resampling: bool,
    pub latency_ms: Option<f64>,
}

#[derive(Serialize)]
pub struct DeviceInfo {
    pub id: String,
    pub label: String,
}
fn hosts() -> Vec<cpal::Host> {
    cpal::available_hosts()
        .into_iter()
        .filter_map(|id| cpal::host_from_id(id).ok())
        .collect()
}
fn device_id(device: &cpal::Device) -> Option<String> {
    device.id().ok().map(|id| id.to_string())
}
pub fn devices() -> Vec<DeviceInfo> {
    hosts()
        .iter()
        .flat_map(|host| {
            host.output_devices()
                .into_iter()
                .flatten()
                .filter_map(|device| {
                    Some(DeviceInfo {
                        id: device_id(&device)?,
                        label: format!(
                            "{} · {}",
                            device.description().ok()?.name(),
                            host.id().name()
                        ),
                    })
                })
                .collect::<Vec<_>>()
        })
        .collect()
}
fn select_device(id: Option<&str>) -> Result<(cpal::Host, cpal::Device)> {
    if let Some(id) = id {
        for host in hosts() {
            if let Some(device) = host
                .output_devices()
                .into_iter()
                .flatten()
                .find(|device| device_id(device).as_deref() == Some(id))
            {
                return Ok((host, device));
            }
        }
        return Err("The selected audio device is unavailable".into());
    }
    for host in hosts()
        .into_iter()
        .filter(|host| host.id().name().eq_ignore_ascii_case("pipewire"))
    {
        if let Some(device) = host.default_output_device() {
            return Ok((host, device));
        }
    }
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or("No default audio output is available")?;
    Ok((host, device))
}

pub type Samples = Box<dyn Iterator<Item = f32> + Send>;
pub fn decode(path: &Path, rate: u32, channels: u16, position: f64) -> Result<(Samples, u32)> {
    let file = File::open(path).map_err(|_| "Audio file is unavailable")?;
    let source = Decoder::try_from(file).map_err(|_| "Audio decoder rejected the file")?;
    prepare(source, rate, channels, position)
}
fn prepare(
    mut source: impl Source + Send + 'static,
    rate: u32,
    channels: u16,
    position: f64,
) -> Result<(Samples, u32)> {
    let source_rate = source.sample_rate().get();
    if position > 0.0 {
        source
            .try_seek(Duration::from_secs_f64(position))
            .map_err(|_| "This audio source could not seek")?;
    }
    let target_channels = NonZeroU16::new(channels).ok_or("Invalid channel count")?;
    let target_rate = NonZeroU32::new(rate).ok_or("Invalid sample rate")?;
    Ok((
        Box::new(UniformSourceIterator::new(
            source,
            target_channels,
            target_rate,
        )),
        source_rate,
    ))
}
fn connect_source(
    track: &Track,
    rate: u32,
    channels: u16,
    position: f64,
) -> Result<(Samples, u32)> {
    if let Some(url) = &track.stream {
        let reader = if track.origin == "audius" {
            RangeAudio::audius(url)?
        } else {
            RangeAudio::open(url)?
        };
        let size = reader.len();
        let source = Decoder::builder()
            .with_data(std::io::BufReader::new(reader))
            .with_byte_len(size)
            .with_seekable(true)
            .with_gapless(true)
            .build()
            .map_err(|_| "Audio decoder rejected the HTTP stream")?;
        prepare(source, rate, channels, position)
    } else {
        decode(&track.path, rate, channels, position)
    }
}

#[derive(Default)]
struct Control {
    paused: AtomicBool,
    failed: AtomicBool,
    frames: AtomicU64,
    latency_micros: AtomicU64,
    volume: AtomicU32,
}
struct AudioStream {
    _stream: cpal::Stream,
    producer: rtrb::Producer<f32>,
    decoder: Samples,
    control: Arc<Control>,
    output: Output,
    track: Track,
    start: f64,
    eof: bool,
    next: Option<Transition>,
    local_track: Option<Track>,
    pushed: u64,
    switched_frame: Option<u64>,
    pending: Vec<f32>,
}
struct Transition {
    incoming: Samples,
    length: usize,
    offset: usize,
}

impl AudioStream {
    fn open(
        track: Track,
        pos: f64,
        volume: f32,
        paused: bool,
        device_id: Option<&str>,
        direct: bool,
    ) -> Result<Self> {
        let (host, device) = select_device(device_id)?;
        let native = device
            .default_output_config()
            .map_err(|_| "Could not open the output format")?;
        let requested_rate = if direct {
            track.rate.unwrap_or(native.sample_rate())
        } else {
            native.sample_rate()
        };
        let selected = if direct {
            device
                .supported_output_configs()
                .ok()
                .and_then(|configs| {
                    configs
                        .filter(|cfg| {
                            cfg.min_sample_rate() <= requested_rate
                                && requested_rate <= cfg.max_sample_rate()
                        })
                        .filter(|cfg| Some(cfg.channels() as u8) == track.channels)
                        .filter(|cfg| {
                            matches!(
                                cfg.sample_format(),
                                SampleFormat::F32 | SampleFormat::I32 | SampleFormat::I16
                            )
                        })
                        .max_by_key(|cfg| match cfg.sample_format() {
                            SampleFormat::I32 => 2,
                            SampleFormat::F32 => 1,
                            _ => 0,
                        })
                })
                .map(|cfg| cfg.with_sample_rate(requested_rate))
                .unwrap_or(native)
        } else {
            native
        };
        let config = selected.config();
        let (decoder, source_rate) =
            connect_source(&track, config.sample_rate, config.channels, pos)?;
        let (producer, consumer) =
            rtrb::RingBuffer::new((config.sample_rate as usize / 5) * config.channels as usize);
        let control = Arc::new(Control::default());
        control.paused.store(paused, Relaxed);
        control
            .volume
            .store((if direct { 1.0 } else { volume }).to_bits(), Relaxed);
        let stream = match selected.sample_format() {
            SampleFormat::F32 => output_stream::<f32>(&device, config, consumer, &control),
            SampleFormat::I16 => output_stream::<i16>(&device, config, consumer, &control),
            SampleFormat::I32 => output_stream::<i32>(&device, config, consumer, &control),
            SampleFormat::F64 => output_stream::<f64>(&device, config, consumer, &control),
            SampleFormat::U16 => output_stream::<u16>(&device, config, consumer, &control),
            _ => return Err("This output sample format is unsupported".into()),
        }?;
        let output = Output {
            backend: host.id().name().into(),
            device: device
                .description()
                .ok()
                .map(|d| d.name().to_owned())
                .unwrap_or_else(|| "System audio".into()),
            requested_rate,
            rate: config.sample_rate,
            channels: config.channels,
            format: selected.sample_format().to_string(),
            resampling: source_rate != config.sample_rate,
            latency_ms: None,
        };
        let mut audio = Self {
            _stream: stream,
            producer,
            decoder,
            control,
            output,
            track,
            start: pos,
            eof: false,
            next: None,
            local_track: None,
            pushed: 0,
            switched_frame: None,
            pending: Vec::with_capacity(config.sample_rate as usize / 5 * config.channels as usize),
        };
        audio.fill();
        audio
            ._stream
            .play()
            .map_err(|_| "Could not start the audio output")?;
        Ok(audio)
    }

    fn fill(&mut self) {
        if self.eof {
            return;
        }
        let channels = self.output.channels as usize;
        self.pending.clear();
        let available = self.producer.slots();
        for _ in 0..(available - available % channels) {
            if self
                .next
                .as_ref()
                .is_some_and(|next| next.offset >= next.length)
            {
                if let Some(next) = self.next.take() {
                    self.decoder = next.incoming;
                    self.switched_frame =
                        Some((self.pushed + self.pending.len() as u64) / channels as u64);
                }
            }
            let Some(outgoing) = self.decoder.next() else {
                self.eof = true;
                break;
            };
            let sample = if let Some(next) = &mut self.next {
                let mix = (next.offset / channels) as f32 / (next.length / channels) as f32;
                let incoming = next.incoming.next().unwrap_or(outgoing);
                next.offset += 1;
                outgoing * (1.0 - mix) + incoming * mix
            } else {
                outgoing
            };
            self.pending.push(sample);
        }
        let whole_frames = self.pending.len() - self.pending.len() % channels;
        if self
            .producer
            .push_entire_slice(&self.pending[..whole_frames])
            .is_ok()
        {
            self.pushed += whole_frames as u64;
        }
    }

    fn position(&self) -> f64 {
        let emitted = self.control.frames.load(Relaxed) as f64 / self.output.rate as f64;
        let latency = self.control.latency_micros.load(Relaxed) as f64 / 1_000_000.0;
        self.start + (emitted - latency).max(0.0)
    }
}

fn output_stream<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut consumer: rtrb::Consumer<f32>,
    control: &Arc<Control>,
) -> Result<cpal::Stream> {
    let state = Arc::clone(control);
    let failure = Arc::clone(control);
    let channels = config.channels as usize;
    device
        .build_output_stream(
            config,
            move |buffer: &mut [T], info| {
                let timestamp = info.timestamp();
                {
                    let delay = timestamp.playback.duration_since(timestamp.callback);
                    state
                        .latency_micros
                        .store(delay.as_micros() as u64, Relaxed);
                }
                let paused = state.paused.load(Relaxed);
                let volume = f32::from_bits(state.volume.load(Relaxed));
                let mut sent = 0;
                for sample in buffer {
                    let value = if paused {
                        0.0
                    } else if let Ok(value) = consumer.pop() {
                        sent += 1;
                        value * volume
                    } else {
                        0.0
                    };
                    *sample = T::from_sample(value);
                }
                state.frames.fetch_add((sent / channels) as u64, Relaxed);
            },
            move |_| {
                failure.failed.store(true, Relaxed);
            },
            Some(Duration::from_secs(3)),
        )
        .map_err(|_| "Could not open the audio device".into())
}

pub enum Message {
    Start(Box<Track>, Box<Playback>, Option<String>, bool),
    Pause,
    Resume,
    Stop,
    Seek(f64),
    Volume(f32),
    Config(Option<String>, bool),
    Switch(u64, Box<Track>, i32),
    Transport(Vec<i64>, usize, bool, u8),
}

pub struct Engine {
    send: mpsc::SyncSender<Message>,
    state: Arc<Mutex<Playback>>,
}
impl Engine {
    pub fn new(initial: Playback, ended: impl Fn(Playback) + Send + 'static) -> Self {
        let (send, receive) = mpsc::sync_channel(64);
        let state = Arc::new(Mutex::new(initial.clone()));
        let shared = Arc::clone(&state);
        std::thread::spawn(move || run(receive, shared, initial, ended));
        Self { send, state }
    }
    pub fn state(&self) -> Playback {
        self.state.lock().unwrap().clone()
    }
    pub fn send(&self, message: Message) -> Result<()> {
        self.send
            .try_send(message)
            .map_err(|_| "Audio engine is busy".into())
    }
}

fn run(
    inbox: mpsc::Receiver<Message>,
    shared: Arc<Mutex<Playback>>,
    mut state: Playback,
    ended: impl Fn(Playback),
) {
    let mut active: Option<AudioStream> = None;
    let mut device = None;
    let mut direct = false;
    let mut recovery = true;
    loop {
        let request = inbox.recv_timeout(Duration::from_millis(8));
        let mut reopen = None;
        match request {
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Ok(Message::Start(track, next, target, mode)) => {
                state = *next;
                device = target;
                direct = mode;
                recovery = true;
                state.phase = Phase::Buffering;
                state.problem = None;
                reopen = Some((*track, state.position, false));
            }
            Ok(Message::Config(target, mode)) => {
                device = target;
                direct = mode;
                recovery = true;
                if let Some(current) = &active {
                    reopen = Some((
                        current.track.clone(),
                        current.position(),
                        state.phase == Phase::Paused,
                    ));
                }
            }
            Ok(Message::Pause) => {
                if let Some(current) = &active {
                    current.control.paused.store(true, Relaxed);
                    state.phase = Phase::Paused;
                }
            }
            Ok(Message::Resume) => {
                if let Some(current) = &active {
                    current.control.paused.store(false, Relaxed);
                    state.phase = if current.track.stream.is_some()
                        || current.track.origin == "fixture-stream"
                    {
                        Phase::PlayingStream
                    } else {
                        Phase::PlayingLocal
                    };
                }
            }
            Ok(Message::Stop) => {
                active = None;
                state.position = 0.0;
                state.phase = Phase::Stopped;
            }
            Ok(Message::Seek(pos)) => {
                if let Some(current) = &active {
                    reopen = Some((
                        current.track.clone(),
                        pos.clamp(0.0, (current.track.duration - 0.025).max(0.0)),
                        state.phase == Phase::Paused,
                    ));
                    state.phase = Phase::Seeking;
                }
            }
            Ok(Message::Volume(volume)) => {
                state.volume = volume;
                if let Some(current) = &active {
                    current
                        .control
                        .volume
                        .store((if direct { 1.0 } else { volume }).to_bits(), Relaxed);
                }
            }
            Ok(Message::Transport(queue, cursor, shuffle, repeat)) => {
                state.queue = queue;
                state.cursor = cursor;
                state.shuffle = shuffle;
                state.repeat = repeat;
            }
            Ok(Message::Switch(session, local, offset)) if session == state.session => {
                if let Some(current) = &mut active {
                    let steady_position = current.start
                        + current.pushed as f64
                            / current.output.channels as f64
                            / current.output.rate as f64;
                    let next_position = steady_position + offset as f64 / 48_000.0;
                    if next_position >= 0.0 && next_position + 0.15 < local.duration {
                        if let Ok((incoming, _)) = decode(
                            &local.path,
                            current.output.rate,
                            current.output.channels,
                            next_position,
                        ) {
                            let length = (current.output.rate as usize * 25 / 1000)
                                * current.output.channels as usize;
                            current.switched_frame = None;
                            current.next = Some(Transition {
                                incoming,
                                length,
                                offset: 0,
                            });
                            current.local_track = Some(*local);
                            if state.phase != Phase::Paused {
                                state.phase = Phase::SwitchingSource;
                            }
                        }
                    }
                }
            }
            Ok(Message::Switch(..)) => {}
        }
        if let Some(current) = &active {
            if current.control.failed.load(Relaxed) && reopen.is_none() {
                if recovery {
                    recovery = false;
                    device = None;
                    reopen = Some((
                        current.track.clone(),
                        current.position(),
                        state.phase == Phase::Paused,
                    ));
                } else {
                    active = None;
                    state.phase = Phase::Failed;
                    state.problem = Some("Audio device disconnected".into());
                }
            }
        }
        if let Some((track, pos, paused)) = reopen {
            *shared.lock().unwrap() = state.clone();
            active = None;
            match AudioStream::open(track, pos, state.volume, paused, device.as_deref(), direct) {
                Ok(stream) => {
                    state.phase = if paused {
                        Phase::Paused
                    } else if stream.track.origin == "fixture-stream"
                        || stream.track.stream.is_some()
                    {
                        Phase::PlayingStream
                    } else {
                        Phase::PlayingLocal
                    };
                    state.output = Some(stream.output.clone());
                    active = Some(stream);
                }
                Err(problem) => {
                    state.phase = Phase::Failed;
                    state.problem = Some(problem);
                    state.output = None;
                }
            }
        }
        let mut finished = false;
        if let Some(current) = &mut active {
            current.fill();
            state.position = current.position().min(current.track.duration);
            if let Some(output) = &mut state.output {
                let latency = current.control.latency_micros.load(Relaxed);
                output.latency_ms = (latency > 0).then_some(latency as f64 / 1000.0);
            }
            if current.switched_frame.is_some_and(|frame| {
                let latency = current.control.latency_micros.load(Relaxed)
                    * current.output.rate as u64
                    / 1_000_000;
                current.control.frames.load(Relaxed).saturating_sub(latency) >= frame
            }) {
                current.switched_frame = None;
                if let Some(local) = current.local_track.take() {
                    state.track = Some(local.id);
                    if let Some(output) = &mut state.output {
                        output.resampling = local.rate.is_some_and(|rate| rate != output.rate);
                    }
                    current.track = local;
                    if state.phase != Phase::Paused {
                        state.phase = Phase::PlayingLocal;
                    }
                }
            }
            finished =
                current.eof && current.producer.slots() == current.producer.buffer().capacity();
        }
        if finished {
            active = None;
            state.phase = Phase::Stopped;
        }
        *shared.lock().unwrap() = state.clone();
        if finished {
            ended(state.clone());
        }
    }
}

pub fn queue_next(state: &Playback, direction: i32, automatic: bool) -> Option<usize> {
    let len = state.queue.len();
    if len == 0 {
        return None;
    }
    if automatic && state.repeat == 1 {
        return Some(state.cursor);
    }
    if state.shuffle && direction > 0 && len > 1 {
        let offset = 1 + (state.session.wrapping_mul(2_654_435_761) as usize % (len - 1));
        return Some((state.cursor + offset) % len);
    }
    let index = state.cursor as i64 + direction as i64;
    if index >= 0 && index < len as i64 {
        return Some(index as usize);
    }
    if state.repeat == 2 || !automatic {
        return Some(index.rem_euclid(len as i64) as usize);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn queue_boundary_and_repeats() {
        let mut state = Playback {
            queue: vec![13, 72],
            cursor: 1,
            ..Playback::default()
        };
        assert_eq!(queue_next(&state, 1, true), None);
        state.repeat = 2;
        assert_eq!(queue_next(&state, 1, true), Some(0));
        state.repeat = 1;
        assert_eq!(queue_next(&state, 1, true), Some(1));
    }
    #[test]
    fn decoding_and_seeking() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/audio");
        let (mut source, rate) = decode(&root.join("atlas.flac"), 48_000, 2, 2.0).unwrap();
        assert_eq!(rate, 96_000);
        assert!(source.by_ref().take(1000).any(|value| value.abs() > 0.01));
    }
    #[test]
    #[ignore = "decodes real Audius audio over the network"]
    fn live_audius_decodes_and_seeks() {
        let reader = RangeAudio::audius("ZRRBr6").unwrap();
        let size = reader.len();
        let mut decoder = Decoder::builder()
            .with_data(std::io::BufReader::new(reader))
            .with_byte_len(size)
            .with_seekable(true)
            .with_gapless(true)
            .build()
            .unwrap();
        let first: Vec<_> = decoder.by_ref().take(500_000).collect();
        assert_eq!(first.len(), 500_000);
        assert!(first.iter().any(|sample| sample.abs() > 0.001));
        decoder.try_seek(Duration::from_secs(40)).unwrap();
        let later: Vec<_> = decoder.take(12_000).collect();
        assert_eq!(later.len(), 12_000);
        assert!(later.iter().any(|sample| sample.abs() > 0.001));
        println!("Audius ranges decoded at start and 40 seconds");
    }
}
