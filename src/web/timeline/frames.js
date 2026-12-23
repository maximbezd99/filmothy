// The picture while the preview isn't playing: the server's frame at the playhead. Frames are kept by
// what's in them, so an edit drops only those it changes, and some are fetched ahead.

import { frameUrl } from './api.js';
import { duration, frameOf, shownAt, sourceTime } from './model.js';
import { frameWidth } from './quality.js';

const NEAR = 15;      // frames each side of the playhead fetched ahead, at the size shown
const SMALL = 320;    // px wide: frames fetched along the whole timeline
const ALONG = 200;    // of those, at most
const KEPT = 600;     // frames kept, at most
const BYTES = 32e6;   // and their size in all
const AT_ONCE = 2;    // fetched ahead at a time

export class Still {
  constructor(stage, host) {
    this.host = host;
    this.pics = [0, 1].map(() => Object.assign(document.createElement('img'), { className: 'tl-frame', alt: '', decoding: 'async', draggable: false }));
    this.frozenPicture = Object.assign(document.createElement('canvas'), { className: 'tl-frame tl-frozen' });
    this.frozen = false;
    // `shown.for` is the key of the frame it stands in for while that one is coming.
    Object.assign(this, { want: null, loading: null, putting: null, shown: null });
    this.frames = new Frames(host, this);
    stage.append(...this.pics, this.frozenPicture);
  }

  changed() { this.frames.changed(); }

  current() {
    const { shown, want } = this;
    return !!shown && !!want && (shown.key === want.key || shown.for === want.key);
  }

  onScreen(url) { return this.pics.some((img) => img.src === url); }

  idle() { return !this.loading && this.host.resting(); }

  freeze(v) {
    const c = this.frozenPicture;
    if (v.readyState < 2 || !v.videoWidth) return;
    if (c.width !== v.videoWidth || c.height !== v.videoHeight) Object.assign(c, { width: v.videoWidth, height: v.videoHeight });
    c.getContext('2d').drawImage(v, 0, 0);
    this.frozen = true;
  }

  show(t) {
    const tl = this.host.tl();
    if (!tl) return;
    const n = frameOf(tl, t), w = frameWidth(tl, this.host.shownWidth());
    this.want = { n, key: this.frames.key(n), w };
    const kept = this.frames.best(n);
    if (kept && kept.url !== this.shown?.url) this.put({ ...kept, for: this.want.key });
    else if (kept) this.shown.for = this.want.key;
    this.fetch();
  }

  sharpen(t) {
    if (this.want && frameWidth(this.host.tl(), this.host.shownWidth()) > this.want.w) this.show(t);
  }

  fetch() {
    const want = this.want;
    if (!want || this.loading) return;
    if (this.shown?.key === want.key && this.shown.w >= want.w) { this.frames.around(want.n, want.w); return; }
    this.loading = want;
    this.frames.fetch(want.n, want.w).then((kept) => {
      this.loading = null;
      if (this.want?.key === want.key && this.shown?.url !== kept.url) this.put({ ...kept, for: want.key });
      else this.fetch();
    }, () => {
      this.loading = null;
      if (this.want !== want) this.fetch();
    });
  }

  put(kept) {
    const [front, back] = this.pics[0].classList.contains('on') ? this.pics : [this.pics[1], this.pics[0]];
    this.putting = kept;
    back.onload = () => {
      if (this.putting !== kept) return;
      this.shown = kept;
      back.classList.add('on');
      front.classList.remove('on');
      this.host.paint();
      this.fetch();
    };
    back.onerror = () => { if (this.putting === kept) this.fetch(); };
    back.src = kept.url;
  }

  stopFetching() { this.frames.stop(); }

  forget() { this.frames.forget(); }

  status() {
    const f = this.frames;
    return {
      wanted: this.want?.key ?? null, shown: this.shown?.key ?? null, width: this.shown?.w ?? null,
      kept: f.kept.size, queued: f.queue.length, fetching: f.busy
    };
  }
}

class Frames {
  constructor(host, still) {
    Object.assign(this, { host, still, kept: new Map(), keys: new Map(), queue: [], busy: 0, bytes: 0, ver: 0 });
  }

  changed() {
    this.keys.clear();
    this.ver++;
  }

  key(n) {
    let k = this.keys.get(n);
    if (k) return k;
    const tl = this.host.tl(), find = this.host.find;
    const parts = shownAt(tl, n).map(([, c]) => {
      const it = find(c);
      return [c.item, c.file, c.fit || '', it?.kind, it?.url, it?.text, it?.kind === 'video' ? Math.round(sourceTime(tl, c, n) * 1e4) : 0];
    });
    const { tracks, rev, name, duration: _, ...all } = tl;
    k = hash(JSON.stringify([all, parts]));
    if (this.keys.size > 20000) this.keys.clear();
    this.keys.set(n, k);
    return k;
  }

  best(n) {
    const k = this.key(n), mine = this.kept.get(k);
    if (mine) { this.use(k, mine); return mine; }
    const fps = this.host.tl().fps;
    for (let d = 1; d <= fps; d++) {
      for (const m of [n - d, n + d]) {
        if (m < 0) continue;
        const f = this.kept.get(this.key(m));
        if (f) return f;
      }
    }
    return null;
  }

  use(k, f) {
    this.kept.delete(k);
    this.kept.set(k, f);
  }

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
    if (this.still.onScreen(f.url)) setTimeout(() => URL.revokeObjectURL(f.url), 5000);
    else URL.revokeObjectURL(f.url);
  }

  // Asks a quarter into frame n, so that rounding can't give its neighbour.
  async fetch(n, w, low = false) {
    const k = this.key(n), t = (n + 0.25) / this.host.tl().fps;
    const r = await fetch(frameUrl(this.host.id(), t, w, k), { priority: low ? 'low' : 'high' });
    if (!r.ok) throw new Error(`the server said ${r.status}`);
    return this.put(k, w, await r.blob());
  }

  around(n, w) {
    const tl = this.host.tl();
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

  pump() {
    while (this.busy < AT_ONCE && this.queue.length && this.still.idle()) {
      const [m, w] = this.queue.shift(), ver = this.ver, k = this.key(m);
      if ((this.kept.get(k)?.w ?? 0) >= w) continue;
      this.busy++;
      this.fetch(m, w, true).catch(() => {}).finally(() => {
        this.busy--;
        if (ver === this.ver) this.pump();
      });
    }
  }

  stop() { this.queue = []; }

  forget() {
    this.stop();
    for (const [k, f] of this.kept) this.drop(k, f);
  }
}

// cyrb53: 53 bits, so that no two frames are likely to share a key.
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
