import { createRoot } from 'react-dom/client';
import { useCallback, useEffect, useRef, useState } from 'react';
import { Album, ArrowLeft, ChevronLeft, ChevronRight, Compass, Download, FolderHeart, Heart, History, House, LibraryBig, ListMusic, PanelLeftClose, PanelLeftOpen, Plus, Search, Settings, Users, X } from 'lucide-react';
import '@fontsource-variable/inter';
import './styles.css';
import { Brand, IconButton } from './components';
import { Collection, Home, SearchPage } from './pages';
import { NowPlaying, Player, SidePanel, type Panel } from './player';
import { Onboarding, SettingsView, type SettingPage } from './settings';
import { call, connect, desktop, notice, refresh, run, useApp } from './state';
import { SoulseekIndicator, SoulseekNetwork, SoulseekTransfers, submitSearch, watchSoulseek } from './soulseek';

type Route = { page: string; id?: number };
const primary = [
  { page:'home', title:'Home', icon:House }, { page:'search',title:'Search',icon:Search }, { page:'network',title:'Soulseek',icon:Compass }
];
const libraryNav = [
  { page:'library',title:'Songs',icon:LibraryBig }, { page:'albums',title:'Albums',icon:Album }, { page:'artists',title:'Artists',icon:Users },
  { page:'favourite',title:'Favourites',icon:Heart }, { page:'recent',title:'Recently played',icon:History }, { page:'playlists',title:'Playlists',icon:ListMusic }
];

function App() {
  const library = useApp(state => state.library);
  const trackId = useApp(state => state.playback.track);
  const diagnostics = useApp(state => state.diagnostics);
  const message = useApp(state => state.notice);
  const stream = useApp(state => state.playback.stream_track);
  const track = stream ?? library.tracks.find(track => track.id === trackId);
  const [routes,setRoutes] = useState<Route[]>([{ page:'home' }]);
  const [position,setPosition] = useState(0);
  const [query,setQuery] = useState('');
  const [collapsed,setCollapsed] = useState(false);
  const [expanded,setExpanded] = useState(false);
  const [panel,setPanel] = useState<Panel>();
  const [welcome,setWelcome] = useState<boolean>();
  const [creating,create] = useState(false);
  const [playlistName,name] = useState('');
  const [importing,setImporting] = useState(false);
  const view = useRef<HTMLElement>(null);
  const topSearch = useRef<HTMLInputElement>(null);
  const route = routes[position];
  const go = (page: string, id?: number) => {
    if (route.page !== page || route.id !== id) { setRoutes([...routes.slice(0,position+1),{page,id}]); setPosition(position+1); }
    setExpanded(false);
  };
  const panelToggle = (value: Panel) => setPanel(panel === value ? undefined : value);
  const addPlaylist = () => {name('');create(true);};
  const importMusic = useCallback(async () => {
    setImporting(true);
    try {
      const result = await call<{ added:number; ignored:number } | null>('import_folder');
      if (result) { await refresh(); notice(`${result.added} tracks added${result.ignored ? ` · ${result.ignored} unreadable` : ''}`); }
    } catch (err) {notice(String(err));}
    finally {setImporting(false);}
  },[]);
  useEffect(connect,[]);
  useEffect(watchSoulseek,[]);
  useEffect(() => {document.documentElement.dataset.theme=library.settings.theme;},[library.settings.theme]);
  useEffect(() => {view.current?.scrollTo(0,0);},[route]);
  useEffect(() => {
    const key = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'k') {event.preventDefault();topSearch.current?.focus();}
      if (event.key === 'Escape') {setPanel(undefined);setExpanded(false);create(false);void run('fullscreen',{enabled:false});}
      const editing = event.target instanceof HTMLElement && event.target.closest('input,textarea,button,select,[contenteditable]');
      if ((event.key === 'ArrowLeft' || event.key === 'ArrowRight') && !editing && useApp.getState().playback.track) {
        event.preventDefault();
        const position = useApp.getState().playback.position;
        void run('transport', { action: 'seek', value: Math.max(0, position + (event.key === 'ArrowRight' ? 5 : -5)) });
      }
      if (event.code === 'Space' && !editing) {
        event.preventDefault();void run('transport',{action:'toggle'});
      }
    };
    window.addEventListener('keydown',key);
    return () => window.removeEventListener('keydown',key);
  },[]);
  const nav = (link: typeof primary[number]) => <button key={link.page} onClick={() => go(link.page)} title={link.title}
    className={`nav-link ${route.page === link.page ? 'current' : ''}`} aria-current={route.page === link.page ? 'page' : undefined}><link.icon size={19}/><span>{link.title}</span></button>;
  const onboarding = welcome ?? (Boolean(diagnostics) && !library.settings.onboarded);
  return <div className={`app ${collapsed ? 'collapsed' : ''}`}>
    <aside className="sidebar" aria-label="Main navigation">
      <div className="sidebar-brand"><button className="plain" onClick={() => go('home')} aria-label="Aftertone Home"><Brand/></button>
        <IconButton label={collapsed ? 'Expand navigation' : 'Collapse navigation'} onClick={() => setCollapsed(!collapsed)}>{collapsed ? <PanelLeftOpen size={17}/> : <PanelLeftClose size={17}/>}</IconButton></div>
      <nav><div className="nav-group">{primary.map(nav)}</div><div className="nav-group"><span className="nav-caption">LIBRARY</span>{libraryNav.map(nav)}</div>
      <div className="nav-group playlists-nav"><div className="nav-caption">YOUR PLAYLISTS<IconButton label="New playlist" onClick={addPlaylist}><Plus size={16}/></IconButton></div>
        {library.playlists.map(list => <button key={list.id} className={`nav-link ${route.page === 'playlist' && route.id === list.id ? 'current' : ''}`} title={list.name} onClick={() => go('playlist',list.id)}><FolderHeart size={18}/><span>{list.name}</span></button>)}</div></nav>
      <div className="side-bottom"><button className={`nav-link ${route.page === 'downloads' ? 'current' : ''}`} title="Downloads" onClick={() => go('downloads')}><Download size={19}/><span>Downloads</span></button>
        <button className={`nav-link ${route.page.startsWith('settings') ? 'current' : ''}`} title="Settings" onClick={() => go('settings-general')}><Settings size={19}/><span>Settings</span></button></div>
    </aside>
    <div className="content">
      <header className="topbar"><div className="history-controls">
        <IconButton label="Go back" disabled={!position} onClick={() => {setPosition(position-1);setExpanded(false);}}><ChevronLeft size={21}/></IconButton>
        <IconButton label="Go forward" disabled={position>=routes.length-1} onClick={() => {setPosition(position+1);setExpanded(false);}}><ChevronRight size={21}/></IconButton></div>
        <form className="top-search" onSubmit={event => {event.preventDefault();go('search');void submitSearch(query);}}><Search size={17}/><input ref={topSearch} aria-label="Quick search" placeholder="Search your music" value={query}
          onChange={event => {setQuery(event.target.value);if (route.page !== 'search') go('search');}}/><kbd>Ctrl K</kbd></form>
        <SoulseekIndicator open={() => go('settings-soulseek')}/>
      </header>
      <main className="view" ref={view}>
        {!desktop && <div className="browser-note">Browser preview. Open the desktop app to import or hear music.</div>}
        {route.page === 'home' && <Home go={go} importMusic={importMusic}/>}
        {route.page === 'search' && <SearchPage go={go} query={query} change={setQuery}/>}
        {route.page === 'network' && <SoulseekNetwork go={go}/>}
        {route.page === 'downloads' && <div className="page"><div className="page-title"><h1>Downloads</h1></div><SoulseekTransfers/></div>}
        {route.page.startsWith('settings-') && <SettingsView page={route.page.slice(9) as SettingPage} navigate={page => go(`settings-${page}`)} setup={() => setWelcome(true)}/>}
        {['library','albums','artists','playlists','album','artist','playlist','favourite','recent'].includes(route.page) && <Collection page={route.page} id={route.id} go={go} importMusic={importMusic} create={addPlaylist}/>}
      </main>
      {expanded && <NowPlaying track={track} close={() => setExpanded(false)} panel={panelToggle}/>}
      {panel && <SidePanel type={panel} close={() => setPanel(undefined)} track={track}/>}
    </div>
    <Player track={track} open={() => setExpanded(!expanded)} panel={panelToggle} downloads={() => go('downloads')} devices={() => go('settings-audio')}/>
    {onboarding && <Onboarding close={openSoulseek => {setWelcome(false); if(openSoulseek) go('settings-soulseek');}} importMusic={importMusic}/>}
    {creating && <div className="dialog-backdrop"><section className="dialog" role="dialog" aria-modal="true" aria-labelledby="playlist-title">
      <div className="dialog-heading"><h2 id="playlist-title">New playlist</h2><IconButton label="Close" onClick={() => create(false)}><X size={20}/></IconButton></div>
      <form onSubmit={async event => {event.preventDefault();try {await call('playlist',{action:'create',name:playlistName});await refresh();create(false);go('playlists');} catch(err){notice(String(err));}}}>
        <input aria-label="Playlist name" placeholder="Playlist name" autoFocus value={playlistName} onChange={event => name(event.target.value)} maxLength={100} required/>
        <div className="button-row"><button type="button" className="secondary" onClick={() => create(false)}><ArrowLeft size={15}/> Cancel</button><button className="primary">Create playlist</button></div></form>
    </section></div>}
    {(message || importing) && <div className="toast" role="status">{importing ? 'Reading your music folder…' : message}</div>}
  </div>;
}
createRoot(document.getElementById('root')!).render(<App/>);
