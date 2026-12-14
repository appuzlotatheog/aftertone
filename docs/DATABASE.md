# Database

Database location follows the OS application data directory. On Linux the default is the XDG data directory for `local.aftertone.music`. Debug runs can override it with `AFTERTONE_DEV_DATA`.

The initial migration enables normalized artists, albums, tracks, recordings, and audio file properties. Each file has one canonical path, provenance and a file stamp. Multiple versions can associate with one recording. A validly shaped MusicBrainz recording identifier takes precedence over normalized artist/title/release, track/disc position, and rounded duration. That fallback identity is a grouping aid. Transition eligibility additionally requires waveform checks. Artwork is sanitized and resized before persisting.

Playlist items and favourites refer to library entities. Playback history stores recent starts. Settings, last playback snapshot and queue persist independently of the React frontend. Transfer state and managed cache membership are stored separately from playback. Skipped or failed external transfers do not acquire cache entries. At launch, inconsistent in-progress transfer markers become interrupted.

Migrations are transactional and reject a more recent unknown schema. WAL mode, foreign keys, indexed track relationships and bounded queries are enabled. Copy the closed database or use SQLite’s backup API for a consistent backup. Imported user music stays on disk in its original location.
