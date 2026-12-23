// A timeline's rules, kept the same as the server's in src/server/media/render/mod.rs and
// src/server/board/timeline/place.rs.

import { clockTime } from '../lib/format.js';

const EPS = 1e-6;
const STILL_SECONDS = 3;   // s a picture or text lasts when put on a track

// Frame n is the moment n / fps; a clip covers whole frames.
export const frameOf = (tl, t) => Math.max(0, Math.floor(t * tl.fps + EPS));

// Where to seek a video to show the frame at `t`: sought to exactly where a frame starts, browsers
// may show the one before.
export const insideFrame = (tl, t) => Math.max(t, frameOf(tl, t) / tl.fps + 0.001);
export const framesOf = (tl, seconds) => Math.round(seconds * tl.fps);
export const snap = (tl, t) => Math.round(Math.round(t * tl.fps) / tl.fps * 1e6) / 1e6;

export const duration = (tl) => tl.tracks.reduce((m, t) => t.clips.reduce((n, c) => Math.max(n, c.start + c.duration), m), 0);

export const plays = (tl, track) => track.solo || !tl.tracks.some((t) => t.solo);

const onAt = (tl, c, n) => n >= framesOf(tl, c.start) && n < framesOf(tl, c.start) + Math.max(1, framesOf(tl, c.duration));

export const sourceTime = (tl, c, n) => (c.from || 0) + (n - framesOf(tl, c.start)) / tl.fps;

export const fits = (kind, track) => (track === 'video' ? ['image', 'video', 'text'] : ['audio', 'video']).includes(kind);

// Lowest first: the last track is at the bottom.
export function shownAt(tl, n) {
  const out = [];
  for (let i = tl.tracks.length - 1; i >= 0; i--) {
    const t = tl.tracks[i];
    if (t.kind !== 'video' || t.hidden || !plays(tl, t)) continue;
    for (const c of t.clips) if (onAt(tl, c, n)) out.push([t, c]);
  }
  return out;
}

export function edges(tl, playhead, except) {
  const out = [0];
  if (playhead != null) out.push(playhead);
  for (const t of tl.tracks) for (const c of t.clips) if (!except?.has(c.id)) out.push(c.start, c.start + c.duration);
  return out.sort((a, b) => a - b);
}

export function closest(xs, v) {
  let lo = 0, hi = xs.length - 1;
  while (lo < hi) { const m = (lo + hi) >> 1; if (xs[m] < v) lo = m + 1; else hi = m; }
  return lo > 0 && v - xs[lo - 1] < xs[lo] - v ? xs[lo - 1] : xs[lo];
}

export function snapTo(tl, t, within, playhead, skip) {
  const at = closest(edges(tl, playhead, new Set([skip])), t);
  return Math.abs(at - t) < within ? at : null;
}

export function edgeFrom(tl, t, d) {
  const all = edges(tl);
  return d > 0 ? all.find((v) => v > t + EPS) ?? duration(tl) : all.findLast((v) => v < t - EPS) ?? 0;
}

export const lengthOf = (it) => ((it.kind === 'video' || it.kind === 'audio') && it.seconds ? it.seconds : STILL_SECONDS);

function gaps(track) {
  const out = [];
  let at = 0;
  for (const c of [...track.clips].sort((a, b) => a.start - b.start)) {
    if (c.start > at + EPS) out.push([at, c.start]);
    at = Math.max(at, c.start + c.duration);
  }
  out.push([at, Infinity]);
  return out;
}

export const gapAt = (track, t) => gaps(track).find(([a, b]) => b !== Infinity && t >= a - EPS && t < b - EPS) || null;

export function roomOf(track, c) {
  let before = 0, after = Infinity;
  for (const o of track.clips) {
    if (o.id === c.id) continue;
    if (o.start + o.duration <= c.start + EPS) before = Math.max(before, o.start + o.duration);
    if (o.start >= c.start + c.duration - EPS) after = Math.min(after, o.start);
  }
  return { before, after };
}

const clipAt = (track, t) => track.clips.find((c) => t >= c.start - EPS && t < c.start + c.duration - EPS) || null;

// Over a clip it goes to that clip's nearer edge; without room there, what's later moves along.
export function placing(tl, track, it, s) {
  const d = Math.max(1, Math.floor(lengthOf(it) * tl.fps + EPS)) / tl.fps;   // rounded down to a frame, as the server does
  s = snap(tl, Math.max(0, s));
  const under = clipAt(track, s);
  if (under) s = s - under.start < under.start + under.duration - s ? under.start : snap(tl, under.start + under.duration);
  const free = gaps(track).some(([a, b]) => s >= a - EPS && s + d <= b + EPS);
  return { start: s, duration: d, insert: !free, op: { op: 'add_clip', item: it.id, track: track.id, start: s, ...(free ? {} : { mode: 'insert' }) } };
}

export function nameOf(it) {
  if (!it) return 'missing';
  if (it.kind === 'text') return (it.text || '').trim().split(/\s+/).join(' ').slice(0, 40) || 'text';
  return it.caption || (it.file || '').split('/').pop().replace(/\.[^.]+$/, '');
}

// m:ss.ff, where ff is frames.
export function timecode(tl, t) {
  const n = Math.round(t * tl.fps), f = n % tl.fps, s = Math.floor(n / tl.fps);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}.${String(f).padStart(2, '0')}`;
}

export const lengthText = (s, digits, unit) => (s >= 60 ? clockTime(s) : `${+s.toFixed(digits)}${unit}`);
