import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from 'react';
import { AudioLines, Disc3, Heart, Music2, Play, Plus, ListPlus, MoreHorizontal } from 'lucide-react';
import { call, run, useApp } from './state';
import { quality, time } from './format.mjs';
import { PRODUCT, type Track } from './types';

export function Brand() {
  return <span className="brand"><span className="brand-icon"><AudioLines size={21}/></span><span className="brand-word">{PRODUCT}<span>.</span></span></span>;
}
export function IconButton({ label, children, onClick, active, disabled, className = '' }: {
  label: string; children: ReactNode; onClick?: () => void; active?: boolean; disabled?: boolean; className?: string;
}) {
  return <button type="button" aria-label={label} title={label} onClick={onClick} className={`icon-btn ${active ? 'active' : ''} ${className}`} disabled={disabled}>{children}</button>;
}
const artCache = new Map<number, string>();
function useArtwork(track?: Track) {
  const [image, setImage] = useState<string>();
  const id = track?.id;
  const artwork = track?.artwork;
  useEffect(() => {
    let current = true;
    setImage(undefined);
    if (id !== undefined && artwork) {
      const known = artCache.get(id);
      if (known) setImage(known);
      else void call<string | null>('artwork', { id }).then(url => {
        if (url) { if (artCache.size >= 120) artCache.delete(artCache.keys().next().value!); artCache.set(id, url); }
        if (current) setImage(url ?? undefined);
      }).catch(() => undefined);
    }
    return () => { current = false; };
  }, [id, artwork]);
  return image;
}
export function ambient(image: HTMLImageElement, onTint: (tint: string) => void) {
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = 12;
  const ctx = canvas.getContext('2d', { willReadFrequently: true });
  if (!ctx) return;
  ctx.drawImage(image, 0, 0, 12, 12);
  const pixels = ctx.getImageData(0, 0, 12, 12).data;
  const totals = [0, 0, 0]; let weight = 0;
  for (let i = 0; i < pixels.length; i += 4) {
    const rgb = [pixels[i], pixels[i + 1], pixels[i + 2]];
    const light = (Math.max(...rgb) + Math.min(...rgb)) / 2;
    const w = Math.max(0.08, 1 - Math.abs(light - 123) / 118);
    rgb.forEach((value, channel) => totals[channel] += value * w);
    weight += w;
  }
  onTint(totals.map(value => Math.round(value / weight * 0.72 + 24)).join(' '));
}
export function Art({ track, className = '', tint }: { track?: Track; className?: string; tint?: (tint: string) => void }) {
  const localImage = useArtwork(track);
  const image = track?.remote_artwork ?? localImage;
  return <div className={`art ${className} ${image ? '' : 'art-fallback'}`} style={{ '--art-hue': (track?.album_id ?? 3) * 47 % 360 } as CSSProperties}>
    {image ? <img src={image} alt="" draggable={false} onLoad={tint && localImage && !track?.remote_artwork ? event => ambient(event.currentTarget, tint) : undefined}/> : track ? <Disc3 aria-hidden/> : <Music2 aria-hidden/>}
  </div>;
}
export function Empty({ title, body, children }: { title: string; body: string; children?: ReactNode }) {
  return <div className="empty"><span className="empty-icon"><Disc3 size={26}/></span><h2>{title}</h2><p>{body}</p>{children}</div>;
}
export function Pill({ children, className = '' }: { children: ReactNode; className?: string }) {
  return <span className={`pill ${className}`}>{children}</span>;
}
export function play(track: Track, tracks: Track[]) { void run('play_track', { id: track.id, queue: tracks.map(track => track.id) }); }
export function playToggle() { void run('transport', { action: 'toggle' }); }
export function Tracks({ tracks, openAlbum, playlist }: { tracks: Track[]; openAlbum?: (id: number) => void; playlist?: number }) {
  const current = useApp(state => state.playback.track);
  const playlists = useApp(state => state.library.playlists);
  const [selected, select] = useState<number>();
  const list = useRef<HTMLDivElement>(null);
  const [first, setFirst] = useState(0);
  const length = tracks.length;
  const offset = Math.min(first, Math.max(0, length - 50));
  const end = Math.min(length, offset + 50);
  useEffect(() => {
    const node = list.current;
    const root = node?.closest('.view');
    if (!node || !root || length <= 50) { setFirst(0); return; }
    let frame = 0;
    const measure = () => {
      window.cancelAnimationFrame(frame);
      frame = window.requestAnimationFrame(() => {
        const skipped = root.getBoundingClientRect().top - node.getBoundingClientRect().top;
        setFirst(Math.max(0, Math.floor(skipped / 57) - 10));
      });
    };
    root.addEventListener('scroll', measure, { passive: true });
    window.addEventListener('resize', measure);
    measure();
    return () => {
      window.cancelAnimationFrame(frame);
      root.removeEventListener('scroll', measure);
      window.removeEventListener('resize', measure);
    };
  }, [length]);
  if (!tracks.length) return <Empty title="No tracks here yet" body="Music will appear here when it’s available in your library."/>;
  return <div className="tracklist" ref={list}>
    <div className="track-header"><span>#</span><span>Title</span><span>Album</span><span>Format</span><span>Time</span><span/></div>
    {offset > 0 && <div aria-hidden style={{ height: offset * 57 }}/>}
    {tracks.slice(offset, end).map((track, index) => <div key={`${track.id}:${index}`} className={`track-row ${current === track.id ? 'playing' : ''}`} onDoubleClick={() => play(track, tracks)}>
      <IconButton label={`Play ${track.title}`} className="row-play" onClick={() => play(track, tracks)}><span>{offset + index + 1}</span><Play size={14} fill="currentColor"/></IconButton>
      <div className="track-title"><Art track={track}/><span><strong>{track.title}</strong><small>{track.artist}</small></span></div>
      <button className="text-btn album-link" onClick={() => openAlbum?.(track.album_id)} disabled={!openAlbum}>{track.album}</button>
      <span className="track-quality" title={quality(track)}>{track.codec}</span>
      <span className="track-duration">{time(track.duration)}</span>
      <div className="row-actions">
        <IconButton label={track.favourite ? 'Remove favourite' : 'Favourite song'} active={track.favourite}
          onClick={() => void run('favourite', { id: track.id }, true)}><Heart size={15} fill={track.favourite ? 'currentColor' : 'none'}/></IconButton>
        <IconButton label="Track options" onClick={() => select(selected === index ? undefined : index)}><MoreHorizontal size={18}/></IconButton>
        {selected === index && <div className="track-menu" onBlur={event => { if (!event.currentTarget.contains(event.relatedTarget)) select(undefined); }}>
          <button autoFocus onClick={() => { void run('queue_edit', { id: track.id, action: 'add' }); select(undefined); }}><ListPlus size={16}/> Add to queue</button>
          {playlist !== undefined && <button onClick={() => { void run('playlist', { id: playlist, file: track.id, action: 'remove' }, true); select(undefined); }}>Remove from playlist</button>}
          {playlists.map(list => <button key={list.id} onClick={() => { void run('playlist', { id: list.id, file: track.id, action: 'add' }, true); select(undefined); }}><Plus size={15}/> {list.name}</button>)}
        </div>}
      </div>
    </div>)}
    {end < length && <div aria-hidden style={{ height: (length - end) * 57 }}/>}
  </div>;
}
