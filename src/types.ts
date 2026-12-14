export interface Track {
  id: number; recording: number; album_id: number; artist_id: number;
  title: string; artist: string; album: string; duration: number; codec: string;
  rate: number | null; depth: number | null; channels: number | null;
  favourite: boolean; artwork: boolean; remote_artwork?: string | null; origin: string; added: number; played: number | null;
}
export interface Playlist { id: number; name: string; items: number[] }
export interface Settings {
  onboarded: boolean; theme: 'dark' | 'light'; quality: string; strict: boolean;
  custom_rate: number; custom_depth: number; behaviour: string; direct: boolean; device: string | null;
  music_folder: string | null; watch_folder: string | null; cache_mb: number; grace_hours: number; auto_cache: boolean; metered: boolean;
}
export interface Snapshot { tracks: Track[]; playlists: Playlist[]; settings: Settings }
export interface Output {
  backend: string; device: string; requested_rate: number; rate: number; channels: number;
  format: string; latency_ms: number | null; resampling: boolean;
}
export interface Playback {
  session: number; track: number | null; stream_track: Track | null; online_queue: Track[]; phase: string; position: number; queue: number[];
  cursor: number; volume: number; shuffle: boolean; repeat: number; output: Output | null; problem: string | null;
}
export interface Device { id: string; label: string }
export interface Transfer { id: number; title: string; state: string; bytes: number; total: number | null; file: number | null; rate: number | null }
export interface Storage {
  bytes: number; limit: number;
  entries: { id: number; title: string; size: number; pinned: boolean; eligible: boolean; reason: string; score: number }[];
}
export interface RemoteTrack { title: string; artist: string; album: string; url: string; stream_url?: string | null; duration?: number | null }
export interface Diagnostics {
  version: string; os: string; fixtures: boolean;
  provider: { catalogue: boolean; acquisition: boolean; playback: boolean; lyrics: boolean; observation: boolean };
}
export const PRODUCT = 'Aftertone';
export const defaults: Settings = { onboarded: false, theme: 'dark', quality: 'any', strict: false, custom_rate: 96000,
  custom_depth: 24, behaviour: 'local', direct: false, device: null, music_folder: null, watch_folder: null,
  cache_mb: 2048, grace_hours: 24, auto_cache: true, metered: false };
