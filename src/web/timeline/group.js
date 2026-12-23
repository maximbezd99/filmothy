// Clips moved together, by the rules of the server's src/server/board/timeline/group.rs. In whole frames, so
// that many small moves add up exactly.

import { framesOf, snap } from './model.js';

const EPS = 1e-6;

// `moves`: [{ ids, frames, tracks }], with `tracks` down, or up if negative.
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

// -> { why } if they can't go there, else { lo, bad }: the lowest shift, and the shifts that would
// overlap a clip that stays, as sorted open ranges.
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
      const s = framesOf(tl, c.start), e = framesOf(tl, c.start + c.duration);
      lo = Math.max(lo, -s);
      for (const o of stay) bad.push([framesOf(tl, o.start) - e, framesOf(tl, o.start + o.duration) - s]);
    }
  }
  bad.sort((a, b) => a[0] - b[0]);
  const merged = [];
  for (const [a, b] of bad) {
    const last = merged[merged.length - 1];
    if (last && a < last[1]) last[1] = Math.max(last[1], b);   // one that starts where the last ends leaves that shift free
    else if (b - a > 1) merged.push([a, b]);
  }
  return { lo, bad: merged };
}

export const free = (r, f) => f >= r.lo && !r.bad.some(([a, b]) => f > a && f < b);

export function nearest(r, f) {
  f = Math.max(f, r.lo);
  const hit = r.bad.find(([a, b]) => f > a && f < b);
  if (!hit) return f;
  const [a, b] = hit;
  return a >= r.lo && f - a <= b - f ? a : b;
}

export function upTo(r, f0, f) {
  if (f >= f0) {
    const wall = r.bad.find(([a, b]) => b > f0 && a < f);
    return wall ? Math.max(f0, wall[0]) : f;
  }
  const back = r.bad.filter(([a, b]) => a < f0 && b > f);
  const wall = back[back.length - 1];
  return Math.max(r.lo, wall ? Math.min(f0, wall[1]) : f);
}

export function after(tl, c, all) {
  const at = c.start - EPS, out = new Set([c.id]);
  for (const t of tl.tracks) {
    if (!(all ? !t.locked : t.clips.includes(c))) continue;
    for (const o of t.clips) if (o.start >= at) out.add(o.id);
  }
  return out;
}

export function from(tl, t, tracks) {
  const out = new Set();
  for (const k of tl.tracks) if (tracks ? tracks.includes(k.id) : !k.locked) for (const o of k.clips) if (o.start >= t - EPS) out.add(o.id);
  return out;
}
