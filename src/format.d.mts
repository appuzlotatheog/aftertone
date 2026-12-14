import type { Track } from './types';
export function time(seconds: number): string;
export function bytes(size: number): string;
export function matches(track: { title: string; artist: string; album: string }, query: string): boolean;
export function quality(track?: Track): string;
