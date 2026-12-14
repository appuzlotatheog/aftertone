# Integrated Soulseek runtime

Aftertone starts a Python worker automatically. The worker loads Nicotine+ 3.4 from the sibling checkout, or from a system Python installation. For other layouts, set `AFTERTONE_NICOTINE_SOURCE` to the absolute directory containing `pynicotine/`. Linux uses `python3` by default. Set `AFTERTONE_PYTHON` to choose a different Python 3.11+ executable.

The worker owns the full Nicotine+ core and exchanges bounded, versioned JSON messages on its private stdin and stdout. It does not start a local control server or an external GUI. The worker config, download journal, and partial files live under Aftertone's application data directory. Account passwords are kept in memory and passed to Nicotine+ transiently. Optional persistent storage uses Linux Secret Service through `secret-tool`. A missing or unavailable keyring leaves the password in memory only. Enter credentials in **Settings → Soulseek**.

Peer files and metadata stay distinct. Search requires an explicit submission and displays actual reported attributes as they arrive. Choose a source and confirm its authorization to download. Completed files go through decoded verification and SQLite indexing. **Download and play** starts the native engine when the original playback request is still current. Files in the app-owned download directory participate in managed eviction. Downloads to a chosen external directory and permanent copies are outside that eviction policy.

Nicotine+ is GPL-3.0-or-later. This workspace release uses the existing source checkout without bundling or modifying it. The worker adapter source carries GPL-3.0-or-later. Redistribution requires reviewing the applicable notices and corresponding-source obligations. Soulseek requires authorized sharing and full client participation. The advanced UI provides basic peer browsing, uploads, sharing, user/room messaging, wishlist configuration, blocking and privilege status. Full UI parity with Nicotine+ remains incomplete. [Soulseek rules](https://www.slsknet.org/news/node/681)

## Independent validation

```sh
# Real core startup, shutdown, and recovery in an isolated data directory.
cargo test --manifest-path src-tauri/Cargo.toml --features custom-protocol \
  real_core_lifecycle_offline -- --ignored --nocapture
# Controlled TCP server and peer, using Aftertone's own FLAC.
python3 tests/soulseek/loopback.py
```

The controlled test exchanges wire messages through the real Nicotine+ core and checks login, search, peer result delivery, selected download, intermediate byte counts, and byte-identical completion. The native desktop also completed a user-selected transfer against these controlled endpoints. It verified and indexed the 16-bit / 44.1 kHz FLAC, played it through virtual PipeWire, reopened it offline after restart, and shut down without leaving its Python worker running. These tests do not contact the public Soulseek server. Public network validation requires the user's credentials entered in the local app and a permitted test share.
