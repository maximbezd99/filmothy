// Keeps the preview's stream right while it plays. After an edit the playhead stops, only the part
// that changed is made again from that frame, and it goes on once that has come, so nothing from
// before the edit is seen or heard after it. A new picture size is swapped in without stopping.

import { frameOf, insideFrame } from './model.js';
import { isFull, Sizing } from './quality.js';
import { lead, Stream } from './stream.js';

const AWAIT = 0.25;   // s of a part made again that must have come before it goes on

export class Feed {
  constructor(host, t0) {
    const tl = host.tl();
    Object.assign(this, { host, t0: frameOf(tl, t0) / tl.fps, sizing: new Sizing(), awaiting: null, awaitAt: null });
    this.stream = new Stream(host, this.t0, {
      width: this.sizing.pick(tl, host.shownWidth()), full: isFull(),
      onData: () => this.onward(), onFailed: (e) => host.failed(this, e),
    });
    this.watch = setInterval(() => this.check(), 1000);
  }

  get began() { return this.stream.began; }

  restart(parts) {
    const h = this.host, v = h.video, tl = h.tl(), s = this.stream, wait = h.playing() && s.began;
    if (wait) {
      v.pause();
      this.awaitAt ??= v.currentTime;
      this.awaiting = new Set([...this.awaiting || [], ...parts]);
    }
    for (const part of parts) {
      const l = s.lanes[part];
      if (!s.began || !l.sb) { l.start(this.t0, { jump: true }); continue; }
      const t = frameOf(tl, wait ? this.awaitAt : v.currentTime) / tl.fps;
      if (t < h.end() - 0.5 / tl.fps) l.start(t, wait ? { jump: true } : { fresh: true });
      else this.awaiting?.delete(part);
    }
    this.onward();
  }

  onward() {
    if (!this.awaiting) return;
    const h = this.host, v = h.video, stopped = this.awaitAt ?? v.currentTime, seenT = h.seenT();
    // The browser may have shown a frame past where its clock stopped: go on from that one, never back.
    const at = seenT - stopped > 0 && seenT - stopped < 0.2 ? seenT : stopped;
    const enough = Math.min(AWAIT, h.end() - at - 0.05);
    for (const part of this.awaiting) {
      const l = this.stream.lanes[part];
      if (l.next || !l.pull || (!l.pull.done && l.ahead(at) < enough)) return;
    }
    this.awaiting = this.awaitAt = null;
    // Seeks in place to drop what the browser has already read ahead from before the edit.
    v.currentTime = insideFrame(h.tl(), at);
    if (h.playing()) h.onward();
  }

  jump(t) {
    const tl = this.host.tl();
    for (const l of this.stream.each()) l.start(frameOf(tl, t) / tl.fps, { jump: true });
  }

  halt() {
    for (const l of this.stream.each()) l.halt();
    if (!this.awaiting) return;
    this.awaiting = this.awaitAt = null;
    if (this.host.playing()) this.host.onward();
  }

  has(t) { return this.stream.has(t); }

  down() { return this.stream.down(); }

  check() {
    if (this.stream.closed) return;
    const now = performance.now();
    this.stream.wake(now);
    if (this.host.playing() && !this.awaiting) this.tune(now);
  }

  tune(now) {
    const s = this.stream, l = s.lanes.video, v = this.host.video;
    if (!l.sb || l.next || l.pull?.done || !s.began) return;
    const ahead = l.ahead(), dry = v.readyState < 3 && !v.seeking && !v.paused && ahead < 0.5;   // the pictures ran out, not the sound
    const w = this.sizing.tune(now, s.width, this.host.tl(), this.host.shownWidth(), { ahead, rate: l.rate, dry });
    if (w) this.resize(w, now);
  }

  refit() {
    const s = this.stream, l = s.lanes.video;
    if (s.closed || !this.host.playing() || !s.began || !l.sb || l.next || l.fails || !l.pull || l.pull.done) return;
    const w = this.sizing.refit(s.width, this.host.tl(), this.host.shownWidth());
    if (w) this.resize(w, performance.now());
  }

  requality() {
    Object.assign(this.stream, { width: this.sizing.pick(this.host.tl(), this.host.shownWidth()), full: isFull() });
    this.restart(['video', 'audio']);
  }

  // Smaller starts where what's there runs out: the larger pictures already here are still good.
  resize(w, now) {
    const s = this.stream, l = s.lanes.video, h = this.host, tl = h.tl();
    if (w === s.width) return;
    const ahead = w > s.width ? Math.min(lead(['video']), l.ahead()) : l.ahead();
    this.sizing.changed(now);
    s.width = w;
    l.rate = null;
    if (l.fails || !l.pull) return;   // the retry will use this width
    const t = frameOf(tl, Math.max(0, h.video.currentTime + ahead - 0.01)) / tl.fps;
    if (t < h.end() - 0.5 / tl.fps) l.start(t, {});
  }

  close() {
    clearInterval(this.watch);
    this.stream.close();
  }

  status() {
    const st = this.stream.status(), failing = Object.entries(st.lanes).find(([, l]) => l.fails);
    const phase = this.awaiting ? `awaiting edit: ${[...this.awaiting].join(', ')}`
      : failing ? `retrying ${failing[0]} (${failing[1].fails} failed, next in ${failing[1].retryIn} s)`
        : !st.began ? 'loading'
          : Object.values(st.lanes).every((l) => l.throttled) ? 'throttled' : 'playing';
    return { phase, ...st };
  }
}
