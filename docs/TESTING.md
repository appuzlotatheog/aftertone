# Testing

Run the commands in the [README](../README.md) for formatting, Clippy, Rust tests, frontend type checking, ESLint and the production frontend build. The default Rust suite uses synthetic local fixtures and does not contact music services.

Two additional checks are available.

```sh
cargo test --manifest-path src-tauri/Cargo.toml --features custom-protocol \
  synthetic_library_snapshot -- --ignored --nocapture
cargo test --manifest-path src-tauri/Cargo.toml --features custom-protocol \
  authorized_catalogue_range_and_download -- --ignored --nocapture
```

The first checks a 25,000-track SQLite dataset. On the development host, the debug snapshot query plus JSON serialization took about **846 ms** and produced **7.42 MB**. This is a single local measurement in a synthetic dataset. Frame rate and 50,000-track user interaction were not measured. The second command needs a private loopback listener and exercises catalogue parsing, range-backed audio access, a full download from the test server, and decoded verification.

## Native smoke test

On Linux with Xvfb, ImageMagick, Python, X11 XTest libraries, PipeWire, WirePlumber and a session bus, build the debug desktop binary then run the smoke test.

```sh
npm run build
cargo build --manifest-path src-tauri/Cargo.toml --features custom-protocol
dbus-run-session -- bash tests/native/smoke.sh
```

The script uses an isolated X11 display, SQLite store and virtual audio output. It imports synthetic fixture files, invokes playback controls by their screen locations, verifies native state from the test database, and captures normal and compact layouts. It also places a complete FLAC, an interrupted file and duplicate events into test directories to exercise completed-file recognition. Set `AFTERTONE_TEST_DISPLAY` if the default test display is in use. Results and captures are placed in a newly created temporary directory.

## Test scope

Rust checks cover migrations, duplicate imports, Unicode metadata normalization, actual media headers, decoder integrity checks, seeking, repeat and queue boundaries, source matching and correlation, interrupted copies, cache path protection, provider failures and restart recovery, HTTP range validation, and companion message schema validation. Frontend tests cover format labels, durations, storage units and normalized search. Fixtures include high-resolution and standard FLAC, WAV, same-master MP3, leading silence, alternate audio, short edit, corruption, misleading extension and interrupted transfer data.

The application was launched with Linux WebKitGTK and virtual PipeWire output. The smoke run verified fixture import, local playback, pause, pointer seeking in the expanded player while paused, the MP3-to-FLAC handoff in one session, and completed-file recognition with duplicate messages. The captured stereo PipeWire stream used 48 kHz. In one 13.97-second capture the active audio lasted 11.99 seconds and the longest exact-silence run inside that active span was one sample. The footer emitted the expected seek command in a Chromium renderer check. Pointer input on that footer control did not change the playback position in the isolated Linux WebKitGTK run. Keyboard seeking and the expanded native control were verified. This capture measures silence dropouts for that fixture. It does not establish perceptual transparency, sample-exact synchronization, or hardware behavior. Hardware playback, physical device disconnection, Windows and macOS have not been validated. The live Soulseek network and credentials were not used for testing.

## Built-in online providers

Run `cargo test --manifest-path src-tauri/Cargo.toml --features custom-protocol live_ -- --ignored --nocapture` with network access. The live tests check all three named iTunes recordings and decode real Audius PCM before and after a seek. The Linux desktop check used an empty library and a private PipeWire sink. It measured nonzero PCM, exercised pause, resume and seeking, advanced the Audius queue and confirmed online history and onboarding state after restart. It did not use a fixture or save the provider's audio.
