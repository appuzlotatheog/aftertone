# Aftertone

Aftertone is a Linux desktop Soulseek music client with native Rust audio, playlists, favourites, listening history, and an offline library. It starts its own Nicotine+ worker. iTunes metadata lookup is optional.

## Install and launch

Install Git, Node.js 22.12+ with npm, a current stable Rust toolchain, Python 3.11+, GTK 3, WebKitGTK 4.1, ALSA and PipeWire development libraries, Clang/libclang, pkg-config, and a C toolchain. On Arch Linux:

```sh
sudo pacman -S --needed base-devel git nodejs npm python pkgconf gtk3 webkit2gtk-4.1 alsa-lib pipewire clang libsecret
```

Install Rust through [rustup](https://rustup.rs/) if needed. From a clone of this repository:

```sh
./scripts/start-linux.sh
```

The command fetches the pinned Nicotine+ source in the ignored `.runtime/` directory, builds Aftertone, and launches it. The first run needs internet access. To reuse a compatible Nicotine+ 3.4 checkout, set `AFTERTONE_NICOTINE_SOURCE` to its absolute path before running the script.

## Create an account or sign in

1. Open **Settings → Soulseek**. Enter your existing Soulseek username and password if you have an account.
2. To register, choose an unused username and password and click **Connect**. Soulseek registers an unused username on first successful login when registrations are open. Choose another username if the service rejects the password for a name already in use. Keep your password in a password manager. Soulseek does not provide a password reset.
3. **Remember in system keyring** is optional. On Linux this uses `secret-tool` and a running Secret Service keyring. Without it, the password stays in the current session.
4. Choose folders to share explicitly. In **Search**, submit a query, expand a result, choose an authorized recording, and click **Download** or **Download and play**. Follow progress under **Downloads**. Completed verified recordings appear in the library and can play offline.

[Nicotine+ account and protocol reference](https://nicotine-plus.org/doc/SLSKPROTOCOL.html#server-code-1) · [Soulseek network rules](https://www.slsknet.org/news/node/681)

## Test and develop

After the first launch command has fetched dependencies:

```sh
export AFTERTONE_NICOTINE_SOURCE="$PWD/.runtime/nicotine-plus"
npm run lint && npm test && npm run build
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --locked --manifest-path src-tauri/Cargo.toml --features custom-protocol --all-targets -- -D warnings
cargo test --locked --manifest-path src-tauri/Cargo.toml --features custom-protocol
cargo test --locked --manifest-path src-tauri/Cargo.toml --features custom-protocol real_core_lifecycle_offline -- --ignored
python3 tests/soulseek/loopback.py
cargo build --locked --release --manifest-path src-tauri/Cargo.toml --features custom-protocol
./src-tauri/target/release/aftertone
```

The loopback test requires local TCP sockets and uses a project-owned FLAC. It exercises the real worker's login, peer search, transfer progress, and byte-identical completion. The Linux desktop was also tested for indexing, native playback, offline restart, and clean worker shutdown. **Public Soulseek login, search, and transfers still need verification with a locally entered account and an authorized test share.** Advanced client parity remains partial. Report reproducible issues without passwords, network addresses, or private file paths.

The React UI uses Tauri commands to reach the Rust backend. The Python worker uses private, versioned stdio pipes. SQLite stores local library data and settings. Managed downloads may be evicted according to storage settings. Files in external download folders, permanent copies, and manually imported songs stay outside that policy.

The worker adapter is GPL-3.0-or-later. Nicotine+ source is fetched separately. See the [GPL text](companion/nicotine/COPYING) and [dependency notices](docs/THIRD_PARTY_LICENSES.md) before redistributing.
