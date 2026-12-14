import { useMemo, useState, type CSSProperties } from 'react';
import { ArrowRight, AudioLines, Disc3, FolderOpen, Headphones, Link2, Play, Plus } from 'lucide-react';
import { Art, Empty, Pill, Tracks, play } from './components';
import { matches, quality } from './format.mjs';
import { call, notice, refresh, run, useApp } from './state';
import type { Track } from './types';
import { OnlineRecent, OnlineSearch } from './online';
import { SoulseekResults, SoulseekSearch } from './soulseek';

export interface Routes {
  go: (page: string, id?: number) => void;
  importMusic: () => Promise<void>;
}
export const distinct = <K,>(tracks: Track[], key: (track: Track) => K) => [...new Map(tracks.map(track => [key(track), track])).values()];
const lossless = (track: Track) => ['FLAC','WAV','ALAC'].includes(track.codec);
export const playable = (tracks: Track[]) => {
  const visible = tracks.filter(track => track.origin !== 'fixture-stream');
  const copies = new Map<string, Track>();
  visible.forEach(track => {
    const key = `${track.recording}:${track.album_id}`;
    const existing = copies.get(key);
    if (!existing || (['managed', 'nicotine'].includes(existing.origin) && track.origin === 'import')) copies.set(key,track);
  });
  return [...copies.values()];
};

function AlbumShelf({ title, tracks, go, artists = false }: { title: string; tracks: Track[]; go: Routes['go']; artists?: boolean }) {
  if (!tracks.length) return null;
  return <section className="shelf"><div className="shelf-head"><h2>{title}</h2><button className="text-btn" onClick={() => go(artists ? 'artists' : 'albums')}>View all<ArrowRight size={15}/></button></div>
    <div className={`art-grid ${artists ? 'artist-grid' : ''}`}>{tracks.map(track => <button className="art-card" key={track.id} onClick={() => go(artists ? 'artist' : 'album', artists ? track.artist_id : track.album_id)}>
      <div className="card-art"><Art track={track}/><span className="card-play"><ArrowRight size={18}/></span></div>
      <strong>{artists ? track.artist : track.album}</strong>{!artists && <small>{track.artist}</small>}
    </button>)}</div></section>;
}

export function Home({ go, importMusic }: Routes) {
  const tracks = playable(useApp(state => state.library.tracks));
  const playlists = useApp(state => state.library.playlists);
  const history = tracks.filter(track => track.played).sort((a,b) => b.played! - a.played!);
  const recent = distinct(tracks, track => track.album_id).sort((a,b) => b.added - a.added);
  const featured = history[0] ?? recent[0];
  const [tint, setTint] = useState('92 51 61');
  return <div className="page home">
    <header className="home-heading"><h1>Home</h1><p>A place for the music you keep.</p></header>
    {featured ? <section className="hero feature-hero" style={{ '--hero-tint': tint } as CSSProperties}>
      <div className="hero-copy"><Pill><Disc3 size={13}/> {history.length ? 'CONTINUE LISTENING' : 'FROM YOUR LIBRARY'}</Pill>
        <h2>{featured.album}</h2><p>{featured.artist}</p>
        <div className="button-row"><button className="primary" onClick={() => play(featured,tracks.filter(track => track.album_id === featured.album_id))}><Play size={17} fill="currentColor"/> Play album</button>
          <button className="secondary" onClick={() => go('album',featured.album_id)}>View album<ArrowRight size={16}/></button></div>
      </div><Art track={featured} className="feature-art" tint={setTint}/>
    </section> : <section className="hero welcome-hero">
      <div className="hero-copy"><h2>Make it<br/>sound like <em>you.</em></h2><p>Bring your records, favourite tracks, and forgotten gems together in a library that feels like yours.</p>
        <div className="button-row"><button className="primary" onClick={() => void importMusic()}><FolderOpen size={18}/> Import music</button>
          <button className="secondary" onClick={() => go('settings-soulseek')}>Connect Soulseek<ArrowRight size={16}/></button></div></div>
      <div className="hero-graphic" aria-hidden><div className="record-sleeve"><div className="sleeve-grid"/><AudioLines size={38}/></div><div className="vinyl"><div className="vinyl-label"><i/></div></div></div>
    </section>}
    {!tracks.length && <section className="home-start"><div className="shelf-head"><h2>Start listening</h2></div>
      <div className="start-grid">
        <button onClick={() => void importMusic()}><span className="start-icon"><FolderOpen size={21}/></span><span><strong>Local library</strong><small>Bring in a folder of music</small></span><ArrowRight size={17}/></button>
        <button onClick={() => go('settings-audio')}><span className="start-icon"><Headphones size={21}/></span><span><strong>Audio output</strong><small>Choose how you listen</small></span><ArrowRight size={17}/></button>
        <button onClick={() => go('settings-soulseek')}><span className="start-icon"><Link2 size={21}/></span><span><strong>Soulseek</strong><small>Search and download from peers</small></span><ArrowRight size={17}/></button>
      </div></section>}
    <AlbumShelf title="Recently added" tracks={recent.slice(0,6)} go={go}/>
    {history.length > 0 && <section className="shelf"><div className="shelf-head"><h2>Recently played</h2><button className="text-btn" onClick={() => go('recent')}>View all<ArrowRight size={15}/></button></div><Tracks tracks={history.slice(0,5)} openAlbum={id => go('album',id)}/></section>}
    <AlbumShelf title="Lossless collection" tracks={recent.filter(lossless).slice(0,6)} go={go}/>
    <AlbumShelf title="Available offline" tracks={recent.filter(track => track.origin !== 'fixture').slice(0,6)} go={go}/>
    <AlbumShelf title="Artists" tracks={distinct(tracks,track => track.artist_id).slice(0,6)} go={go} artists/>
    {playlists.length > 0 && <section className="shelf"><div className="shelf-head"><h2>Your playlists</h2></div><div className="tag-list">
      {playlists.map(list => <button key={list.id} className="secondary" onClick={() => go('playlist',list.id)}>{list.name}</button>)}</div></section>}
  </div>;
}

export function SearchPage({ query, change, go }: { query: string; change: (query: string) => void; go: Routes['go'] }) {
  const tracks = useApp(state => state.library.tracks);
  const [metadata, setMetadata] = useState(false);
  const found = useMemo(() => query.trim() ? playable(tracks).filter(track => matches(track,query)) : [],[tracks,query]);
  return <div className="page"><h1>Search</h1><SoulseekSearch text={query} change={change}/>
    {found.length > 0 && <section className="shelf"><div className="shelf-head"><h2>In your library</h2><span>{found.length} results</span></div>
      <Tracks tracks={found} openAlbum={id => go('album',id)}/></section>}
    <SoulseekResults open={() => go('settings-soulseek')}/>
    {query.trim().length >= 2 && <section className="shelf"><button className="secondary" onClick={() => setMetadata(!metadata)}>
      {metadata ? 'Hide' : 'Look up'} iTunes metadata</button>
      {metadata && <OnlineSearch key={query.trim()} query={query} suggest={change} metadataOnly/>}
    </section>}
  </div>;
}

export function Collection({ page,id,go,importMusic,create }: Routes & { page: string; id?: number; create: () => void }) {
  const indexed = useApp(state => state.library.tracks);
  const all = playable(indexed);
  const lists = useApp(state => state.library.playlists);
  const playlist = lists.find(list => list.id === id);
  const tracks = ({
    favourite: all.filter(track => track.favourite),
    recent: all.filter(track => track.played).sort((a,b) => b.played! - a.played!),
    album: all.filter(track => track.album_id === id),
    artist: all.filter(track => track.artist_id === id),
    playlist: playlist?.items.flatMap(file => indexed.find(track => track.id === file) ?? []) ?? [],
  } as Record<string,Track[]>)[page] ?? all;
  const details = tracks[0];
  const title = ({library:'Library',albums:'Albums',artists:'Artists',playlists:'Playlists',favourite:'Favourite songs',recent:'Recently played',
    album:details?.album ?? 'Album',artist:details?.artist ?? 'Artist',playlist:playlist?.name ?? 'Playlist'} as Record<string,string>)[page];
  const [rename,setRename] = useState(false);
  const [name,setName] = useState('');
  const group = page === 'album' || page === 'artist' || page === 'playlist';
  return <div className="page">
    {group ? <div className="collection-detail"><Art track={details}/><div><Pill>{page}</Pill><h1>{title}</h1>
      <p>{page === 'album' && details ? `${details.artist} · ` : ''}{tracks.length} {tracks.length === 1 ? 'track' : 'tracks'}</p>
      <div className="button-row"><button className="primary" disabled={!details} onClick={() => details && play(details,tracks)}><Play size={16} fill="currentColor"/> Play</button>
        {playlist && page === 'playlist' && <button className="secondary" onClick={() => {setName(playlist.name);setRename(!rename);}}>Rename</button>}
        {playlist && page === 'playlist' && <button className="text-btn" onClick={async () => {
          if (!window.confirm(`Delete “${playlist.name}”?`)) return;
          try { await call('playlist',{ action:'delete',id }); await refresh(); go('playlists'); }
          catch (err) { notice(String(err)); }
        }}>Delete playlist</button>}</div>
      {rename && page === 'playlist' && <form className="inline-form" onSubmit={event => {event.preventDefault();void run('playlist',{ action:'rename',id,name },true);setRename(false);}}>
        <input aria-label="New playlist name" value={name} onChange={event => setName(event.target.value)} required maxLength={100}/><button className="secondary">Save</button></form>}
    </div></div> : <div className="page-title"><div><h1>{title}</h1><p>{page === 'playlists' ? 'Make a mix worth coming back to.' : page === 'library' ? `${all.length} ${all.length === 1 ? 'track' : 'tracks'} in your collection` : undefined}</p></div>
      {page === 'library' && <button className="secondary" onClick={() => void importMusic()}><FolderOpen size={17}/> Import folder</button>}
      {page === 'playlists' && <button className="secondary" onClick={create}><Plus size={17}/> New playlist</button>}</div>}
    {page === 'library' && <div className="collection-tabs">
      {([['library','Songs'],['albums','Albums'],['artists','Artists'],['favourite','Favourites'],['recent','Recently played']] as const).map(([key,label]) =>
        <button className={key === page ? 'selected' : ''} key={key} onClick={() => go(key)}>{label}</button>)}</div>}
    {page === 'albums' || page === 'artists' ? (all.length ?
      <AlbumShelf title={page === 'albums' ? 'All albums' : 'All artists'} tracks={distinct(all,track => page === 'artists' ? track.artist_id : track.album_id).slice(0,600)} artists={page === 'artists'} go={go}/> :
      <Empty title={`No ${page} yet`} body="Import a music folder to start your collection."><button className="primary" onClick={() => void importMusic()}>Import music</button></Empty>) :
      page === 'playlists' ? (lists.length ? <div className="playlist-grid">{lists.map(list => <button key={list.id} className="art-card" onClick={() => go('playlist',list.id)}>
        <Art track={all.find(track => track.id === list.items[0])}/><strong>{list.name}</strong><small>{list.items.length} tracks</small></button>)}</div> :
        <Empty title="No playlists yet" body="Start with a name, then add the songs you love."><button className="primary" onClick={create}>Create a playlist</button></Empty>) :
      <>{page === 'recent' && <OnlineRecent/>}<Tracks tracks={tracks} playlist={page === 'playlist' ? id : undefined} openAlbum={id => go('album',id)}/>
        {page === 'album' && details && <p className="album-format">{quality(details)}</p>}</>}
  </div>;
}
