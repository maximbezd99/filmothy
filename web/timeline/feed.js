// The preview's video while it plays (player.js): one Media Source, its pictures and its sound
// each fed by a stream from the server (GET .../live) as they're made.
//
// After an edit while it plays, it stops where it is, the part changed is made again from that
// frame, and it goes on once that's come: the change is seen and heard from the moment it was
// made. A stream made again for its size (larger, from a moment a little ahead; smaller, from
// where what's there runs out) is replaced without stopping: once its first piece has come, what
// was there from that moment is let go of and it goes in its place. (A jump lets go of
// everything at once.) A stream that fails, ends early, or goes quiet while little is left is
// asked for again from where what's there runs out: at once, then backing off.
//
// The picture's made as wide as the way to the server keeps up with. The server makes it only a
// little faster than it plays (after a few seconds' head start), so how fast it comes can't say
// how much more the way would take: falling behind (coming slower than it plays, little left),
// it's made smaller; keeping up a while, a larger one is tried (up to as it's shown), and tried
// again less often each time that one falls behind soon after.

import { frameOf } from './model.js';
import { prefs } from './quality.js';

export const MS = window.ManagedMediaSource || window.MediaSource;
// (seconds of sound an AAC frame holds, 1024 samples at 48 kHz: the server starts each stream of
// it on a grid of them, from 0)
const SOUND_FRAME = 1024 / 48000;
const AHEAD = 20;      // seconds made ahead of the playhead, at most
const BEHIND = 8;      // seconds kept behind it
const HOLD = 0.25;     // s of a part made again for a change that's come before it goes on
const QUIET = 4000;    // ms without a byte, little left, after which a stream's asked for again
const LOW = 3;         // seconds left: little
const WIDTHS = [320, 480, 640, 960, 1280];   // the widths the picture can be made at
const PROBE = 20000;   // ms keeping up before a larger picture is tried (doubled when it fails, to 160 s)

// What's been learned of the way to the server, by every preview on the page: how long a
// stream of each part takes to begin (s), and the widest picture it kept up with.
export const net = { lag: { video: 0.6, audio: 0.2 }, width: Infinity };

// How far ahead of the playhead a change is made from: time for its stream to begin, and some. The
// sound's, just that: come late, what's there plays on and it takes over a moment after it comes
// (a little later than asked, nothing missed); a picture late needs its key frame, so more.
const LEADS = { video: (lag) => Math.max(0.3, lag * 1.5 + 0.2), audio: (lag) => Math.max(0.15, lag + 0.08) };
const lead = (parts) => Math.min(4, Math.max(...parts.map((p) => LEADS[p](net.lag[p]))));

export class Feed {
  // Player `p`'s timeline, from `t0`.
  constructor(p, t0) {
    Object.assign(this, { p, closed: false, began: false, waiting: [], tuned: performance.now(), probe: PROBE, upAt: -Infinity });
    this.t0 = frameOf(p.tl, t0) / p.tl.fps;
    this.width = this.pick();
    this.ms = new MS();
    const v = p.vid, old = v.src;
    v.src = URL.createObjectURL(this.ms);
    if (old.startsWith('blob:')) URL.revokeObjectURL(old);
    this.lanes = { video: new Lane(this, 'video'), audio: new Lane(this, 'audio') };
    this.ms.addEventListener('sourceopen', () => {
      if (this.closed) return;
      this.ms.duration = p.end();
      for (const l of this.each()) l.start(this.t0, { jump: true });
    }, { once: true });
    v.addEventListener('loadedmetadata', () => { if (!this.closed) { v.currentTime = this.t0; this.began = true; } }, { once: true });
    this.watch = setInterval(() => this.check(), 1000);
  }

  each() { return Object.values(this.lanes); }

  // Lane `l`'s source buffer, for `type`: made once both know theirs (a Media Source wants all
  // its parts before it's fed).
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

  // A change to `parts` ('video', 'audio'): each made again from the playhead's frame. Playing, it
  // waits there meanwhile (held), and goes on once they've come: nothing from before the change is
  // seen or heard after it, and the playhead doesn't go on without it.
  restart(parts) {
    const p = this.p, v = p.vid, hold = p.playing && this.began;
    if (hold) {
      v.pause();
      this.heldAt ??= v.currentTime;
      this.holding = new Set([...this.holding || [], ...parts]);
    }
    for (const part of parts) {
      const l = this.lanes[part];
      if (!this.began || !l.sb) { l.start(this.t0, { jump: true }); continue; }
      const t = frameOf(p.tl, hold ? this.heldAt : v.currentTime) / p.tl.fps;
      if (t < p.end() - 0.5 / p.tl.fps) l.start(t, hold ? { jump: true } : { fresh: true });
      else this.holding?.delete(part);
    }
    this.onward();
  }

  // Held for a change: on, once each part made again has come (a little of it, or all there is).
  onward() {
    if (!this.holding) return;
    // (from the frame on screen, if the browser's shown one past where its clock stopped: never a step back)
    const v = this.p.vid, held = this.heldAt ?? v.currentTime, seen = this.p.seenT - held;
    const at = seen > 0 && seen < 0.2 ? this.p.seenT : held, enough = Math.min(HOLD, this.p.end() - at - 0.05);
    for (const part of this.holding) {
      const l = this.lanes[part];
      if (l.next || !l.pull || (!l.pull.done && l.ahead(at) < enough)) return;
    }
    this.holding = null;
    this.heldAt = null;
    // (sought to where it stopped: what the browser's read ahead already, from before the change, let go of)
    v.currentTime = at;
    if (this.p.playing) this.p.onward();
  }

  // To `t` (not in what's there): everything let go of, and made from there.
  jump(t) {
    for (const l of this.each()) l.start(frameOf(this.p.tl, t) / this.p.tl.fps, { jump: true });
  }

  // Stop asking for anything (a jump's coming).
  halt() {
    for (const l of this.each()) l.halt();
    if (this.holding) { this.holding = this.heldAt = null; if (this.p.playing) this.p.onward(); }   // (it's going elsewhere: it waits there)
  }

  // Whether what's there, as it is now, has the moment `t` (so a jump there is at once).
  has(t) {
    const left = Math.min(0.3, this.p.end() - t - 0.05);
    return this.began && !this.closed && this.each().every((l) => l.sb && l.valid <= t + 1e-3 && l.ahead(t) >= left);
  }

  // A stream's failed, and not yet asked for again with success.
  down() { return this.each().some((l) => l.fails > 0); }

  // Both made to the end: say so (so the video ends there).
  done() {
    if (this.each().every((l) => l.pull?.done && !l.next && !l.sb?.updating) && this.ms.readyState === 'open') {
      try { this.ms.endOfStream(); } catch { /* (fed again meanwhile) */ }
    }
  }

  // The video as long as the timeline (once nothing's being put in).
  length() {
    const d = this.p.end();
    if (this.ms.readyState !== 'open' || Math.abs(this.ms.duration - d) < 1e-3 || this.each().some((l) => l.sb?.updating)) return;
    try { this.ms.duration = d; } catch { /* (shorter than what's still there: once that's gone) */ }
  }

  // Each second: a stream gone quiet asked for again; the picture's size suited to the way.
  check() {
    if (this.closed) return;
    const now = performance.now();
    for (const l of this.each()) {
      const q = l.next || l.pull, quiet = QUIET * (q?.got ? 1 : 2.5) * (1 + l.fails);
      if (q && !q.done && !q.held && now - q.last > quiet && l.ahead() < LOW) q.end(new Error('the stream went quiet'));
    }
    if (this.p.playing && !this.holding) this.tune(now);
  }

  // How wide the picture's to be made: as exported (Full), or as it's shown, within what the way
  // to the server's kept up with (Auto).
  pick() { return prefs.full ? this.p.tl.width : this.fit(this.p.width()); }

  // The widths the picture can be made at, up to `most` (as it's shown).
  steps(most) { return [...WIDTHS.filter((w) => w < most), most]; }
  fit(most) {
    const s = this.steps(most);
    return s.filter((w) => w <= net.width).at(-1) || s[0];
  }

  // Falling behind (or run dry): smaller. Keeping up a while: larger tried.
  tune(now) {
    const l = this.lanes.video, v = this.p.vid, s = this.steps(this.p.width());
    if (prefs.full) return;   // (as exported, whatever the way)
    if (!l.sb || l.next || l.pull?.done || !this.began || now - this.tuned < 3000) return;
    const ahead = l.ahead(), dry = v.readyState < 3 && !v.seeking && !v.paused && ahead < 0.5;   // (its pictures run out, not the sound)
    // (the next smaller; the next larger, by enough to be worth a stream made again)
    const smaller = s.filter((x) => x < this.width).at(-1), larger = s.find((x) => x > this.width * 1.15);
    if ((dry || (l.rate !== null && l.rate < 0.95 && ahead < 2.5)) && smaller) {
      // (the larger one tried fell behind soon: tried again later)
      this.probe = now - this.upAt < 30000 ? Math.min(this.probe * 2, 8 * PROBE) : PROBE;
      net.width = smaller;   // (the way's kept up with no more)
      this.resize(smaller, now);
    } else if (l.rate !== null && l.rate >= 1 && ahead > 2 && now - this.tuned > this.probe && larger) {
      this.upAt = now;
      net.width = larger === s.at(-1) ? Infinity : larger;
      this.resize(larger, now);
    } else if (this.width * 0.7 > s.at(-1)) this.resize(this.fit(s.at(-1)), now);   // (shown much smaller now: as it's shown)
  }

  // Shown larger or smaller now (the board zoomed): as large as it's shown, at once (within what the
  // way to the server's kept up with). Not for a little: a stream made again costs a moment's work.
  refit() {
    const l = this.lanes.video;
    if (prefs.full || this.closed || !this.p.playing || !this.began || !l.sb || l.next || l.fails || !l.pull || l.pull.done) return;
    const w = this.fit(this.p.width());
    if (w > this.width * 1.15 || w < this.width * 0.7) this.resize(w, performance.now());
  }

  // The picture made `w` wide: larger, from a moment just ahead (sharper soon); smaller, from where
  // what's there runs out (the larger pictures there show as well, and they've come already).
  resize(w, now) {
    const l = this.lanes.video, v = this.p.vid;
    if (w === this.width) return;
    const ahead = w > this.width ? Math.min(lead(['video']), l.ahead()) : l.ahead();
    Object.assign(this, { tuned: now, width: w });
    l.rate = null;
    if (l.fails || !l.pull) return;   // (it's asked for again soon: at this width)
    const t = frameOf(this.p.tl, Math.max(0, v.currentTime + ahead - 0.01)) / this.p.tl.fps;
    if (t < this.p.end() - 0.5 / this.p.tl.fps) l.start(t, {});
  }

  close() {
    this.closed = true;
    clearInterval(this.watch);
    for (const l of this.each()) l.halt();
  }
}

// One part (pictures or sound): its source buffer, the stream feeding it, and the one to
// take its place.
class Lane {
  constructor(feed, part) {
    Object.assign(this, { feed, part, sb: null, type: null, pull: null, next: null, q: Promise.resolve(), fails: 0, valid: Infinity, rate: null, retry: null, gap: false });
  }

  // A stream from `t`, to take the place of what's there from then. `jump`: of everything, now.
  // `fresh`: what's there is out of date (it changed).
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

  // Seconds there from `t` (the playhead) on.
  ahead(t = this.feed.p.vid.currentTime) {
    const b = this.sb?.buffered;
    if (b) for (let i = 0; i < b.length; i++) if (b.start(i) <= t + 0.1 && b.end(i) > t) return b.end(i) - t;
    return 0;
  }

  // Run `f` (what changes the buffer) after what's been asked of it before.
  op(f) {
    const run = this.q.then(f);
    this.q = run.catch(() => {});
    return run;
  }

  // Stream `q`'s begun (its first piece `head`, made from `start` on): in place of what's there.
  take(q, start, head) {
    return this.op(async () => {
      if (q !== this.next || q.over) return;
      const f = this.feed, v = f.p.vid, sb = this.sb, dry = !q.jump && this.ahead() < 0.1;
      this.pull?.stop();
      Object.assign(this, { pull: q, next: null, fails: 0, rate: null });
      q.taken = true;
      if (q.size) f.size = q.size;   // (the pictures' size now: said in the bar)
      // (playing, from a moment not yet reached: what's there up to it plays out; but no later than
      // it runs out, or there'd be a gap)
      let cut = q.jump || v.paused ? q.t : Math.max(q.t, v.currentTime + Math.min(0.15, this.ahead()));
      // (sound, going on from what's there: where one of its frames ends and the next begins, the
      // same in every stream of it (the server's grid), so no part of one's left over another)
      if (this.part === 'audio' && cut > q.t) cut = Math.ceil(cut / SOUND_FRAME - 1e-6) * SOUND_FRAME;
      if (!q.jump && q.t < v.currentTime + 0.05) net.lag[this.part] *= 1.5;   // (late: ask sooner next time)
      if (f.ms.readyState === 'open') sb.abort();
      if (sb.buffered.length && sb.buffered.end(sb.buffered.length - 1) > cut) await updated(sb, () => sb.remove(cut, Infinity));
      sb.timestampOffset = start;
      // (sound: from the cut exactly, without the encoder's lead-in; a picture needs its key frame)
      if (this.part === 'audio') sb.appendWindowStart = cut;
      if (q.jump || q.fresh) this.valid = cut;
      await this.append(head);
      this.gap = dry;
      this.over();
      f.onward();
      net.lag[this.part] = net.lag[this.part] * 0.6 + ((performance.now() - q.asked) / 1000) * 0.4;
      f.length();
    });
  }

  // Run dry, the browser waits where what was there ended, though the playhead's gone on with the
  // other part: once there's some at the playhead, it's sent there, past the gap.
  over() {
    const f = this.feed, v = f.p.vid;
    if (this.gap && f.began && this.ahead() > 0.2) { this.gap = false; v.currentTime = v.currentTime; }
  }

  // More of stream `q`, while it's the one feeding this; what's long been played let go of.
  feedIn(q, data) {
    return this.op(async () => {
      if (q !== this.pull || q.over) return;
      await this.append(data);
      this.over();
      this.feed.onward();
      const sb = this.sb, b = sb.buffered, behind = this.feed.p.vid.currentTime - BEHIND;
      if (b.length && b.start(0) < behind - 4) await updated(sb, () => sb.remove(0, behind));
    });
  }

  async append(data) {
    const sb = this.sb;
    for (let tries = 0; ; tries++) {
      try { return await updated(sb, () => sb.appendBuffer(data)); }
      catch (e) {
        // (full: let what's been played go, and try again)
        if (e.name !== 'QuotaExceededError' || tries > 20 || this.feed.closed) throw e;
        const behind = this.feed.p.vid.currentTime - 1;
        if (sb.buffered.length && sb.buffered.start(0) < behind) await updated(sb, () => sb.remove(0, behind));
        await sleep(500);
      }
    }
  }

  // Stream `q` ended: `e` why, if it didn't go to the end.
  ended(q, e) {
    const f = this.feed;
    if (f.closed || (q !== this.next && q !== this.pull)) return;
    if (!e) { f.done(); return; }
    if (q === this.pull && this.next) { this.pull = null; return; }   // (the next one's taking over)
    if (e.lasting) { f.p.failed(f, e); return; }
    if (q === this.pull) this.pull = null; else this.next = null;
    this.fails++;
    this.retry = setTimeout(() => this.again(q), Math.min(4000, 250 * 2 ** (this.fails - 1)));
  }

  // Asked for again after `q` failed: from where what's there runs out; or, if it was to take
  // the place of what's there and hadn't yet, as it was to (from a little ahead, after a change).
  again(q) {
    const f = this.feed, p = f.p, v = p.vid;
    if (f.closed || this.next || this.pull) return;
    const jump = !q.taken && q.jump, fresh = !q.taken && q.fresh;
    const t = jump ? q.t : v.currentTime + (fresh ? Math.min(lead([this.part]), this.ahead()) : this.ahead());
    const from = jump ? t : frameOf(p.tl, Math.max(0, t - 0.01)) / p.tl.fps;
    if (from < p.end() - 0.5 / p.tl.fps) this.start(from, { jump, fresh });
    else this.fails = 0;
  }
}

// One stream of a part, from `t`.
class Pull {
  constructor(lane, t, jump, fresh) {
    Object.assign(this, { lane, t, jump, fresh, over: false, done: false, held: false, got: false, cut: new AbortController(), asked: performance.now() });
    this.last = this.asked;
    this.run().then(() => this.end(null), (e) => this.end(e));
  }

  // Let go of (another took its place).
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
    const l = this.lane, f = l.feed, p = f.p;
    const ask = new URLSearchParams({ part: l.part, t: this.t.toFixed(4), client: p.client });
    if (l.part === 'video') ask.set('width', f.width);
    if (prefs.full) ask.set('quality', 'full');
    const r = await fetch(`/api/timelines/${encodeURIComponent(p.id)}/live?${ask}`, { signal: this.cut.signal, cache: 'no-store' });
    if (!r.ok) {
      const e = new Error((await r.json().catch(() => null))?.error || `the server said ${r.status}`);
      e.lasting = r.status >= 400 && r.status < 500 && r.status !== 408 && r.status !== 429;   // (asking again won't help)
      throw e;
    }
    const type = r.headers.get('content-type'), size = (r.headers.get('x-size') || '').split('x').map(Number);
    if (size.length === 2 && size.every((x) => x > 0)) this.size = size;
    if (!MS.isTypeSupported(type)) throw Object.assign(new Error(`this browser can't play ${type}`), { lasting: true });
    await f.buffer(l, type);
    if (this.over) return;
    const rd = r.body.getReader();
    // (its first whole piece, before it takes the place of what's there)
    let head = new Uint8Array(0);
    while (!whole(head)) {
      const { done, value } = await rd.read();
      if (this.over) return;
      if (done) throw new Error('the stream ended before it began');
      head = join(head, value);
      this.last = performance.now();
      this.got = true;
    }
    await l.take(this, parseFloat(r.headers.get('x-start')) || this.t, head);
    let mark = null, media = 0, wall = 0;
    for (;;) {
      if (this.over) return;
      // (no further ahead than AHEAD: the server waits meanwhile)
      while (!this.over && (l.ahead() > AHEAD || f.ms.streaming === false)) { this.held = true; mark = null; await sleep(250); }
      if (this.held) { this.held = false; this.last = performance.now(); }
      const { done, value } = await rd.read();
      if (this.over) return;
      if (done) break;
      this.last = performance.now();
      await l.feedIn(this, value);
      // (how fast it's made, while it's not held back: seconds of it a second)
      const end = l.ahead() + p.vid.currentTime, now = performance.now();
      if (mark) { media += Math.max(0, end - mark[0]); wall += now - mark[1]; }
      mark = [end, now];
      if (wall > 2000) { l.rate = l.rate === null ? media / (wall / 1000) : l.rate * 0.5 + (media / (wall / 1000)) * 0.5; media = wall = 0; }
    }
    // (all of it, or cut short)
    if (l.ahead() + p.vid.currentTime < p.end() - 0.25 && l.ahead(this.t) < p.end() - this.t - 0.25) throw new Error('the stream ended early');
    this.done = true;
  }
}

// Whether `b` holds a whole piece of fragmented MP4 (a moof and its mdat).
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

// Run `f` (an append or a remove), done when the buffer's done with it.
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
