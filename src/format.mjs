export function time(seconds) {
  const whole = Math.max(0, Math.floor(seconds || 0));
  return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, '0')}`;
}
export function bytes(size) {
  if (size >= 1024 ** 3) return `${(size / 1024 ** 3).toFixed(1)} GB`;
  if (size >= 1024 ** 2) return `${(size / 1024 ** 2).toFixed(1)} MB`;
  return `${Math.round(size / 1024)} KB`;
}
export function matches(track, query) {
  const normalize = value => value.normalize('NFKC').toLocaleLowerCase().trim();
  const metadata = normalize([track.title, track.artist, track.album].join(' '));
  return normalize(query).split(/\s+/).every(part => metadata.includes(part));
}
export function quality(track) {
  if (!track) return '';
  return [track.codec, track.depth ? `${track.depth}-bit` : '', track.rate ? `${track.rate / 1000} kHz` : ''].filter(Boolean).join(' · ');
}
