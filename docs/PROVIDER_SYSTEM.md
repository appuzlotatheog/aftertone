# Sources and provider configuration

Aftertone provides local library playback, a user-operated Nicotine+ completed folder, and an authorized HTTP provider, built-in iTunes metadata, and Audius playback. Nicotine+ observation uses the full companion client. See [the companion instructions](NICOTINE_INTEGRATION.md).


## Built-in online discovery

Search finds songs, artists and albums through the public iTunes catalogue. Those results carry metadata and never start a preview or stream. Open an artist for albums or an album for its tracks. Audius results appear in their own section. **Explore** loads trending tracks and eligible Audius recordings stream through the native player. The Audius stream queue and recently played list stay inside Aftertone. Provider jobs are cancellable and cached in memory for ten minutes.

External services receive the search text or requested track identifier. Online history is stored locally. These integrations do not require a personal account or a custom catalogue.

## HTTP catalogue

In **Settings → Sources**, enter a JSON catalogue URL. HTTPS is accepted, and plain HTTP is accepted for the loopback host. Requests follow no redirects. URLs with credentials, query parameters or fragments are rejected. Use an authorized server and material you have rights to stream or save. The provider currently has no authenticated account implementation or credential storage.

```json
[
  {
    "title": "Atlas",
    "artist": "The Meridian",
    "album": "Field Notes",
    "url": "http://127.0.0.1:8765/atlas.flac",
    "stream_url": "http://127.0.0.1:8765/atlas.mp3",
    "duration": 18
  }
]
```

The catalogue is a JSON array with up to 2,500 recordings and a 512 KiB cap. The `url` field specifies the authorized file for explicit download. An optional `stream_url` plus duration in seconds exposes **Play stream**. Streaming requires HTTP 206 with valid `Content-Range` byte responses. Strong ETags or Last-Modified values are used with If-Range when provided. Playback requests bounded 512 KiB ranges. Generic static servers may need range support enabled.

Search matches the catalogue after it is loaded. The UI does not initiate network downloads on ordinary searches or playback. Explicit HTTP downloads use a single managed transfer, bounded retries on server/network connection failure, progress, a partial file, format/decoder validation, and atomic finalization. Interrupted transfers permit a fresh explicit request. Pause/resume, configurable bandwidth limits and authenticated integrations have no current UI capability. The metered setting is a manual block on provider streams and downloads.

Local sidecar lyrics use UTF-8 `.lrc` files beside an imported file. No online lyrics provider or visible YouTube integration is configured.
