# Repository audit

The workspace is the Linux home directory with multiple unrelated projects. The new project is isolated under `aftertone/`. The sibling `nicotine-plus/` checkout started clean on `master` at `f5a32aba1b85920ef3e9eaaf8b2b54aeee173f35`, version `3.4.0.dev2`. The checkout remained clean after implementation.

| Upstream path | Observed behavior and implications |
| --- | --- |
| `pynicotine/core.py` | Full init loads configuration, enables events, constructs network, shares, search, transfers and plugins. Start emits `start`. Quit schedules network shutdown before `quit` writes configuration. Avoid sharing one configuration between processes. |
| `pynicotine/headless/application.py` | Headless is the full client with a CLI event loop. It is neither a standalone protocol library nor a documented RPC API. |
| `pynicotine/events.py` | In-process events use a known event registry, queue cross-thread work to the main thread, and order shutdown callbacks. Private subscribers are subject to upstream changes. |
| `pynicotine/pluginsystem.py` | `BasePlugin.download_finished_notification(user, virtual_path, real_path)` is an appropriate observation hook. Start and upload hooks also exist. There is no equivalent documented transfer-progress or cancellation RPC. |
| `pynicotine/search.py`, `slskmessages.py` | Search responses are correlated by token and advertise optional audio attributes, slot availability, upload speed and queue depth. The full client handles search requests from other peers. |
| `pynicotine/downloads.py` | Active downloads use an incomplete folder. Completion closes and moves the file before the plugin notification. The app can watch the final folder without access to transfers or credentials. |
| `pynicotine/uploads.py`, `shares.py` | The full client enforces peer permissions, bans, queue/slot limits, sharing groups and virtual path validation. Sharing and uploads stay in Nicotine+. |
| `pynicotine/config.py` | Incomplete, final, plugin, sharing and account settings belong to the client. Aftertone never reads or writes that configuration. |

A native file watcher with periodic reconciliation can coexist with the unmodified client. An opt-in plugin can send small versioned filesystem messages through a private same-user inbox. This keeps all searches, queues, progress, cancellation and sharing controls in the full client. The watcher confirms size and modification time over multiple observations. It remains useful without the plugin.

Nicotine+ is GPL-3.0-or-later. It is a separately installed dependency and no upstream source is bundled. If redistributing it, review the GPL notice, corresponding-source and redistribution requirements. Any plugin distributed as a Nicotine+ derivative needs compatible licensing. Soulseek requires authorized transfers and restricts automation and incomplete clients. See [Soulseek rules](https://www.slsknet.org/news/node/681).

Initial host is Arch-like Linux on Wayland. Rust 1.100, Node 26, Python 3.14, FFmpeg, GTK 3, WebKitGTK 4.1, ALSA and PipeWire development libraries are present. The sandbox restricted the session sockets. Windows and macOS use platform backends through CPAL and require separate build and hardware validation.
