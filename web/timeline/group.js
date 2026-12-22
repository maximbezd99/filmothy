// Clips moved together, as the server's move_clips has it (src/board/timeline/group.rs):
// where they can go (never onto a clip that stays), what's after a moment, and the
// timeline as moves the page shows before the server has made them leave it. In frames
// (whole numbers), so that many small moves add up exactly. Pure: nothing here touches
// the page.

import { snap } from './model.js';

const EPS = 1e-6;
const frames = (tl, s) => Math.round(s * tl.fps);

// The timeline with `moves` ({ ids: Set, frames, tracks }, in order) made: each moves its clips
// `frames` along and `tracks` down (up if negative). The same timeline if there are none.
export function moved(tl, moves) {
  if (!moves.length) return tl;
  const tracks = tl.tracks.map((t) => ({ ...t, clips: t.clips.slice() }));
  for (const m of moves) {
    const going = [];
    tracks.forEach((t, i) => {
      if (!t.clips.some((c) => m.ids.has(c.id))) return;
      for (const c of t.clips) if (m.ids.has(c.id)) going.push([i, c]);
      t.clips = t.clips.filter((c) => !m.ids.has(c.id));
    });
    for (const [i, c] of going) {
      const to = tracks[i + m.tracks] ? i + m.tracks : i;
      tracks[to].clips.push({ ...c, start: snap(tl, c.start + m.frames / tl.fps) });
    }
    for (const t of tracks) t.clips.sort((a, b) => a.start - b.start);
  }
  return { ...tl, tracks };
}

// Where clips `ids` can go, moved `n` tracks down together: { lo, bad } in frames, or { why } if
// they can't go to those tracks. `lo`: the furthest back they go (the first at 0); `bad`: the
// moves that would overlap a clip that stays, as open stretches (a, b), sorted, none touching.
export function room(tl, ids, n) {
  let lo = -Infinity;
  const bad = [];
  for (let i = 0; i < tl.tracks.length; i++) {
    const t = tl.tracks[i], mine = t.clips.filter((c) => ids.has(c.id));
    if (!mine.length) continue;
    const d = tl.tracks[i + n];
    if (t.locked) return { why: `${t.name} is locked` };
    if (!d) return { why: 'there’s no track there' };
    if (d.kind !== t.kind) return { why: `${d.name} is ${d.kind === 'audio' ? 'an' : 'a'} ${d.kind} track` };
    if (d.locked) return { why: `${d.name} is locked` };
    const stay = d.clips.filter((o) => !ids.has(o.id));
    for (const c of mine) {
      const s = frames(tl, c.start), e = frames(tl, c.start + c.duration);
      lo = Math.max(lo, -s);
      for (const o of stay) bad.push([frames(tl, o.start) - e, frames(tl, o.start + o.duration) - s]);
    }
  }
  bad.sort((a, b) => a[0] - b[0]);
  const merged = [];
  for (const [a, b] of bad) {
    const last = merged[merged.length - 1];
    if (last && a < last[1]) last[1] = Math.max(last[1], b);   // (no whole frame free between them)
    else if (b - a > 1) merged.push([a, b]);   // (a frame or more in the way)
  }
  return { lo, bad: merged };
}

// Whether a move of `f` frames is free in room `r`.
export const free = (r, f) => f >= r.lo && !r.bad.some(([a, b]) => f > a && f < b);

// The free move nearest `f` (jumping past what's in the way, to the nearest place they fit).
export function nearest(r, f) {
  f = Math.max(f, r.lo);
  const hit = r.bad.find(([a, b]) => f > a && f < b);
  if (!hit) return f;
  const [a, b] = hit;
  return a >= r.lo && f - a <= b - f ? a : b;
}

// How far from `f0` (free) towards `f` they go before running into something (or 0).
export function upTo(r, f0, f) {
  if (f >= f0) {
    const wall = r.bad.find(([a, b]) => b > f0 && a < f);
    return wall ? Math.max(f0, wall[0]) : f;
  }
  const back = r.bad.filter(([a, b]) => a < f0 && b > f);
  const wall = back[back.length - 1];
  return Math.max(r.lo, wall ? Math.min(f0, wall[1]) : f);
}

// The clips from clip `c` on: those that start where it does or later, on its track or (`all`) on
// every unlocked track. Their ids.
export function after(tl, c, all) {
  const at = c.start - EPS, out = new Set([c.id]);
  for (const t of tl.tracks) {
    if (!(all ? !t.locked : t.clips.includes(c))) continue;
    for (const o of t.clips) if (o.start >= at) out.add(o.id);
  }
  return out;
}

// The same from time `t` on (clips already on at `t` stay out), on `tracks` (ids) or every unlocked one.
export function from(tl, t, tracks) {
  const out = new Set();
  for (const k of tl.tracks) if (tracks ? tracks.includes(k.id) : !k.locked) for (const o of k.clips) if (o.start >= t - EPS) out.add(o.id);
  return out;
}

// Every clip's edges (and 0 and the playhead), sorted, but those of clips `ids`: what moved clips snap to.
export function edges(tl, ids, playhead) {
  const out = [0];
  if (playhead != null) out.push(playhead);
  for (const t of tl.tracks) for (const c of t.clips) if (!ids.has(c.id)) out.push(c.start, c.start + c.duration);
  return out.sort((a, b) => a - b);
}

// The one of sorted `xs` nearest `v`.
export function closest(xs, v) {
  let lo = 0, hi = xs.length - 1;
  while (lo < hi) { const m = (lo + hi) >> 1; if (xs[m] < v) lo = m + 1; else hi = m; }
  return lo > 0 && v - xs[lo - 1] < xs[lo] - v ? xs[lo - 1] : xs[lo];
}
