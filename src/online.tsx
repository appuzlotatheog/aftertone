import { useEffect, useState } from 'react';
import { ArrowLeft, Disc3, Play, Search } from 'lucide-react';
import { time } from './format.mjs';
import { call, desktop, run } from './state';

type Source = 'catalogue' | 'audius';
type Kind = 'track' | 'artist' | 'album' | 'tracklist' | 'discography';

interface Item {
  id: string;
  title: string;
  artist: string;
  album: string;
  duration: number | null;
  artwork: string | null;
  date: string | null;
  playable: boolean;
  number: number | null;
}
interface Page { items: Item[]; more: boolean }

function OnlineResults({ source, kind, query, enabled, select, suggest }: {
  source: Source; kind: Kind; query: string; enabled: boolean;
  select?: (item: Item) => void; suggest?: (query: string) => void;
}) {
  const [page, setPage] = useState(0);
  const [items, setItems] = useState<Item[]>([]);
  const [more, setMore] = useState(false);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState('');
  const [retry, setRetry] = useState(0);
  const [cancelled, setCancelled] = useState(false);

  useEffect(() => {
    if (!desktop || !enabled || cancelled) return;
    const request = crypto.randomUUID();
    let current = true;
    const delay = window.setTimeout(() => {
      setLoading(true);
      setError('');
      void call<Page>('online_search', { source, kind, query, page, request }).then(result => {
        if (current) {
          setItems(previous => page === 0 ? result.items : [...previous, ...result.items.filter(
            item => !previous.some(prior => prior.id === item.id),
          )]);
          setMore(result.more);
          setLoading(false);
        }
      }).catch(err => {
        if (current) { setError(String(err)); setLoading(false); }
      });
    }, page === 0 && query ? 480 : 0);
    return () => {
      current = false;
      window.clearTimeout(delay);
      void call('cancel_online', { source, request }).catch(() => undefined);
    };
  }, [source, kind, query, page, enabled, retry, cancelled]);

  if (!enabled || !desktop) return null;
  return <section className="shelf">
    <div className="shelf-head"><h2>{source === 'audius' ? (query ? 'On Audius' : 'Trending on Audius') : 'Online catalogue'}</h2>
      {loading && <button className="text-btn" onClick={() => { setCancelled(true); setLoading(false); }}>Cancel</button>}
      {source === 'catalogue' && <small>iTunes · Metadata</small>}
    </div>
    {suggest && items.length > 0 && query.length >= 3 && <div className="button-row online-suggestions" aria-label="Search suggestions">
      {Array.from(new Set(items.slice(0, 3).map(item => item.title))).filter(title => title.toLowerCase() !== query.toLowerCase()).map(title =>
        <button key={title} className="secondary" onClick={() => suggest(title)}><Search size={13}/>{title}</button>)}
    </div>}
    {error && <div className="button-row"><p role="alert">{error}</p><button className="secondary" onClick={() => setRetry(value => value + 1)}>Retry</button></div>}
    {cancelled && <div className="button-row"><p>Search cancelled.</p><button className="secondary" onClick={() => setCancelled(false)}>Resume search</button></div>}
    {loading && <p role="status">Loading online results…</p>}
    {!loading && !cancelled && !error && !items.length && <p className="online-hint">{source === 'audius' ? 'No Audius results for this search.' : 'No catalogue results for this search.'}</p>}
    <OnlineRows source={source} kind={kind} items={items} select={select}/>
    {more && !loading && !error && !cancelled && <button className="secondary online-more" onClick={() => setPage(index => index + 1)}>Load more</button>}
  </section>;
}

function OnlineRows({ items, kind, source, select }: { items: Item[]; kind: Kind; source: Source; select?: (item: Item) => void }) {
  return (
    <div className="remote-list">{items.map(item => <div className="remote-track" key={item.id}>
      <span className="start-icon online-cover">{item.artwork ? <img src={item.artwork} loading="lazy" alt=""/> : <Disc3 size={19}/>}</span>
      <span>
        {select ? <button className="text-btn online-title" onClick={() => select(item)}><strong>{item.number && kind === 'tracklist' ? `${item.number}. ` : ''}{item.title}</strong></button> : <strong>{item.title}</strong>}
        <small>{[item.artist !== item.title && item.artist, (kind !== 'album' && kind !== 'discography') && item.album,
          item.date?.slice(0, 4), item.duration && time(item.duration)].filter(Boolean).join(' · ')}</small>
      </span>
      {source === 'audius' ? item.playable ?
        <button className="secondary" aria-label={`Play ${item.title} on Audius`} onClick={() => void run('online_play', { id: item.id, queue: items.filter(track => track.playable).map(track => track.id) })}><Play size={15}/> Play</button> :
        <small>Stream unavailable</small> : (!select || kind === 'track') && <small>Metadata only</small>}
    </div>)}</div>
  );
}

export function OnlineRecent() {
  const [items, setItems] = useState<Item[]>([]);
  useEffect(() => {
    if (!desktop) return;
    let current = true;
    void call<Item[]>('online_recent').then(results => { if (current) setItems(results); }).catch(() => undefined);
    return () => { current = false; };
  }, []);
  return items.length > 0 ? <section className="shelf"><div className="shelf-head"><h2>Recently played on Audius</h2></div>
    <OnlineRows source="audius" kind="track" items={items}/>
  </section> : null;
}

export function OnlineSearch({ query, suggest, metadataOnly = false }: { query: string; suggest: (value: string) => void; metadataOnly?: boolean }) {
  const [kind, setKind] = useState<Kind>('track');
  const [detail, setDetail] = useState<{ kind: Kind; item: Item }>();
  const term = query.trim();
  if (term.length < 2) return null;
  return <div>
    <div className="collection-tabs online-tabs">{([['track','Songs'],['artist','Artists'],['album','Albums']] as const).map(([id,label]) =>
      <button type="button" className={kind === id ? 'selected' : ''} key={id} onClick={() => {setKind(id);setDetail(undefined);}}>{label}</button>)}</div>
    {detail ? <>
      <button className="text-btn" onClick={() => setDetail(undefined)}><ArrowLeft size={15}/> Search results</button>
      <div className="shelf-head online-detail"><h2>{detail.item.title}</h2><span>{[detail.item.artist, detail.item.date?.slice(0,10)].filter(Boolean).join(' · ')}</span></div>
      <OnlineResults key={`${detail.kind}:${detail.item.id}`} source="catalogue" kind={detail.kind}
        query={detail.kind === 'track' ? detail.item.title : detail.item.id} enabled
        select={detail.kind === 'discography' ? item => setDetail({ kind: 'tracklist', item }) : undefined}/>
    </> : <>
      <OnlineResults key={`catalogue:${kind}:${term}`} source="catalogue" kind={kind} query={term} enabled
        suggest={kind === 'track' ? suggest : undefined}
        select={item => setDetail({ kind: kind === 'artist' ? 'discography' : kind === 'album' ? 'tracklist' : 'track', item })}/>
      <OnlineResults key={`audius:${term}`} source="audius" kind="track" query={term} enabled={!metadataOnly && kind === 'track'}/>
    </>}
  </div>;
}

export function OnlineExplore() {
  return <OnlineResults source="audius" kind="track" query="" enabled/>;
}
