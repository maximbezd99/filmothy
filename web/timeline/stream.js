// The preview's video while it plays: a Media Source with a lane for pictures and one for sound,
// each fed by its own stream from the server. A new stream takes over from the old one when its first
// piece has come; one that fails, ends early or goes quiet is asked for again, backing off.

import { liveUrl } from './api.js';
import { frameOf } from './model.js';

const MS = window.ManagedMediaSource || window.MediaSource;
// Seconds in one AAC frame. The server starts every sound stream on a grid of them, from 0.
const SOUND_FRAME = 1024 / 48000;
const AHEAD = 20;      // s ahead of the playhead at which reading waits
const BEHIND = 8;      // s kept behind it, at least
const QUIET = 4000;    // ms without a byte that count as quiet; longer before the first
const LOW = 3;         // s left, above which a quiet stream is left alone

// Seconds each part's stream takes to begin, learned by every preview on the page.
const lag = { video: 0.6, audio: 0.2 };

// Seconds ahead of the playhead to make a change from. A late picture has to wait for its key frame,
// so it gets more slack than sound.
const LEADS = { video: (s) => Math.max(0.3, s * 1.5 + 0.2), audio: (s) => Math.max(0.15, s + 0.08) };
export const lead = (parts) => Math.min(4, Math.max(...parts.map((p) => LEADS[p](lag[p]))));

let lastId = 0;

export class Stream {
  // `onFailed` is only for what asking again won't fix.
  constructor(host, t0, { width, full, onData, onFailed }) {
    Object.assign(this, { host, width, full, onData, onFailed, n: ++lastId, closed: false, began: false, size: null, lastError: null, waiting: [] });
    this.ms = new MS();
    const v = host.video, old = v.src;
    v.src = URL.createObjectURL(this.ms);
    if (old.startsWith('blob:')) URL.revokeObjectURL(old);
    this.lanes = { video: new Lane(this, 'video'), audio: new Lane(this, 'audio') };
    this.ms.addEventListener('sourceopen', () => {
      if (this.closed) return;
      this.ms.duration = host.end();
      for (const l of this.each()) l.start(t0, { jump: true });
    }, { once: true });
    v.addEventListener('loadedmetadata', () => { if (!this.closed) { v.currentTime = t0; this.began = true; } }, { once: true });
  }

  each() { return Object.values(this.lanes); }

  // Waits until both types are known: a Media Source takes its buffers only before it's fed.
  buffer(l, type) {
    l.type = type;
    if (l.sb) return Promise.resolve(l.sb);
    return new Promise((ok, no) => {
      this.waiting.push([l, ok, no]);
      if (this.each().some((x) => !x.type)) return;
      const all = this.waiting;
      this.waiting = [];
      try {
        for (const x of this.each()) x.sb = this.ms.addSourceBuffer(x.type);
      } catch (e) { for (const [, , no] of all) no(e); return; }
      for (const [x, ok] of all) ok(x.sb);
    });
  }

  has(t) {
    const left = Math.min(0.3, this.host.end() - t - 0.05);
    return this.began && !this.closed && this.each().every((l) => l.sb && l.valid <= t + 1e-3 && l.ahead(t) >= left);
  }

  down() { return this.each().some((l) => l.fails > 0); }

  done() {
    if (this.each().every((l) => l.pull?.done && !l.next && !l.sb?.updating) && this.ms.readyState === 'open') {
      try { this.ms.endOfStream(); } catch { /* fed again meanwhile */ }
    }
  }

  length() {
    const d = this.host.end();
    if (this.ms.readyState !== 'open' || Math.abs(this.ms.duration - d) < 1e-3 || this.each().some((l) => l.sb?.updating)) return;
    try { this.ms.duration = d; } catch { /* shorter than what's still buffered: set once that's gone */ }
  }

  wake(now) {
    for (const l of this.each()) {
      const q = l.next || l.pull, quiet = QUIET * (q?.got ? 1 : 2.5) * (1 + l.fails);
      if (q && !q.done && !q.throttled && now - q.last > quiet && l.ahead() < LOW) q.end(new Error('went quiet'));
    }
  }

  drop(from, to) {
    return Promise.all(this.each().map((l) => l.sb && l.op(() => updated(l.sb, () => l.sb.remove(from, to)))));
  }

  close() {
    this.closed = true;
    for (const l of this.each()) l.halt();
  }

  status() {
    const lanes = Object.fromEntries(this.each().map((l) => [l.part, l.status()]));
    return { n: this.n, began: this.began, width: this.width, size: this.size, full: this.full, lag: { ...lag }, lanes, lastError: this.lastError };
  }
}

class Lane {
  constructor(stream, part) {
    Object.assign(this, {
      stream, part, sb: null, type: null, pull: null, next: null, q: Promise.resolve(),
      fails: 0, valid: Infinity, rate: null, retry: null, retryAt: 0, gap: false
    });
  }

  get video() { return this.stream.host.video; }

  // `jump`: replaces everything now, not just from `t`. `fresh`: what's buffered is out of date.
  start(t, { jump = false, fresh = false }) {
    clearTimeout(this.retry);
    const was = this.next;
    jump ||= !!was?.jump;
    fresh ||= !!was?.fresh;
    was?.stop();
    if (jump) { this.pull?.stop(); this.pull = null; }
    if (jump || fresh) this.valid = Infinity;
    this.next = new Pull(this, t, jump, fresh);
  }

  halt() {
    clearTimeout(this.retry);
    this.next?.stop();
    this.pull?.stop();
    this.next = this.pull = null;
    this.valid = Infinity;
  }

  ahead(t = this.video.currentTime) {
    const b = this.sb?.buffered;
    if (b) for (let i = 0; i < b.length; i++) if (b.start(i) <= t + 0.1 && b.end(i) > t) return b.end(i) - t;
    return 0;
  }

  // One change at a time: a source buffer refuses another while it's updating.
  op(f) {
    const run = this.q.then(f);
    this.q = run.catch(() => {});
    return run;
  }

  take(q, start, head) {
    return this.op(async () => {
      if (q !== this.next || q.over) return;
      const s = this.stream, v = this.video, sb = this.sb, dry = !q.jump && this.ahead() < 0.1;
      this.pull?.stop();
      Object.assign(this, { pull: q, next: null, fails: 0, rate: null });
      q.taken = true;
      if (q.size) s.size = q.size;
      // What's buffered plays on up to the cut, which can't come after it runs out, or there'd be a gap.
      let cut = q.jump || v.paused ? q.t : Math.max(q.t, v.currentTime + Math.min(0.15, this.ahead()));
      // Cut on the AAC grid: frames of the two streams would overlap otherwise, and shift the sound.
      if (this.part === 'audio' && cut > q.t) cut = Math.ceil(cut / SOUND_FRAME - 1e-6) * SOUND_FRAME;
      if (!q.jump && q.t < v.currentTime + 0.05) lag[this.part] *= 1.5;   // too late: ask sooner next time
      if (s.ms.readyState === 'open') sb.abort();
      if (sb.buffered.length && sb.buffered.end(sb.buffered.length - 1) > cut) await updated(sb, () => sb.remove(cut, Infinity));
      sb.timestampOffset = start;
      // Drops the AAC encoder's lead-in. Pictures aren't trimmed: they need their key frame.
      if (this.part === 'audio') sb.appendWindowStart = cut;
      if (q.jump || q.fresh) this.valid = cut;
      await this.append(head);
      this.gap = dry;
      this.over();
      s.onData();
      lag[this.part] = lag[this.part] * 0.6 + ((performance.now() - q.asked) / 1000) * 0.4;
      s.length();
    });
  }

  // After running dry, the browser stays stuck where the gap began until it's sought past it.
  over() {
    const v = this.video;
    if (this.gap && this.stream.began && this.ahead() > 0.2) { this.gap = false; v.currentTime = v.currentTime; }
  }

  feedIn(q, data) {
    return this.op(async () => {
      if (q !== this.pull || q.over) return;
      await this.append(data);
      this.over();
      this.stream.onData();
      const sb = this.sb, b = sb.buffered, behind = this.video.currentTime - BEHIND;
      if (b.length && b.start(0) < behind - 4) await updated(sb, () => sb.remove(0, behind));
    });
  }

  async append(data) {
    const sb = this.sb;
    for (let tries = 0; ; tries++) {
      try { return await updated(sb, () => sb.appendBuffer(data)); }
      catch (e) {
        if (e.name !== 'QuotaExceededError' || tries > 20 || this.stream.closed) throw e;
        const behind = this.video.currentTime - 1;
        if (sb.buffered.length && sb.buffered.start(0) < behind) await updated(sb, () => sb.remove(0, behind));
        await sleep(500);
      }
    }
  }

  ended(q, e) {
    const s = this.stream;
    if (s.closed || (q !== this.next && q !== this.pull)) return;
    if (!e) { s.done(); return; }
    if (q === this.pull && this.next) { this.pull = null; return; }
    s.lastError = `${this.part}: ${e.message}`;
    if (e.lasting) {
      console.debug(`preview: the ${this.part} stream can't be had (${e.message})`);
      s.onFailed(e);
      return;
    }
    if (q === this.pull) this.pull = null; else this.next = null;
    this.fails++;
    const wait = Math.min(4000, 250 * 2 ** (this.fails - 1));
    console.debug(`preview: the ${this.part} stream ${e.message}; asked again in ${wait} ms (${this.fails} failed)`);
    this.retryAt = performance.now() + wait;
    this.retry = setTimeout(() => this.again(q), wait);
  }

  again(q) {
    const h = this.stream.host, tl = h.tl();
    if (this.stream.closed || this.next || this.pull) return;
    const jump = !q.taken && q.jump, fresh = !q.taken && q.fresh;
    const t = jump ? q.t : this.video.currentTime + (fresh ? Math.min(lead([this.part]), this.ahead()) : this.ahead());
    const from = jump ? t : frameOf(tl, Math.max(0, t - 0.01)) / tl.fps;
    if (from < h.end() - 0.5 / tl.fps) this.start(from, { jump, fresh });
    else this.fails = 0;
  }

  status() {
    const ahead = this.ahead(), q = this.pull;
    return {
      ahead: +ahead.toFixed(3), until: +(this.video.currentTime + ahead).toFixed(3),
      feeding: q?.n ?? null, replacing: !!this.next, throttled: !!q?.throttled, done: !!q?.done,
      rate: this.rate === null ? null : +this.rate.toFixed(2), fails: this.fails,
      retryIn: this.fails ? Math.max(0, Math.round((this.retryAt - performance.now()) / 100) / 10) : null,
    };
  }
}

class Pull {
  constructor(lane, t, jump, fresh) {
    Object.assign(this, {
      lane, t, jump, fresh, n: ++lastId,
      over: false, done: false, throttled: false, got: false,
      cut: new AbortController(), asked: performance.now()
    });
    this.last = this.asked;
    this.run().then(() => this.end(null), (e) => this.end(e));
  }

  stop() {
    if (this.over) return;
    this.over = true;
    this.cut.abort();
  }

  end(e) {
    if (this.over) return;
    this.over = true;
    this.cut.abort();
    this.lane.ended(this, e);
  }

  async run() {
    const l = this.lane, s = l.stream, h = s.host;
    const r = await this.ask();
    const type = r.headers.get('content-type'), size = (r.headers.get('x-size') || '').split('x').map(Number);
    if (size.length === 2 && size.every((x) => x > 0)) this.size = size;
    if (!MS.isTypeSupported(type)) throw Object.assign(new Error(`this browser can't play ${type}`), { lasting: true });
    await s.buffer(l, type);
    if (this.over) return;
    const rd = r.body.getReader();
    const head = await this.head(rd);
    if (!head) return;
    await l.take(this, parseFloat(r.headers.get('x-start')) || this.t, head);
    await this.rest(rd);
    if (this.over) return;
    if (l.ahead() + l.video.currentTime < h.end() - 0.25 && l.ahead(this.t) < h.end() - this.t - 0.25) throw new Error('ended early');
    this.done = true;
  }

  async ask() {
    const l = this.lane, s = l.stream;
    const ask = { part: l.part, t: this.t.toFixed(4), client: s.host.client };
    if (l.part === 'video') ask.width = s.width;
    if (s.full) ask.quality = 'full';
    const r = await fetch(liveUrl(s.host.id(), ask), { signal: this.cut.signal, cache: 'no-store' });
    if (r.ok) return r;
    const e = new Error((await r.json().catch(() => null))?.error || `the server said ${r.status}`);
    e.lasting = r.status >= 400 && r.status < 500 && r.status !== 408 && r.status !== 429;
    throw e;
  }

  async head(rd) {
    let head = new Uint8Array(0);
    while (!whole(head)) {
      const { done, value } = await rd.read();
      if (this.over) return null;
      if (done) throw new Error('ended before it began');
      head = join(head, value);
      this.last = performance.now();
      this.got = true;
    }
    return head;
  }

  // `rate` is media seconds received per second, measured while not throttled.
  async rest(rd) {
    const l = this.lane, s = l.stream;
    let mark = null, media = 0, wall = 0;
    for (;;) {
      if (this.over) return;
      // Not reading makes the server wait too.
      while (!this.over && (l.ahead() > AHEAD || s.ms.streaming === false)) { this.throttled = true; mark = null; await sleep(250); }
      if (this.throttled) { this.throttled = false; this.last = performance.now(); }
      const { done, value } = await rd.read();
      if (this.over || done) return;
      this.last = performance.now();
      await l.feedIn(this, value);
      const end = l.ahead() + l.video.currentTime, now = performance.now();
      if (mark) { media += Math.max(0, end - mark[0]); wall += now - mark[1]; }
      mark = [end, now];
      if (wall > 2000) { l.rate = l.rate === null ? media / (wall / 1000) : l.rate * 0.5 + (media / (wall / 1000)) * 0.5; media = wall = 0; }
    }
  }
}

// Whether `b` holds a whole fragment: a moof and its mdat.
function whole(b) {
  const d = new DataView(b.buffer, b.byteOffset, b.byteLength);
  let moof = false;
  for (let o = 0; o + 8 <= b.length;) {
    let size = d.getUint32(o);
    const type = String.fromCharCode(b[o + 4], b[o + 5], b[o + 6], b[o + 7]);
    if (size === 1) { if (o + 16 > b.length) return false; size = Number(d.getBigUint64(o + 8)); }
    if (size < 8 || o + size > b.length) return false;
    if (type === 'moof') moof = true;
    if (type === 'mdat' && moof) return true;
    o += size;
  }
  return false;
}

function join(a, b) {
  const c = new Uint8Array(a.length + b.length);
  c.set(a);
  c.set(b, a.length);
  return c;
}

function updated(sb, f) {
  return new Promise((ok, no) => {
    const off = () => { sb.removeEventListener('updateend', end); sb.removeEventListener('error', err); };
    const end = () => { off(); ok(); };
    const err = () => { off(); no(new Error("the browser couldn't read what the server sent")); };
    sb.addEventListener('updateend', end);
    sb.addEventListener('error', err);
    try { f(); } catch (e) { off(); no(e); }
  });
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
