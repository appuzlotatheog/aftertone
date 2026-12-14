import { useMemo, useState, type FormEvent } from 'react';
import { create } from 'zustand';
import { AudioLines, Download, FolderOpen, Radio, Search } from 'lucide-react';
import { Art, Empty, Pill, play } from './components';
import { bytes, time } from './format.mjs';
import { call, desktop, notice, run, useApp } from './state';

interface Source {
  id: string; peer: string; path: string; name: string; format: string; size: number;
  slots: boolean | null; speed: number | null; queue: number | null; duration: number | null;
  bitrate: number | null; rate: number | null; depth: number | null;
}
interface Transfer {
  id: string; peer: string; name: string; status: string; bytes: number; size: number;
  speed: number; eta: number | null; position: number | null; indexed?: number | null; complete?: boolean; error?: string;
}
interface Overview {
  core: string; state: string; problem: string | null; username: string; port: number | null; port_status: string | null; configured_port: number; privileges: number | null;
  shares: string[]; directory: string; upload_limit: number; download_limit: number;
  generation: number; next: number; total: number; results: Source[];
  transfers: Transfer[]; uploads: Transfer[];
  peer: string | null; peer_status: string; peer_files: Source[];
  messages: { room: string; peer: string; body: string }[]; rooms: string[];
  wishes: string[]; wish_files: Source[]; blocked: string[]; ignored: string[];
}
interface SoulseekState {
  status?: Overview; rows: Source[]; error?: string; query: string; searching: boolean; pending?: string;
}
const useSoulseek = create<SoulseekState>(() => ({ rows: [], query: '', searching: false }));
let pendingPoll = false;
let revision = 0;

async function poll() {
  if (!desktop || pendingPoll) return;
  pendingPoll = true;
  const version = revision;
  const previous = useSoulseek.getState();
  try {
    const next = await call<Overview>('soulseek_request', { op: 'snapshot', body: {
      generation: previous.status?.generation ?? 0, offset: previous.status?.next ?? 0,
    } });
    if (version !== revision) return;
    useSoulseek.setState({ status: next, error: undefined,
      rows: next.generation === previous.status?.generation ? [...previous.rows, ...next.results] : next.results });
  } catch (error) {
    if (version === revision) useSoulseek.setState({ error: String(error), status: undefined, rows: [], searching: false });
  } finally { pendingPoll = false; }
}

export function watchSoulseek() {
  void poll();
  const timer = window.setInterval(() => void poll(), 850);
  return () => window.clearInterval(timer);
}

async function request<T = object>(op: string, body: object = {}): Promise<T | undefined> {
  try {
    return await call<T>('soulseek_request', { op, body });
  } catch (error) {
    notice(String(error));
    return undefined;
  } finally { void poll(); }
}

export async function submitSearch(query: string, peer = '') {
  const value = query.trim();
  if (!value) return;
  const requestRevision = ++revision;
  useSoulseek.setState({ rows: [], query: value, searching: false });
  const result = await request<{ generation: number }>('search', { query: value, peer });
  if (result && requestRevision === revision) {
    useSoulseek.setState(current => ({
      searching: true, rows: [], status: current.status ? { ...current.status, generation: result.generation, next: 0 } : undefined,
    }));
  }
  void poll();
}

export function useSoulseekPending() {
  return useSoulseek(view => view.status?.transfers.find(transfer =>
    transfer.id === view.pending && !transfer.indexed && !transfer.error && transfer.status !== 'Paused'));
}

export function SoulseekIndicator({ open }: { open: () => void }) {
  const state = useSoulseek(view => view.status?.state);
  return <button className="top-audio" onClick={open} title="Soulseek connection">
    <Radio size={16} style={{ color: state === 'connected' ? 'var(--accent)' : undefined }}/>
    <span>{state === 'connected' ? 'Soulseek connected' : state && state !== 'failed' && state !== 'disconnected' ? 'Soulseek connecting…' : 'Soulseek offline'}</span>
  </button>;
}

export function SoulseekSettings() {
  const status = useSoulseek(view => view.status);
  const error = useSoulseek(view => view.error);
  const [account, setAccount] = useState<string>();
  const [password, setPassword] = useState('');
  const [remember, setRemember] = useState(false);
  const [busy, setBusy] = useState(false);
  const [limits, setLimits] = useState<{ upload: number; download: number }>();
  const [port, setPort] = useState<number>();
  const state = status?.state ?? 'disconnected';
  const offline = ['disconnected', 'failed'].includes(state);
  const save = async (event: FormEvent) => {
    event.preventDefault();
    setBusy(true);
    const result = await request<{ warning?: string }>('connect', {
      username: (account ?? status?.username ?? '').trim(), password, remember,
    });
    setBusy(false);
    if (result) {
      setPassword('');
      if (result.warning) notice(result.warning);
    }
  };
  const upload = limits?.upload ?? status?.upload_limit ?? 0;
  const download = limits?.download ?? status?.download_limit ?? 0;
  return <div>
    <section className="settings-section"><header><h2>Soulseek account</h2><p>Password storage uses the system keyring when available. Otherwise the password stays in this session.</p></header>
      <div className="button-row"><Pill>{state}</Pill>{status?.core && <Pill>Nicotine+ core {status.core}</Pill>}</div>
      {error || status?.problem ? <p className="soulseek-note" role="alert">{error || status?.problem}</p> : null}
      <form className="soulseek-form" onSubmit={save}>
        <label>Username<input autoComplete="username" value={account ?? status?.username ?? ''} onChange={event => setAccount(event.target.value)} disabled={!offline}/></label>
        <label>Password<input autoComplete="current-password" type="password" value={password} onChange={event => setPassword(event.target.value)} disabled={!offline}/></label>
        <label className="soulseek-check"><input type="checkbox" checked={remember} onChange={event => setRemember(event.target.checked)} disabled={!offline}/>Remember in system keyring</label>
        <div className="button-row"><button className="primary" disabled={!offline || busy || !status}>{busy ? 'Signing in…' : 'Connect'}</button>
          <button className="secondary" type="button" disabled={offline} onClick={() => void request('disconnect')}>Disconnect</button>
          <button className="secondary" type="button" disabled={!status || busy} onClick={() => void request('reconnect')}>Reconnect</button></div>
      </form>
    </section>
    <section className="settings-section"><header><h2>Downloads and sharing</h2><p>Choose which folders to share. Aftertone does not automatically share your music library.</p></header>
      <div className="setting-row"><span><strong>Download directory</strong><small>{status?.directory}</small></span><button className="secondary" onClick={() => void run('soulseek_folder', { action: 'directory' }).then(poll)}><FolderOpen size={16}/> Choose folder</button></div>
      <div className="setting-row"><span>Shared folders</span><button className="secondary" onClick={() => void run('soulseek_folder', { action: 'share' }).then(poll)}>Share a folder</button></div>
      {status?.shares.map(path => <div className="setting-row" key={path}><span><small>{path}</small></span><button className="text-btn" onClick={() => void run('soulseek_folder', { action: 'unshare', path }).then(poll)}>Stop sharing</button></div>)}
      <form className="soulseek-form" onSubmit={event => { event.preventDefault(); void request('configure', { upload, download, port: port ?? status?.configured_port }).then(value => { if (value) { setLimits(undefined); setPort(undefined); } }); }}>
        <label>Upload limit (KiB/s)<input type="number" min="0" max="1000000" value={upload} onChange={event => setLimits({ upload: +event.target.value, download })}/></label>
        <label>Download limit (KiB/s)<input type="number" min="0" max="1000000" value={download} onChange={event => setLimits({ upload, download: +event.target.value })}/></label>
        <label>Listening port<input type="number" min="1024" max="65535" value={port ?? status?.configured_port ?? 42344} onChange={event => setPort(+event.target.value)}/></label>
        <p>Use 0 for unlimited KiB/s. The port change applies on reconnect.</p><button className="secondary">Save settings</button>
      </form>
    </section>
    <section className="settings-section"><header><h2>Network diagnostics</h2></header>
      <p>{status?.port ? `Listening port ${status.port}` : 'Listening port is unavailable while disconnected.'}</p>
      <p>{status?.privileges == null ? 'Privilege status unavailable' : `Privilege time remaining: ${Math.max(0, Math.floor(status.privileges / 3600))} hours`}</p>
      <div className="button-row"><button className="secondary" disabled={state !== 'connected'} onClick={() => void request('privileges')}>Refresh privileges</button>
        <button className="secondary" disabled={state !== 'connected'} onClick={() => void request('check_port')}>Test listening port</button>{status?.port_status && <Pill>{status.port_status}</Pill>}</div>
    </section>
  </div>;
}

function downloadSource(source: Source, shouldPlay: boolean) {
  if (window.confirm(`Download “${source.name}” from ${source.peer}? Confirm you have permission to download this recording.`)) {
    void request<{id:string}>('download', { id: source.id, authorized: true, play: shouldPlay }).then(result => {
      if (result) { if (shouldPlay) useSoulseek.setState({ pending: result.id }); notice(shouldPlay ? 'Queued for playback when verified' : 'Added to Soulseek downloads'); }
    });
  }
}

function Sources({ rows }: { rows: Source[] }) {
  return <div className="remote-list">{rows.map(row => <div className="remote-track" key={row.id}>
    <span><strong>{row.peer}</strong><small>{row.path}</small><small>{[
      row.format, bytes(row.size), row.duration && time(row.duration),
      row.rate && `${row.rate / 1000} kHz`, row.depth && `${row.depth}-bit`, row.bitrate && `${row.bitrate} kbps`,
      row.slots ? 'Slot available' : row.slots === false ? 'No free slot' : null, row.queue !== null ? `${row.queue} in peer queue` : null,
      row.speed ? `${bytes(row.speed)}/s reported` : null,
    ].filter(Boolean).join(' · ')}</small></span>
    <div className="button-row"><button className="secondary" onClick={() => downloadSource(row, false)}><Download size={14}/> Download</button>
      <button className="secondary" onClick={() => downloadSource(row, true)}>Download and play</button></div>
  </div>)}</div>;
}

export function SoulseekResults({ open }: { open: () => void }) {
  const { status, error, rows, query, searching } = useSoulseek();
  const tracks = useApp(app => app.library.tracks);
  const [format, setFormat] = useState('');
  const [rate, setRate] = useState('');
  const [depth, setDepth] = useState('');
  const [size, setSize] = useState('');
  const [duration, setDuration] = useState('');
  const [openSlot, setOpenSlot] = useState(false);
  const [limit, setLimit] = useState(80);
  const groups = useMemo(() => {
    const result = new Map<string, Source[]>();
    for (const row of rows) {
      if (format && row.format !== format || rate && row.rate !== Number(rate) || depth && row.depth !== Number(depth) ||
        size && row.size > Number(size) * 1024 * 1024 || duration && (row.duration == null || row.duration < Number(duration)) ||
        openSlot && !row.slots) continue;
      const path = row.path.normalize('NFKC').toLowerCase().replaceAll('\\', '/');
      const key = `${path}|${row.size}|${row.duration}|${row.rate}|${row.depth}`;
      const files = result.get(key);
      if (files) files.push(row);
      else result.set(key, [row]);
    }
    return [...result.values()];
  }, [rows, format, rate, depth, size, duration, openSlot]);
  if (status?.state !== 'connected' && !rows.length) return <Empty title="Connect to Soulseek" body={error ?? 'Sign in to search recordings shared by connected peers.'}>
    <button className="primary" onClick={open}><Radio size={16}/> Soulseek settings</button></Empty>;
  return <section className="shelf"><div className="shelf-head"><h2>Soulseek results</h2>
    {searching && <button className="secondary" onClick={() => {
      revision++; useSoulseek.setState({ searching: false, rows: [] }); void request('cancel_search');
    }}>Cancel search</button>}</div>
    {!query && <p>Submit a search to find recordings on Soulseek.</p>}
    {query && <p className="soulseek-note">{rows.length ? `${groups.length} matching groups for “${query}” · Peer-reported properties` : searching ? `Waiting for peers to answer “${query}”…` : 'No peer files to display.'}</p>}
    {rows.length > 0 && <div className="button-row soulseek-filters">
      <select aria-label="Format" value={format} onChange={event => setFormat(event.target.value)}><option value="">All formats</option>{[...new Set(rows.map(row => row.format))].sort().map(value => <option key={value}>{value}</option>)}</select>
      <select aria-label="Sample rate" value={rate} onChange={event => setRate(event.target.value)}><option value="">Any rate</option>{[44100,48000,88200,96000,192000].map(value => <option value={value} key={value}>{value / 1000} kHz</option>)}</select>
      <select aria-label="Bit depth" value={depth} onChange={event => setDepth(event.target.value)}><option value="">Any bit depth</option>{[16,24,32].map(value => <option value={value} key={value}>{value}-bit</option>)}</select>
      <select aria-label="Maximum size" value={size} onChange={event => setSize(event.target.value)}><option value="">Any size</option>{[25,50,100,250].map(value => <option value={value} key={value}>Up to {value} MB</option>)}</select>
      <select aria-label="Minimum duration" value={duration} onChange={event => setDuration(event.target.value)}><option value="">Any duration</option>{[60,180,300,600].map(value => <option value={value} key={value}>At least {time(value)}</option>)}</select>
      <label><input type="checkbox" checked={openSlot} onChange={event => setOpenSlot(event.target.checked)}/> Free slot</label>
    </div>}
    <div className="soulseek-groups">{groups.slice(0, limit).map(group => {
      const row = group[0];
      const location = row.path.replaceAll('\\', '/').split('/').slice(-3, -1).join(' · ');
      const local = tracks.find(track => row.duration != null && Math.abs(track.duration - row.duration) < 1.1 &&
        `${track.artist} - ${track.title}`.toLowerCase() === row.name.replace(/^\d+[ ._-]+/, '').replace(/\.[a-z0-9]+$/i, '').toLowerCase());
      const transfer = status?.transfers.find(item => group.some(source => source.id === item.id));
      return <details key={row.id}><summary>{local?.artwork ? <Art className="soulseek-local-art" track={local}/> : <AudioLines size={18}/>}<span><strong>{row.name.replace(/\.[a-z0-9]+$/i, '')}</strong><small>{location}</small></span>
        <Pill>{row.format}</Pill>{row.rate && <Pill>{row.rate / 1000} kHz</Pill>}{row.depth && <Pill>{row.depth}-bit</Pill>}
        {row.duration && <Pill>{time(row.duration)}</Pill>}{local && <Pill>Possible local match</Pill>}{transfer && <Pill>{transfer.status}</Pill>}
        <span>{group.length} {group.length === 1 ? 'source' : 'sources'}</span></summary><Sources rows={group}/></details>;
    })}</div>
    {limit < groups.length && <button className="secondary" onClick={() => setLimit(limit + 80)}>Show more</button>}
  </section>;
}

export function SoulseekSearch({ text, change }: { text: string; change: (value: string) => void }) {
  const connected = useSoulseek(view => view.status?.state === 'connected');
  return <form className="search-page-input" onSubmit={event => { event.preventDefault(); void submitSearch(text); }}>
    <Search size={21}/><input autoFocus aria-label="Search collection" value={text} onChange={event => change(event.target.value)} placeholder="Search artists, albums, and songs"/>
    <button className="secondary" disabled={!connected || !text.trim()}>Search Soulseek</button>
  </form>;
}

export function SoulseekTransfers({ upload = false }: { upload?: boolean }) {
  const status = useSoulseek(view => view.status);
  const tracks = useApp(app => app.library.tracks);
  const rows = (upload ? status?.uploads : status?.transfers) ?? [];
  return <div className="remote-list">{!rows.length ? <Empty title={upload ? 'No uploads' : 'No transfers'} body={upload ? 'Uploads from your explicitly shared folders appear here.' : 'Choose a recording in Soulseek search to start a download.'}/> :
    [...rows].reverse().map(row => {
      const local = tracks.find(track => track.id === row.indexed);
      return <details className="soulseek-transfer" key={row.id}><summary className="remote-track"><span><strong>{row.name}</strong><small>{row.peer} · {row.status}</small></span>
        <Pill>{row.indexed ? 'Verified' : row.complete ? 'Verifying' : row.status}</Pill></summary>
        <div className="soulseek-transfer-body">
          <progress value={row.bytes} max={row.size || 1}/><p>{bytes(row.bytes)} of {bytes(row.size)}
            {row.speed > 0 ? ` · ${bytes(row.speed)}/s` : ''}{row.eta ? ` · ${time(row.eta)} remaining` : ''}{row.position ? ` · Queue position ${row.position}` : ''}</p>
          {row.error && <p role="alert">{row.error}</p>}
          <div className="button-row">
            {local && <button className="primary" onClick={() => play(local, [local])}>Play local file</button>}
            {local?.origin === 'managed' && <button className="secondary" onClick={() => void run('storage_action', { action: 'save', id: local.id }, true).then(result => { if (result !== undefined) notice('Permanent copy saved'); })}>Keep permanently</button>}
            {row.status !== 'Finished' && <><button className="secondary" onClick={() => void request(upload ? 'cancel_upload' : 'cancel', { id: row.id })}>Cancel</button>
              <button className="secondary" onClick={() => void request(upload ? 'retry_upload' : 'retry', { id: row.id })}>Retry</button></>}
            <button className="text-btn" onClick={() => void request(upload ? 'remove_upload' : 'remove', { id: row.id })}>Remove from queue</button>
          </div>
        </div>
      </details>;
    })}</div>;
}

export function SoulseekNetwork({ go }: { go: (page: string) => void }) {
  const status = useSoulseek(view => view.status);
  const [peer, setPeer] = useState('');
  const [query, setQuery] = useState('');
  const [message, setMessage] = useState('');
  const [room, setRoom] = useState('');
  const [wish, setWish] = useState('');
  const connected = status?.state === 'connected';
  return <div className="page"><div className="page-title"><div><h1>Soulseek network</h1><p>Peer browsing, sharing, communication, and uploads.</p></div>
    <button className="secondary" onClick={() => go('settings-soulseek')}>Connection and sharing</button></div>
    <section className="settings-section"><header><h2>Peers</h2></header>
      <form className="inline-form" onSubmit={event => { event.preventDefault(); void request('browse', { peer }); }}>
        <input aria-label="Peer username" placeholder="Soulseek username" value={peer} onChange={event => setPeer(event.target.value)} required/>
        <button className="secondary" disabled={!connected}>Browse files</button></form>
      <form className="inline-form" onSubmit={event => { event.preventDefault(); if (peer.trim()) {void submitSearch(query, peer); go('search');} }}>
        <input aria-label="Search peer" placeholder="Search this user's shares" value={query} onChange={event => setQuery(event.target.value)} required/>
        <button className="secondary" disabled={!connected || !peer.trim()}>Search peer</button></form>
      <div className="button-row">{(['ban','unban','ignore','unignore'] as const).map(op =>
        <button key={op} disabled={!connected || !peer.trim()} className="secondary" onClick={() => void request(op,{ peer })}>{({ban:'Block uploads',unban:'Unblock',ignore:'Ignore',unignore:'Stop ignoring'})[op]}</button>)}</div>
      {status?.blocked.length ? <p>Blocked: {status.blocked.join(', ')}</p> : null}
      {status?.ignored.length ? <p>Ignored: {status.ignored.join(', ')}</p> : null}
      {status?.peer && <p>{status.peer} · {status.peer_status}</p>}
      {status?.peer_files.length ? <Sources rows={status.peer_files}/> : null}
    </section>
    <section className="settings-section"><header><h2>Messages and rooms</h2></header>
      <div className="inline-form"><input aria-label="Room name" placeholder="Room name" value={room} onChange={event => setRoom(event.target.value)}/>
        <button className="secondary" disabled={!connected || !room.trim()} onClick={() => void request('join',{ room })}>Join</button>
        <button className="secondary" disabled={!connected || !room.trim()} onClick={() => void request('leave',{ room })}>Leave</button></div>
      <form className="inline-form" onSubmit={event => { event.preventDefault(); void request(room ? 'room_message' : 'message',{ peer, room, message }).then(result => { if (result) setMessage(''); }); }}>
        <input aria-label="Message" placeholder={room ? `Message in ${room}` : 'Private message to selected peer'} value={message} onChange={event => setMessage(event.target.value)} required/>
        <button className="secondary" disabled={!connected || (!room.trim() && !peer.trim())}>Send</button></form>
      {(status?.messages ?? []).map((entry,index) => <p key={index}><strong>{entry.peer}</strong> · {entry.room} · {entry.body}</p>)}
    </section>
    <section className="settings-section"><header><h2>Wishlist</h2></header>
      <form className="inline-form" onSubmit={event => { event.preventDefault(); void request('wishlist_add',{ query:wish }).then(result => { if (result) setWish(''); }); }}>
        <input aria-label="Wishlist search" value={wish} onChange={event => setWish(event.target.value)} placeholder="Recording to look for" required/><button className="secondary" disabled={!connected}>Add wish</button></form>
      {(status?.wishes ?? []).map(value => <div className="setting-row" key={value}><span>{value}</span><button className="text-btn" disabled={!connected} onClick={() => void request('wishlist_remove',{ query:value })}>Remove</button></div>)}
      {status?.wish_files.length ? <Sources rows={status.wish_files}/> : null}
    </section>
    <section className="settings-section"><header><h2>Uploads</h2></header><SoulseekTransfers upload/></section>
  </div>;
}
