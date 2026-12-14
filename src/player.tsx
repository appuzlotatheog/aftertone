import { useEffect, useRef, useState, type CSSProperties, type MouseEvent } from 'react';
import { AudioLines, ChevronDown, Download, Heart, ListMusic, Maximize2, Mic2, Minimize2, Pause, Play, Repeat, Repeat1, Shuffle, SkipBack, SkipForward, Speaker, Square, Volume2, VolumeX, X } from 'lucide-react';
import { Art, Empty, IconButton, Pill, playToggle } from './components';
import { quality, time } from './format.mjs';
import { run, useApp } from './state';
import { useSoulseekPending } from './soulseek';
import type { Track } from './types';

export type Panel = 'queue' | 'lyrics' | 'signal';
const commands = (action: string, value?: number) => void run('transport', { action, value });

function Progress({ track }: { track?: Track }) {
  const { position } = useApp(state => state.playback);
  const [drag, setDrag] = useState<number>();
  const timer = useRef<number | undefined>(undefined);
  const dragging = useRef(false);
  const pending = useRef<number | undefined>(undefined);
  const duration = track?.duration ?? 0;
  const shown = Math.min(duration, drag ?? position);
  useEffect(() => () => window.clearTimeout(timer.current), []);
  const commit = () => {
    window.clearTimeout(timer.current);
    const value = pending.current;
    if (value === undefined) return;
    pending.current = undefined;
    commands('seek', value);
    timer.current = window.setTimeout(() => setDrag(undefined), 310);
  };
  const change = (value: number) => {
    window.clearTimeout(timer.current);
    pending.current = value;
    setDrag(value);
    if (!dragging.current) timer.current = window.setTimeout(commit, 90);
  };
  const fromPointer = (event: MouseEvent<HTMLDivElement>) => {
    const rect = event.currentTarget.getBoundingClientRect();
    change(duration * Math.max(0, Math.min(1, (event.clientX - rect.left) / rect.width)));
  };
  return <div className="progress"><span>{time(shown)}</span>
    <div className="seek-control"
      onMouseDown={event => { if (track && event.button === 0) dragging.current = true; }}
      onMouseMove={event => { if (dragging.current && (event.buttons & 1)) fromPointer(event); }}
      onMouseLeave={() => { dragging.current = false; pending.current = undefined; setDrag(undefined); }}
      onClick={event => { if (track) { dragging.current = false; fromPointer(event); commit(); } }}>
      <input aria-label="Playback position" type="range" min="0" max={duration || 1} value={shown}
        step="0.01" disabled={!track} style={{ '--fill': `${duration ? shown / duration * 100 : 0}%` } as CSSProperties}
        onInput={event => change(+event.currentTarget.value)} onChange={event => change(+event.currentTarget.value)}
        onBlur={commit}/>
    </div><span>−{time(duration - shown)}</span></div>;

}

function Transport({ track }: { track?: Track }) {
  const playback = useApp(state => state.playback);
  const playing = ['playing_local', 'playing_stream', 'switching_source', 'buffering'].includes(playback.phase);
  return <div className="transport">
    <IconButton label="Shuffle" active={playback.shuffle} onClick={() => commands('shuffle')}><Shuffle size={16}/></IconButton>
    <IconButton label="Previous track" disabled={!track} onClick={() => commands('previous')}><SkipBack size={20} fill="currentColor"/></IconButton>
    <IconButton label={playing ? 'Pause' : 'Play'} className="play-round" disabled={!track} onClick={playToggle}>{playing ? <Pause size={19} fill="currentColor"/> : <Play size={19} fill="currentColor"/>}</IconButton>
    <IconButton label="Next track" disabled={!track} onClick={() => commands('next')}><SkipForward size={20} fill="currentColor"/></IconButton>
    <IconButton label={['Repeat off', 'Repeat track', 'Repeat queue'][playback.repeat]} active={playback.repeat > 0} onClick={() => commands('repeat')}>{playback.repeat === 1 ? <Repeat1 size={17}/> : <Repeat size={17}/>}</IconButton>
  </div>;
}
export function Player({ track, open, panel, downloads, devices }: {
  track?: Track; open: () => void; panel: (panel: Panel) => void; downloads: () => void; devices: () => void;
}) {
  const volume = useApp(state => state.playback.volume);
  const activeTransfers = useApp(state => state.activeTransfers);
  const pending = useSoulseekPending();
  const problem = useApp(state => state.playback.problem);
  const direct = useApp(state => state.library.settings.direct);
  return <footer className="player">
    <div className="player-identity">
      <button className="track-cover-btn" onClick={open} aria-label="Now playing"><Art track={track}/></button>
      <div><button className="text-btn player-title" onClick={open}>{track?.title ?? 'Nothing playing'}</button><p>{problem ?? (pending ? `${pending.status} · ${pending.name}` : track?.artist ?? 'Your music starts here')}</p></div>
      <IconButton label="Favourite song" disabled={!track || track.id < 0} active={track?.favourite} onClick={() => track && void run('favourite', { id: track.id }, true)}><Heart size={16} fill={track?.favourite ? 'currentColor' : 'none'}/></IconButton>
    </div>
    <div className="player-controls"><Transport track={track}/><Progress track={track}/></div>
    <div className="player-tools">
      {track && <button className="quality" onClick={() => panel('signal')} title={quality(track)}><AudioLines size={13}/><span>{track.codec}</span></button>}
      <IconButton label={activeTransfers ? `Downloads (${activeTransfers} active)` : 'Downloads'} active={activeTransfers > 0} className="download-tool" onClick={downloads}><Download size={17}/></IconButton>
      <IconButton label="Lyrics" onClick={() => panel('lyrics')}><Mic2 size={17}/></IconButton>
      <IconButton label="Queue" onClick={() => panel('queue')}><ListMusic size={18}/></IconButton>
      <IconButton label="Audio output" onClick={devices}><Speaker size={17}/></IconButton>
      <div className="volume" title={direct ? 'Software volume is bypassed in Direct mode' : 'Volume'}><IconButton label={volume ? 'Mute' : 'Unmute'} disabled={direct} onClick={() => commands('volume', volume ? 0 : 0.8)}>{volume ? <Volume2 size={17}/> : <VolumeX size={17}/>}</IconButton>
        <input aria-label="Volume" type="range" min="0" max="1" step=".01" value={volume} disabled={direct} style={{ '--fill': `${volume * 100}%` } as CSSProperties} onChange={event => commands('volume', +event.target.value)}/></div>
      <IconButton label="Expand player" onClick={open}><Maximize2 size={15}/></IconButton>
    </div>
  </footer>;
}

export function NowPlaying({ track, close, panel }: { track?: Track; close: () => void; panel: (panel: Panel) => void }) {
  const [tint, setTint] = useState('69 44 52');
  const [full, setFull] = useState(false);
  const trackId = track?.id;
  useEffect(() => setTint('69 44 52'), [trackId]);
  const fullscreen = async (enabled: boolean) => { if (await run('fullscreen', { enabled }) !== undefined) setFull(enabled); };
  return <div className="now-playing" style={{ '--cover-tint': tint } as CSSProperties}>
    <div className="now-head"><IconButton label="Close Now Playing" onClick={() => { if (full) void fullscreen(false); close(); }}><ChevronDown size={24}/></IconButton>
      <span>NOW PLAYING</span><IconButton label={full ? 'Exit fullscreen' : 'Enter fullscreen'} onClick={() => void fullscreen(!full)}>{full ? <Minimize2 size={18}/> : <Maximize2 size={18}/>}</IconButton></div>
    {track ? <><Art track={track} className="now-art" tint={setTint}/><div className="now-title"><h1>{track.title}</h1><p>{track.artist} · {track.album}</p></div>
      <div className="now-transport"><Progress track={track}/><Transport track={track}/></div><div className="now-tools">
        <IconButton label="Lyrics" onClick={() => panel('lyrics')}><Mic2 size={19}/></IconButton>
        <button className="quality" onClick={() => panel('signal')}><AudioLines size={15}/>{quality(track)}</button>
        <IconButton label="Queue" onClick={() => panel('queue')}><ListMusic size={20}/></IconButton><IconButton label="Stop playback" onClick={() => commands('stop')}><Square size={15}/></IconButton></div></>
      : <Empty title="Ready when you are" body="Choose a track from your library to see its artwork and playback controls."/>}
  </div>;
}

export function SidePanel({ type, close, track }: { type: Panel; close: () => void; track?: Track }) {
  const playback = useApp(state => state.playback);
  const tracks = useApp(state => state.library.tracks);
  const direct = useApp(state => state.library.settings.direct);
  const [text, setText] = useState<string>();
  const current = track?.id;
  useEffect(() => {
    let active = true;
    setText(undefined);
    if (current && current > 0 && type === 'lyrics') void run<string>('lyrics', { id: current }).then(data => { if (active) setText(data); });
    return () => { active = false; };
  }, [current, type]);
  const timed = text?.split(/\r?\n/).flatMap(line => {
    const match = line.match(/^\[(\d+):(\d+(?:\.\d+)?)\](.+)$/);
    return match ? [{ at: +match[1] * 60 + +match[2], words: match[3] }] : [];
  }).sort((a, b) => a.at - b.at) ?? [];
  const line = timed.reduce((found, item, index) => item.at <= playback.position ? index : found, -1);
  const output = playback.output;
  const values = [
    ['File format', track?.codec], ['Source sample rate', track?.rate ? `${track.rate / 1000} kHz` : null],
    ['Source bit depth', track?.depth ? `${track.depth}-bit` : null], ['Source channels', track?.channels], ['Decoder', track ? 'Symphonia' : null],
    ['Software volume', track ? (direct ? 'Bypassed' : `${Math.round(playback.volume * 100)}%`) : null],
    ['Resampling', output ? (output.resampling ? 'Active' : 'Bypassed in engine') : null],
    ['Requested rate', output ? `${output.requested_rate / 1000} kHz` : null],
    ['Output format', output ? `${output.format} · ${output.rate / 1000} kHz · ${output.channels} ch` : null],
    ['Output backend', output?.backend], ['Output device', output?.device], ['Reported latency', output?.latency_ms ? `${output.latency_ms.toFixed(1)} ms` : null],
    ['Bit-perfect playback', 'Unverified'],
  ];
  return <aside className="panel" aria-label={type}><div className="panel-head"><h2>{{ queue: 'Play queue', lyrics: 'Lyrics', signal: 'Audio signal' }[type]}</h2><IconButton label="Close panel" onClick={close}><X size={20}/></IconButton></div>
    {type === 'queue' && (playback.queue.length ? <div className="queue-items">{playback.queue.map((id, index) => {
      const item = id < 0 ? playback.online_queue.find(track => track.id === id) : tracks.find(track => track.id === id);
      return item && <div className={`queue-item ${playback.cursor === index ? 'current' : ''}`} key={`${id}:${index}`}>
        <button onClick={() => void run('queue_edit', { id, index, action: 'play' })}><Art track={item}/><span><strong>{item.title}</strong><small>{item.artist}</small></span></button>
        {playback.cursor !== index && <IconButton label="Remove from queue" onClick={() => void run('queue_edit', { id, index, action: 'remove' })}><X size={15}/></IconButton>}
      </div>;
    })}</div> : <Empty title="Your queue is empty" body="Play a track or add one from its options menu."/>)}
    {type === 'lyrics' && (timed.length ? <div className="lyrics">{timed.map((item, index) =>
      <button key={index} className={line === index ? 'selected' : ''} onClick={() => commands('seek', item.at)}>{item.words}</button>)}</div>
      : text ? <pre className="plain-lyrics">{text}</pre> : <Empty title="Lyrics unavailable" body="Place an authorized .lrc file beside the track to see its lyrics here."/>)}
    {type === 'signal' && <div className="panel-body"><Pill><AudioLines size={13}/> {direct ? 'Direct mode' : 'Standard mode'}</Pill><dl className="signal">{values.map(([label, value]) => <div key={label}><dt>{label}</dt><dd>{value ?? 'Unknown'}</dd></div>)}</dl></div>}
  </aside>;
}
