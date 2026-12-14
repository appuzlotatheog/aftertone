import test from 'node:test';
import assert from 'node:assert/strict';
import { bytes, matches, quality, time } from '../src/format.mjs';

test('timestamps and storage quantities', () => {
  assert.equal(time(123.9), '2:03');
  assert.equal(time(-5), '0:00');
  assert.equal(bytes(1_048_576), '1.0 MB');
});
test('search matches tokens across normalized metadata', () => {
  const track={title:'Ａtlas',artist:'The Meridian',album:'Field Notes'};
  assert.equal(matches(track,'  atlas MERIDIAN '),true);
  assert.equal(matches(track,'atlas alternate'),false);
});
test('quality labels only report available properties', () => {
  assert.equal(quality({codec:'FLAC',depth:24,rate:96000}),'FLAC · 24-bit · 96 kHz');
  assert.equal(quality({codec:'MP3'}),'MP3');
});
