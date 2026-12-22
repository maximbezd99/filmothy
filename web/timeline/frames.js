// The preview's frames, kept on the page, so that moving the playhead while stopped (dragging
// it, stepping a frame, clicking along the tracks) shows a frame at once, without asking.
//
// A frame's known by what's in it (frame `key`: the timeline's size and background, and each
// clip shown with its item, its fit and, a video, the moment of it): so an edit lets go only of
// the frames it changes, and a picture or text on for a while is one frame however long it's on.
//
// While nothing else is asked for (stopped, between moves), some are fetched ahead, a few at a
// time: every frame near the playhead at the size it's shown (stepped to, it's there), then
// small ones along the whole timeline (dragged to, the nearest is there at once, the right one
// soon after). The server's spared: two at a time at most, nothing while it plays.

import { duration, frameOf, shownAt, sourceTime } from './model.js';

const NEAR = 15;      // frames each side of the playhead fetched at the size shown
const SMALL = 320;    // width of the frames along the timeline
const ALONG = 200;    // of those, at most (at least half a second apart)
const KEPT = 600;     // frames kept, at most (the least lately used let go)
const BYTES = 32e6;   // and their size in all, at most
const AT_ONCE = 2;    // fetched at once, at most

export class Frames {
  // Player `p`'s.
  constructor(p) {
    Object.assign(this, { p, kept: new Map(), keys: new Map(), queue: [], busy: 0, bytes: 0, ver: 0 });
  }

  // The timeline changed: frames' keys worked out again (as they're asked for).
  changed() {
    this.keys.clear();
    this.ver++;
  }

  // Frame n's key.
  key(n) {
    let k = this.keys.get(n);
    if (k) return k;
    const tl = this.p.tl, find = this.p.find;
    const parts = shownAt(tl, n).map(([, c]) => {
      const it = find(c);
      return [c.item, c.file, c.fit || '', it?.kind, it?.url, it?.text, it?.kind === 'video' ? Math.round(sourceTime(tl, c, n) * 1e4) : 0];
    });
    const { tracks, rev, name, duration: _, ...all } = tl;   // (the timeline's own: its size, background, rate)
    k = hash(JSON.stringify([all, parts]));
    if (this.keys.size > 20000) this.keys.clear();
    this.keys.set(n, k);
    return k;
  }

  // The best kept for frame n (`w` wide wanted): { url, key, w, exact } (exact: frame n's, as
  // wide), else the nearest kept within a second; or null.
  best(n, w) {
    const k = this.key(n), mine = this.kept.get(k);
    if (mine) { this.use(k, mine); return { ...mine, exact: mine.w >= w, near: false }; }
    const fps = this.p.tl.fps;
    for (let d = 1; d <= fps; d++) {
      for (const m of [n - d, n + d]) {
        if (m < 0) continue;
        const f = this.kept.get(this.key(m));
        if (f) return { ...f, exact: false, near: true };
      }
    }
    return null;
  }

  use(k, f) {
    this.kept.delete(k);
    this.kept.set(k, f);
  }

  // Keep a frame fetched (its JPEG `blob`, `w` wide) as frame key `k`'s.
  put(k, w, blob) {
    const was = this.kept.get(k);
    if (was && was.w >= w) return was;
    const f = { key: k, w, size: blob.size, url: URL.createObjectURL(blob) };
    if (was) this.drop(k, was);
    this.kept.set(k, f);
    this.bytes += f.size;
    while (this.kept.size > 1 && (this.kept.size > KEPT || this.bytes > BYTES)) { const [k0, f0] = this.kept.entries().next().value; this.drop(k0, f0); }
    return f;
  }

  drop(k, f) {
    this.kept.delete(k);
    this.bytes -= f.size;
    // (not while it's on screen: let go of once it isn't)
    if (this.p.pics.some((img) => img.src === f.url)) setTimeout(() => URL.revokeObjectURL(f.url), 5000);
    else URL.revokeObjectURL(f.url);
  }

  // Fetch frame n, `w` wide (at the time inside it the server's asked for). -> it, kept.
  async fetch(n, w, signal, low = false) {
    const tl = this.p.tl, k = this.key(n), t = (n + 0.25) / tl.fps;
    const url = `/api/timelines/${encodeURIComponent(this.p.id)}/frame?t=${t.toFixed(4)}&width=${w}&v=${k}`;
    const r = await fetch(url, { signal, priority: low ? 'low' : 'high' });
    if (!r.ok) throw new Error(`the server said ${r.status}`);
    const blob = await r.blob();
    return this.put(k, w, blob);
  }

  // The playhead's at frame n, shown `w` wide: what to fetch ahead, nearest first.
  around(n, w) {
    const tl = this.p.tl;
    if (!tl) return;
    const last = Math.max(0, frameOf(tl, duration(tl)) - 1), seen = new Set(), q = [];
    const add = (m, ww) => {
      if (m < 0 || m > last) return;
      const k = this.key(m);
      if (seen.has(k) || (this.kept.get(k)?.w ?? 0) >= ww) return;
      seen.add(k);
      q.push([m, ww]);
    };
    for (let d = 0; d <= NEAR; d++) { add(n + d, w); add(n - d, w); }
    const step = Math.max(Math.ceil(tl.fps / 2), Math.ceil((last + 1) / ALONG)), along = [];
    for (let m = 0; m <= last; m += step) along.push(m);
    along.sort((a, b) => Math.abs(a - n) - Math.abs(b - n));
    for (const m of along) add(m, Math.min(SMALL, w));
    this.queue = q;
    this.pump();
  }

  // Fetch what's queued, a few at a time, while nothing else is (stopped, no frame coming).
  pump() {
    while (this.busy < AT_ONCE && this.queue.length && this.p.free()) {
      const [m, w] = this.queue.shift(), ver = this.ver, k = this.key(m);
      if ((this.kept.get(k)?.w ?? 0) >= w) continue;
      this.busy++;
      this.fetch(m, w, undefined, true).catch(() => {}).finally(() => {
        this.busy--;
        if (ver === this.ver) this.pump();
      });
    }
  }

  stop() { this.queue = []; }

  // Let go of every frame kept.
  forget() {
    this.stop();
    for (const [k, f] of this.kept) this.drop(k, f);
  }

  destroy() { this.forget(); }
}

// A 53-bit hash of `s` (cyrb53): frames told apart by it, so not one that two would share.
function hash(s) {
  let a = 0xdeadbeef, b = 0x41c6ce57;
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i);
    a = Math.imul(a ^ c, 2654435761);
    b = Math.imul(b ^ c, 1597334677);
  }
  a = Math.imul(a ^ (a >>> 16), 2246822507) ^ Math.imul(b ^ (b >>> 13), 3266489909);
  b = Math.imul(b ^ (b >>> 16), 2246822507) ^ Math.imul(a ^ (a >>> 13), 3266489909);
  return (4294967296 * (2097151 & b) + (a >>> 0)).toString(36);
}
