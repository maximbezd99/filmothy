// A timeline's rules, as the server has them (src/media/render/mod.rs): what's on at
// a moment, which frame of a source shows, what covers what. Pure: nothing here
// touches the page.

// Frame n is the moment n / fps; a clip covers whole frames.
export const frameOf = (tl, t) => Math.max(0, Math.floor(t * tl.fps + 1e-6));
export const framesOf = (tl, seconds) => Math.round(seconds * tl.fps);
export const snap = (tl, t) => Math.round(Math.round(t * tl.fps) / tl.fps * 1e6) / 1e6;

export const duration = (tl) => tl.tracks.reduce((m, t) => t.clips.reduce((n, c) => Math.max(n, c.start + c.duration), m), 0);

// A track is seen and heard (hidden and muted aside) unless others are soloed and it isn't.
export const plays = (tl, track) => track.solo || !tl.tracks.some((t) => t.solo);

// Is clip `c` on at frame n?
export const onAt = (tl, c, n) => n >= framesOf(tl, c.start) && n < framesOf(tl, c.start) + Math.max(1, framesOf(tl, c.duration));

// Seconds into its source at frame n.
export const sourceTime = (tl, c, n) => (c.from || 0) + (n - framesOf(tl, c.start)) / tl.fps;

// What can go on a track of each kind.
export const fits = (kind, track) => (track === 'video' ? ['image', 'video', 'text'] : ['audio', 'video']).includes(kind);

// The clips seen at frame n, lowest first (the last track is at the bottom): [track, clip].
export function shownAt(tl, n) {
  const out = [];
  for (let i = tl.tracks.length - 1; i >= 0; i--) {
    const t = tl.tracks[i];
    if (t.kind !== 'video' || t.hidden || !plays(tl, t)) continue;
    for (const c of t.clips) if (onAt(tl, c, n)) out.push([t, c]);
  }
  return out;
}

// The clips heard: [track, clip, volume] of every clip with sound that plays.
export function heard(tl) {
  const out = [];
  for (const t of tl.tracks) {
    if (t.muted || !plays(tl, t)) continue;
    for (const c of t.clips) out.push([t, c, (c.volume ?? 1) * (t.volume ?? 1)]);
  }
  return out;
}

// Where a picture iw×ih goes in a frame w×h: `contain` (whole) or `cover` (filling it).
export function fitRect(iw, ih, w, h, fit) {
  const k = fit === 'cover' ? Math.max(w / iw, h / ih) : Math.min(w / iw, h / ih);
  const dw = iw * k, dh = ih * k;
  return [(w - dw) / 2, (h - dh) / 2, dw, dh];
}

// The time to snap to near t: an edge of a clip (other than `skip`), the playhead or 0.
export function snapTo(tl, t, within, playhead, skip) {
  let best = null, gap = within;
  const look = (v) => { const d = Math.abs(v - t); if (d < gap) { gap = d; best = v; } };
  look(0);
  if (playhead != null) look(playhead);
  for (const tr of tl.tracks) for (const c of tr.clips) if (c.id !== skip) { look(c.start); look(c.start + c.duration); }
  return best;
}

// ---------- room on a track: clips never cut into each other when moved or trimmed by hand ----------

export const STILL_SECONDS = 3;   // how long a picture or text is when put on a track (as the server has it)
const EPS = 1e-6;

// How long a board item is as a clip (its whole length, or a still's).
export const lengthOf = (it) => ((it.kind === 'video' || it.kind === 'audio') && it.seconds ? it.seconds : STILL_SECONDS);

// The free stretches of a track, [from, to] (the last one open-ended), leaving out clip `skip`.
export function gaps(track, skip) {
  const out = [];
  let at = 0;
  for (const c of [...track.clips].filter((c) => c.id !== skip).sort((a, b) => a.start - b.start)) {
    if (c.start > at + EPS) out.push([at, c.start]);
    at = Math.max(at, c.start + c.duration);
  }
  out.push([at, Infinity]);
  return out;
}

// Where a clip `d` long goes on a track when wanted at `s`: there if it's free, else as near as it
// fits (up against a neighbour, or in the nearest stretch that's long enough).
export function placeNear(track, s, d, skip) {
  let best = null;
  for (const [a, b] of gaps(track, skip)) {
    if (b - a < d - EPS) continue;
    const at = Math.min(Math.max(s, a), b - d), off = Math.abs(at - s);
    if (!best || off < best.off) best = { at, off };
  }
  return Math.max(0, best.at);
}

// How far clip c can stretch: from where the clip before it ends to where the one after starts.
export function roomOf(track, c) {
  let before = 0, after = Infinity;
  for (const o of track.clips) {
    if (o.id === c.id) continue;
    if (o.start + o.duration <= c.start + EPS) before = Math.max(before, o.start + o.duration);
    if (o.start >= c.start + c.duration - EPS) after = Math.min(after, o.start);
  }
  return { before, after };
}

// The clip under time t on a track, if any.
export const clipAt = (track, t) => track.clips.find((c) => t >= c.start - EPS && t < c.start + c.duration - EPS) || null;

// m:ss.ff (frames) for a time on a timeline.
export function timecode(tl, t) {
  const n = Math.round(t * tl.fps), f = n % tl.fps, s = Math.floor(n / tl.fps);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}.${String(f).padStart(2, '0')}`;
}

// Where board item `it` goes on a track if put at time `s`, and the edit that puts it there: where
// it's dropped if there's room; over a clip, at that clip's nearer edge, moving what follows later
// (nothing is cut); with no room after it, pushing on what's after it.
export function placing(tl, track, it, s) {
  const d = Math.max(1, Math.floor(lengthOf(it) * tl.fps + 1e-6)) / tl.fps;   // (whole frames, as the server has it)
  s = snap(tl, Math.max(0, s));
  const under = clipAt(track, s);
  if (under) s = s - under.start < under.start + under.duration - s ? under.start : snap(tl, under.start + under.duration);
  const fits1 = Math.abs(placeNear(track, s, d) - s) < 1e-6;
  return { start: s, duration: d, insert: !fits1, op: { op: 'add_clip', item: it.id, track: track.id, start: s, ...(fits1 ? {} : { mode: 'insert' }) } };
}
