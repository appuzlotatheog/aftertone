# Implementation status

Current product direction is Soulseek-first. See [Soulseek runtime and verification](SOULSEEK_RUNTIME.md) for the current architecture, limits, and test commands. The public-network connection, peer search, and authorized transfer acceptance checks require local account entry and have not been performed. Previous implementation notes follow for the retained local audio, library, and prototype.

| Milestone | Status | Scope |
| --- | --- | --- |
| M0 Audit | Implemented and checked | Sibling Nicotine+ revision, lifecycle, plugin events, transfer and sharing components were inspected. The checkout remains clean. |
| M1 Design and foundation | Implemented and checked | Tauri 2 shell, React, TypeScript, Vite, bundled Inter, dark/light tokens, reduced motion and original artwork treatments. |
| M2 Browsing | Implemented | Home, real album and artist browsing, search, library, playlists, favourites, history, empty states and contextual row actions. Windowed track rows and responsive layouts. |
| M3 Local native playback | Implemented and checked on virtual Linux output | Imported audio is decoded by Symphonia, buffered in Rust, and sent to CPAL. FLAC playback and WAV/MP3 decoding are covered by tests and fixtures. |
| M4 Persistence | Implemented | SQLite migrations, canonical file indexing, quality variants, history, queue, playlists, favourites, artwork and settings. Resume after restarting uses the saved position and starts paused. |
| M5 Nicotine+ | Watcher and observer implemented | The app observes completed files in a configured folder. Optional local completion IPC and strict schema are in place. Isolated completed-file and duplicate-message recognition passed. Live companion installation has not been tested. Peer search, progress, cancellation and sharing remain under user control in Nicotine+. |
| M6 Authorized providers | Implemented with limited provider scope | Built-in iTunes metadata and native Audius playback, plus private HTTP JSON catalogues, native range playback and one explicit concurrent acquisition with verification and progress. Live iTunes searches and Audius playback passed, as did restart persistence for online history. Private HTTP catalogue, range access and acquisition passed on loopback. Authenticated providers, protected playback, download pause/resume and bandwidth shaping are unavailable. |
| M7 Source transition | Implemented and checked on a virtual output | Original same-master MP3/FLAC fixture, throttled transfer, packet and waveform verification, per-session handoff and a 25 ms PCM crossfade. Automatic transitions are limited to this prototype. |
| M8 Audio output | Partially implemented | Device list, selection, seek, software volume, Direct mode rate request, and signal inspection. Exclusive output, gapless queue handoff, high-quality resampler validation and bit-perfect proof are pending. |
| M9 Managed storage | Partially implemented | Separate managed storage, cache cap, deterministic retention, pin/unpin, permanent copies, grace controls and transactional indexing. Cache directory is app-owned and fixed. The score uses plays, recency, favourites and playlist membership. Skip/completion/replacement factors are pending. |
| M10 Settings and UI | Implemented with capability limits | First-run setup, settings views, queue and lyrics panels, Now Playing and fullscreen toggle, storage and sources. Lyrics are local sidecars. An online stream is explicitly selected. |
| M11 Verification and packaging | In progress for additional platforms | Linux debug and optimized release builds, desktop smoke test, source-level documentation, synthetic benchmark, and packaging configuration. Cross-platform installers, signing, hardware audio and full performance profiling are pending. |

## Known limits

- The public product workflow keeps Soulseek searches and transfers in the user's full Nicotine+ client. Credentials and sharing configuration stay there.
- The library snapshot is capped at 50,000 tracks. The artwork shelf caps the number of groups displayed. Further pagination and large-library performance profiling are pending.
- The engine reports the rate and format opened through the audio host. System mixing and hardware behavior remain unverified.
- The HTTP stream uses validated, bounded range reads. Stall/recovery tolerance has not been benchmarked across real external servers. No visible YouTube integration is included.
- The onboarding storage path covers permanent copies. Managed files currently stay in the app-owned cache. Network metering is a manual preference.
- Standard output uses the Rodio converter where source and output rates differ. ALAC, AAC and Vorbis are decoder-enabled and need broader fixture coverage. Opus is unavailable.

- Native pointer seeking was verified in the expanded player. The footer command was verified in Chromium, and the isolated WebKitGTK footer pointer check remains unresolved.
