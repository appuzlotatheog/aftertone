# Architecture

Tauri provides the native window, process boundary and restricted IPC. React and Zustand render shared library and playback state. Browser rendering does not decode or output audio. A production build loads local assets and disables remote script and frame sources. The main window can subscribe to library updates. No shell, broad filesystem plugin, HTTP plugin or remote webview capability is granted.

Native commands validate operations and use database IDs for media, lyrics, artwork, and playback. The native folder chooser supplies import roots. Audio has a dedicated worker and lock-free sample ring. A desktop command can submit a transport update without waiting on a device callback. Local indexing, the HTTP catalogue, HTTP transfers and the companion watcher use background threads. SQLite runs in WAL mode with foreign keys enabled. User history remains local.

## Layout

- `src/` contains routed views, themed UI, native bindings and playback controls.
- `src-tauri/src/desktop.rs` is the native command boundary and owns application lifecycle.
- `audio.rs`, `http_audio.rs` and `transition.rs` handle playback, range input and synchronization.
- `media.rs` and `library.rs` parse actual file data and index libraries.
- `providers.rs`, `storage.rs` and `companion.rs` handle explicitly authorized acquisition and storage.
- `companion/nicotine/` contains the opt-in client observer plugin.
- `fixtures/` contains original synthetic test assets.

Tauri, React, Vite, Zustand, CPAL, Symphonia, reqwest, Lofty and rusqlite are used with lockfiles. CSS custom properties and Lucide keep the component system small. Plain CSS and native HTML controls provide the design tokens and accessible control behavior without Tailwind or an animation library. The decoder adapter uses Rodio sources around Symphonia, while CPAL owns output and a Rust ring owns buffering. Playback uses a dedicated synchronous worker and bounded messages. Tauri uses its Tokio-backed runtime for desktop background commands.

## Platform notes

Linux prefers PipeWire when a default PipeWire device is available. ALSA remains available as a host and fallback. Windows and macOS use CPAL’s platform host and Tauri’s system webview. Their build, bundles and devices require target-machine validation.
