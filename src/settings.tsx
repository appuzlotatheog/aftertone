import { useEffect, useState, type ReactNode } from 'react';
import { ArrowRight, AudioLines, Check, ChevronRight, CircleHelp, Disc3, FolderOpen, Headphones, HardDrive, Link2, Moon, Radio, Settings2, SlidersHorizontal, Sun } from 'lucide-react';
import { Brand, Pill } from './components';
import { bytes } from './format.mjs';
import { call, desktop, notice, refresh, run, useApp } from './state';
import { SoulseekSettings } from './soulseek';
import { PRODUCT, type Device, type Settings, type Storage } from './types';

export type SettingPage = 'general' | 'audio' | 'appearance' | 'providers' | 'soulseek' | 'storage' | 'about';
const qualities = [['any','Any lossless'],['cd','Prefer 16-bit / 44.1 kHz'],['24','Prefer 24-bit'],['hires','Prefer 24-bit / 96 kHz'],['highest','Highest available'],['custom','Custom']];
const behaviours = [
  { id: 'local', title: 'Local first', detail: 'Prefer the music already on this device.', icon: Disc3 },
  { id: 'wait', title: 'Wait for lossless', detail: 'Choose lossless before starting playback.', icon: Headphones },
  { id: 'instant', title: 'Play when ready', detail: 'Wait for the selected Soulseek download, then play the verified file.', icon: Radio },
];
export const settingsTabs: { id: SettingPage; label: string; icon: typeof Disc3 }[] = [
  { id: 'general', label: 'General', icon: Settings2 }, { id: 'audio', label: 'Audio', icon: AudioLines },
  { id: 'appearance', label: 'Appearance', icon: Moon }, { id: 'soulseek', label: 'Soulseek', icon: Link2 },
  { id: 'storage', label: 'Storage', icon: HardDrive }, { id: 'about', label: 'About', icon: CircleHelp },
];

export function Section({ title, description, children }: { title: string; description?: string; children?: ReactNode }) {
  return <section className="settings-section"><header><h2>{title}</h2>{description && <p>{description}</p>}</header>{children}</section>;
}
function Field({ title, note, children }: { title: string; note?: string; children: ReactNode }) {
  return <label className="setting-row"><span><strong>{title}</strong>{note && <small>{note}</small>}</span><span className="setting-value">{children}</span></label>;
}
type Change = (next: Partial<Settings>) => void;
function Toggle({ checked, change }: { checked: boolean; change: (checked: boolean) => void }) {
  return <input type="checkbox" className="toggle" checked={checked} onChange={event => change(event.target.checked)}/>;
}
function QualitySettings({ settings, change }: { settings: Settings; change: Change }) {
  return <div className="setting-list">
    <Field title="Preferred quality" note="Choose the resolution you’d like to hear."><select value={settings.quality} onChange={event => change({ quality: event.target.value })}>
      {qualities.map(([id, name]) => <option key={id} value={id}>{name}</option>)}</select></Field>
    <Field title="Enforce quality" note="Require the selected lossless format for local playback."><Toggle checked={settings.strict} change={strict => change({ strict })}/></Field>
    {settings.quality === 'custom' && <><Field title="Sample rate"><select value={settings.custom_rate} onChange={event => change({ custom_rate: +event.target.value })}>
      {[44100,48000,88200,96000,176400,192000,384000].map(rate => <option key={rate} value={rate}>{rate / 1000} kHz</option>)}</select></Field>
      <Field title="Bit depth"><select value={settings.custom_depth} onChange={event => change({ custom_depth: +event.target.value })}>
        {[16,24,32].map(depth => <option key={depth} value={depth}>{depth}-bit</option>)}</select></Field></>}
  </div>;
}
async function chooseFolder(change: Change, key: 'music_folder' | 'watch_folder') {
  const path = await run<string | null>('folders');
  if (path) change({ [key]: path });
}
export function StorageControls({ settings, change }: { settings: Settings; change: Change }) {
  return <div className="setting-list">
    <Field title="Managed cache limit" note="Downloaded files can be kept here for offline playback."><select value={settings.cache_mb} onChange={event => change({ cache_mb: +event.target.value })}>
      {[256,512,1024,2048,4096,8192,16384,32768].map(size => <option key={size} value={size}>{size >= 1024 ? `${size / 1024} GB` : `${size} MB`}</option>)}</select></Field>
    <Field title="Automatic cleanup" note="Eligible cached files can be evicted when storage gets tight."><Toggle checked={settings.auto_cache} change={auto_cache => change({ auto_cache })}/></Field>
    <Field title="Cache grace period" note="Recently downloaded files stay protected during this period."><select value={settings.grace_hours} onChange={event => change({ grace_hours: +event.target.value })}>
      {[[0,'None'],[1,'1 hour'],[24,'1 day'],[72,'3 days'],[168,'1 week'],[720,'30 days']].map(([value,label]) => <option value={value} key={value}>{label}</option>)}</select></Field>
    <Field title="Metered connection" note="Block managed downloads when this preference is on."><Toggle checked={settings.metered} change={metered => change({ metered })}/></Field>
    <Field title="Permanent music folder" note={settings.music_folder ?? 'Choose where to save permanent copies.'}><button className="secondary" onClick={() => void chooseFolder(change,'music_folder')}>Choose folder</button></Field>
  </div>;
}

export function Onboarding({ close, importMusic }: { close: (openSoulseek?: boolean) => void; importMusic: () => Promise<void> }) {
  const stored = useApp(state => state.library.settings);
  const [settings, setSettings] = useState(stored);
  const [step, setStep] = useState(0);
  const change: Change = next => setSettings(current => ({ ...current, ...next }));
  const titles = ['Make it yours.','Choose your sound.','Set your pace.','Bring your music.','Make some room.'];
  const descriptions = ['A home for the music you keep.','Set a quality preference for listening. You can change it anytime.',
    'Choose your playback preference.','Import local music or connect to Soulseek.','Choose where downloaded music should live.'];
  const finish = async (openSoulseek = false) => {
    try {
      if (desktop) { await call('save_settings', { settings: { ...settings, onboarded: true } }); await refresh(); }
      close(openSoulseek);
    } catch (err) { notice(String(err)); }
  };
  return <div className="onboarding-wrap"><section className="onboarding" role="dialog" aria-modal="true" aria-labelledby="onboarding-title">
    <div className="onboarding-top"><Brand/><div className="step-dots" aria-label={`Step ${step+1} of 5`}>{titles.map((title, index) => <i key={title} className={index <= step ? 'filled' : ''}/>)}</div></div>
    <div className="onboarding-content">
      {step === 0 && <div className="onboarding-disc"><div/><AudioLines size={34}/></div>}
      <h1 id="onboarding-title">{titles[step]}</h1><p>{descriptions[step]}</p>
      {step === 1 && <QualitySettings settings={settings} change={change}/>}
      {step === 2 && <div className="choice-list">{behaviours.map(item => <button key={item.id} onClick={() => change({ behaviour: item.id })} className={settings.behaviour === item.id ? 'chosen' : ''}>
        <item.icon size={21}/><span><strong>{item.title}</strong><small>{item.detail}</small></span>{settings.behaviour === item.id && <Check size={17}/>}</button>)}</div>}
      {step === 3 && <div className="choice-list">
        <button onClick={() => void importMusic()}><FolderOpen size={22}/><span><strong>Import music folder</strong><small>FLAC, WAV, MP3 and more.</small></span><ChevronRight size={17}/></button>
        <button onClick={() => void finish(true)}><Radio size={22}/><span><strong>Connect to Soulseek</strong><small>Set up your account and choose folders to share.</small></span><ChevronRight size={17}/></button>
      </div>}
      {step === 4 && <StorageControls settings={settings} change={change}/>}
    </div>
    <div className="onboarding-bottom">
      <button className="text-btn" onClick={() => step ? setStep(step - 1) : void finish()}>{step ? 'Back' : 'Use defaults'}</button>
      <button className="primary" onClick={() => step === 4 ? void finish() : setStep(step + 1)}>{step === 4 ? 'Start listening' : step === 0 ? 'Get started' : 'Continue'}<ArrowRight size={17}/></button>
    </div>
  </section></div>;
}

export function SettingsView({ page, navigate, setup }: { page: SettingPage; navigate: (p: SettingPage) => void; setup: () => void }) {
  const settings = useApp(state => state.library.settings);
  const diagnostics = useApp(state => state.diagnostics);
  const [devices, setDevices] = useState<Device[]>();
  const [storage, setStorage] = useState<Storage>();
  const change: Change = next => {
    const before = useApp.getState().library;
    const updated = { ...before.settings, ...next };
    useApp.setState({ library: { ...before, settings: updated } });
    void call('save_settings', { settings: updated }).catch(err => { notice(String(err)); void refresh(); });
  };
  const loadStorage = () => void run<Storage>('storage_info').then(setStorage);
  useEffect(() => {
    if (page === 'audio') void run<Device[]>('devices').then(setDevices);
    if (page === 'storage') loadStorage();
  }, [page,settings.cache_mb]);
  const changeStorage = async (action: string, id?: number) => {
    try { await call('storage_action', { action, id }); await refresh(); loadStorage(); notice(action === 'save' ? 'Permanent copy saved' : 'Storage updated'); }
    catch (err) { notice(String(err)); }
  };
  return <div className="page settings-page"><h1>Settings</h1><div className="settings-tabs" aria-label="Settings categories">
    {settingsTabs.map(tab => <button key={tab.id} className={tab.id === page ? 'selected' : ''} onClick={() => navigate(tab.id)}><tab.icon size={16}/>{tab.label}</button>)}</div>
    {page === 'general' && <><Section title="Playback behaviour" description="Local files remain available offline.">
      <div className="setting-list"><Field title="Source preference" note="Download and play waits for verification."><select value={settings.behaviour} onChange={event => change({ behaviour: event.target.value })}>
        {behaviours.map(item => <option key={item.id} value={item.id}>{item.title}</option>)}</select></Field></div>
    </Section><Section title="Setup"><button className="secondary" onClick={setup}>Run setup again<ChevronRight size={16}/></button></Section></>}
    {page === 'audio' && <><Section title="Audio quality"><QualitySettings settings={settings} change={change}/></Section><Section title="Audio output">
      <div className="setting-list"><Field title="Output device" note={devices ? (devices.length ? 'Select a system output.' : 'No devices were reported.') : 'Discovering devices…'}>
        <select value={settings.device ?? ''} onChange={event => change({ device: event.target.value || null })}><option value="">System default</option>
          {settings.device && !devices?.some(device => device.id === settings.device) && <option value={settings.device}>Saved device</option>}
          {devices?.map(device => <option key={device.id} value={device.id}>{device.label}</option>)}</select></Field>
        <Field title="Direct mode" note="Requests the source rate when supported and bypasses software volume."><Toggle checked={settings.direct} change={direct => change({ direct })}/></Field></div>
    </Section></>}
    {page === 'appearance' && <Section title="Theme" description="Choose the look of your library and player."><div className="theme-choices">
      {(['dark','light'] as const).map(theme => <button key={theme} className={settings.theme === theme ? 'chosen' : ''} onClick={() => change({ theme })}>
        <span className={`theme-preview ${theme}`}><i/><b/><b/><b/></span><span>{theme === 'dark' ? <Moon size={16}/> : <Sun size={16}/>} {theme === 'dark' ? 'Dark' : 'Light'}</span>
      </button>)}</div></Section>}
    {(page === 'soulseek' || page === 'providers') && <SoulseekSettings/>}
    {page === 'storage' && <><Section title="Managed storage">
      {storage && <div className="storage-meter"><progress value={storage.bytes} max={storage.limit}/><span>{bytes(storage.bytes)} of {bytes(storage.limit)}</span></div>}
      <StorageControls settings={settings} change={change}/>
    </Section><Section title="Cached music" description="Imported files and permanent copies stay outside the cache.">
      <button className="secondary" disabled={!storage?.entries.some(entry => entry.eligible)} onClick={() => void changeStorage('cleanup')}>Clean eligible cache</button>
      {storage?.entries.map(entry => <div className="setting-row" key={entry.id}><span><strong>{entry.title}</strong><small>{bytes(entry.size)} · {entry.reason}</small></span>
        <span className="setting-value"><button className="secondary" onClick={() => void changeStorage('pin',entry.id)}>{entry.pinned ? 'Unpin' : 'Pin'}</button><button className="secondary" onClick={() => void changeStorage('save',entry.id)}>Save copy</button></span></div>)}
    </Section></>}
    {page === 'about' && <Section title={PRODUCT} description="Local-first music playback with a native Rust audio engine.">
      <Pill>Version {diagnostics?.version ?? '0.1.0'}</Pill>
      <dl className="signal"><div><dt>Platform</dt><dd>{diagnostics?.os ?? 'Browser preview'}</dd></div><div><dt>Audio</dt><dd>Symphonia · CPAL</dd></div>
      <div><dt>Library</dt><dd>Local SQLite</dd></div><div><dt>Soulseek</dt><dd>Managed Nicotine+ runtime</dd></div></dl>
      {diagnostics?.fixtures && <div className="button-row"><button className="secondary" onClick={() => void run('fixture_import', {}, true)}>Load development collection</button>
        <button className="primary" onClick={() => void run('transition_demo')}>Run stream-to-FLAC demo</button></div>}
    </Section>}
  </div>;
}

export { SlidersHorizontal };
