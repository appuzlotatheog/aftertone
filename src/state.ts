import { create } from 'zustand';
import { defaults, type Diagnostics, type Playback, type RemoteTrack, type Snapshot, type Transfer } from './types';

type Native = {
  core: { invoke<T>(command: string, args?: object): Promise<T> };
  event: { listen(name: string, fn: () => void): Promise<() => void> };
};
const native = (window as Window & { __TAURI__?: Native }).__TAURI__;
export const desktop = Boolean(native);
export function call<T>(command: string, args?: object): Promise<T> {
  return native?.core.invoke<T>(command, args) ?? Promise.reject(new Error('Open the desktop application to use this feature.'));
}
export const emptyPlayback: Playback = { session: 0, track: null, stream_track: null, online_queue: [], phase: 'idle', position: 0, queue: [], cursor: 0,
  volume: 0.8, shuffle: false, repeat: 0, output: null, problem: null };
interface Store {
  activeTransfers: number; library: Snapshot; playback: Playback; remote: RemoteTrack[]; notice: string; diagnostics: Diagnostics | null;
}
export const useApp = create<Store>(() => ({
  activeTransfers: 0, library: { tracks: [], playlists: [], settings: defaults },
  playback: emptyPlayback, remote: [], notice: '', diagnostics: null,
}));
export function notice(message: string) {
  useApp.setState({ notice: message });
  window.setTimeout(() => { if (useApp.getState().notice === message) useApp.setState({ notice: '' }); }, 4600);
}
export async function refresh() {
  try { useApp.setState({ library: await call<Snapshot>('snapshot') }); }
  catch (err) { if (desktop) notice(String(err)); }
}
export async function run<T>(command: string, args?: object, update = false): Promise<T | undefined> {
  try {
    const result = await call<T>(command, args);
    if (update) await refresh();
    return result;
  } catch (err) {
    notice(String(err));
    return undefined;
  }
}
export function connect() {
  if (!native) return () => undefined;
  void refresh();
  void call<Diagnostics>('diagnostics').then(diagnostics => useApp.setState({ diagnostics })).catch(err => notice(String(err)));
  const events = native.event.listen('library-changed', () => void refresh());
  const transfers = window.setInterval(() => {
    void call<Transfer[]>('transfers').then(items => useApp.setState({
      activeTransfers: items.filter(transfer => ['starting','downloading'].includes(transfer.state)).length,
    })).catch(() => undefined);
  }, 1200);
  let updating = false;
  const timer = window.setInterval(async () => {
    if (updating) return;
    updating = true;
    try {
      const playback = await call<Playback>('playback');
      const previous = useApp.getState().playback;
      useApp.setState({ playback });
      if (playback.session !== previous.session || playback.track !== previous.track) void refresh();
    } catch (err) { console.warn(String(err)); }
    finally { updating = false; }
  }, 240);
  return () => { window.clearInterval(timer); window.clearInterval(transfers); void events.then(remove => remove()).catch(() => undefined); };
}
