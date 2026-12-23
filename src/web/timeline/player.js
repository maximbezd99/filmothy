// A timeline's preview: while it plays, one video the server makes as it goes; stopped, the server's
// frame at the playhead.

import { toast } from '../ui/dom.js';
import { Feed } from './feed.js';
import { Still } from './frames.js';
import { duration, frameOf, insideFrame, plays } from './model.js';
import { isFull, sizeReport } from './quality.js';

const IDLE = 30000;   // ms paused before the stream is let go
const JUMPS = 200;    // ms a dragged playhead rests before another stream is asked for

export class Player {
  constructor(stage, { find, onTime, onSize }) {
    Object.assign(this, { stage, find, onTime, onSize, t: 0, playing: false, moved: false, tl: null, id: null, keys: {}, feed: null });
    Object.assign(this, { jumped: 0, jumping: null, idle: null, seenT: 0, frameShown: -1, said: undefined });
    // `frozen`: the video's last frame is kept up. `stale`: what shows isn't the playhead's frame yet.
    // `dry`: stopped until more of the stream comes.
    this.screen = { live: false, frozen: false, stale: false, dry: false };
    this.vid = Object.assign(document.createElement('video'), { className: 'tl-live', playsInline: true, preload: 'auto', disableRemotePlayback: true });
    stage.append(this.vid);
    this.host = this.hostFor(Math.random().toString(36).slice(2));
    this.still = new Still(stage, this.host);
    const seen = (_, md) => { this.seenT = md.mediaTime; this.vid.requestVideoFrameCallback(seen); };
    this.vid.requestVideoFrameCallback(seen);
    this.loop = this.loop.bind(this);
  }

  // `client` lets the server replace this page's last stream with its next.
  hostFor(client) {
    return {
      video: this.vid, find: this.find, client,
      id: () => this.id, tl: () => this.tl, end: () => this.end(), shownWidth: () => this.shownWidth(),
      playing: () => this.playing, seenT: () => this.seenT,
      resting: () => this.moved && !this.playing && this.stage.isConnected,
      onward: () => this.onward(), failed: (feed, e) => this.failed(feed, e), paint: () => this.paint(),
    };
  }

  set(it) {
    this.tl = it.timeline || null;
    this.id = it.id;
    if (!this.tl) return;
    this.stage.style.aspectRatio = `${this.tl.width} / ${this.tl.height}`;
    this.stage.style.background = this.tl.background || '#000';
    if (this.t > this.end()) this.t = this.end();
    this.still.changed();
    const keys = streamKeys(this.tl, this.find), parts = ['video', 'audio'].filter((k) => keys[k] !== this.keys[k]);
    if (!parts.length) return;
    this.keys = keys;
    if (this.feed && (this.playing || !parts.includes('video'))) this.feed.restart(parts);
    else this.stop();
    if (parts.includes('video') && !this.at()) this.showStill();
    this.paint();
  }

  end() { return this.tl ? duration(this.tl) : 0; }

  seek(t) {
    this.t = Math.max(0, Math.min(t, this.end()));
    this.moved = true;
    if (this.playing && this.feed) this.jump();
    else if (this.feed?.has(this.t)) {
      this.vid.currentTime = insideFrame(this.tl, this.t);
      this.idling();
      this.paint();
    } else { this.stop(); this.showStill(); this.paint(); }
    this.onTime(this.t);
  }

  idling() {
    clearTimeout(this.idle);
    this.idle = setTimeout(() => { this.stop(); this.showStill(); this.paint(); }, IDLE);
  }

  jump() {
    const feed = this.feed, v = this.vid;
    if (feed.has(this.t)) { v.currentTime = insideFrame(this.tl, this.t); this.paint(); return; }
    if (this.screen.live) this.still.freeze(v);
    feed.halt();
    if (feed.began) v.currentTime = insideFrame(this.tl, this.t);
    this.showStill();
    this.paint();
    const now = performance.now(), quick = now - this.jumped < JUMPS;
    this.jumped = now;
    clearTimeout(this.jumping);
    this.jumping = setTimeout(() => {
      this.jumping = null;
      if (!this.playing || this.feed !== feed) return;
      if (feed.began) feed.jump(this.t); else this.start(this.t);
    }, quick ? JUMPS : 0);
  }

  // Must run in the click or key press itself: only then may a page start sound.
  play() {
    if (!this.tl || this.playing || this.end() <= 0) return;
    if (this.t >= this.end() - 1e-3) this.t = 0;
    this.playing = true;
    clearTimeout(this.idle);
    this.still.stopFetching();
    this.vid.muted = false;
    if (this.feed?.began && Math.abs(this.vid.currentTime - this.t) < 1.5 / this.tl.fps) {
      if (this.feed.awaiting) this.feed.onward(); else { go(this.vid); this.feed.refit(); }
    } else this.start(this.t);
    requestAnimationFrame(this.loop);
    this.onTime(this.t);
  }

  onward() { if (this.playing) go(this.vid); }

  pause() {
    if (!this.playing) return;
    this.playing = false;
    this.vid.pause();
    if (this.jumping) this.stop();
    if (this.began()) this.t = Math.min(this.vid.currentTime, this.end());
    this.showStill();   // ready for when the stream is let go
    this.idling();
    this.paint();
    this.onTime(this.t);
  }

  toggle() { if (this.playing) this.pause(); else this.play(); }

  start(t) {
    this.stop();
    this.showStill();
    this.feed = new Feed(this.host, t);
    this.paint();
    go(this.vid);
  }

  stop() {
    if (this.feed && this.screen.live) this.still.freeze(this.vid);
    clearTimeout(this.jumping);
    this.jumping = null;
    this.feed?.close();
    this.feed = null;
  }

  showStill() { this.still.show(this.t); }

  began() {
    return !!this.feed?.began && this.vid.readyState >= 1;
  }

  at() {
    const v = this.vid;
    return this.began() && Math.abs(v.currentTime - this.t) < 1.5 / this.tl.fps && (v.readyState >= 2 && !v.seeking || this.feed.has(v.currentTime));
  }

  loop() {
    if (!this.playing) return;
    if (!this.stage.isConnected) { this.pause(); return; }
    const v = this.vid;
    if (this.began()) this.t = Math.min(v.currentTime, this.end());
    if (v.ended || this.t >= this.end() - 0.5 / this.tl.fps) {
      this.t = this.end();
      this.pause();
      return;
    }
    this.paint();
    const n = frameOf(this.tl, this.t);
    if (n !== this.frameShown) { this.frameShown = n; this.onTime(this.t); }
    requestAnimationFrame(this.loop);
  }

  paint() {
    const v = this.vid, live = this.at(), current = this.still.current();
    if (live || current) this.still.frozen = false;
    const dry = this.playing && this.began() && ((v.readyState < 3 && !v.seeking && this.feed.down()) || !!this.feed.awaiting);
    this.mark({ live, frozen: this.still.frozen, stale: !live && !current, dry });
    const size = this.sizeReport(), said = size && `${size.w}|${size.h}|${size.why}|${isFull()}`;
    if (said !== this.said) { this.said = said; this.onSize(size); }
  }

  mark(screen) {
    for (const [k, on] of Object.entries(screen)) {
      if (this.screen[k] !== on) { this.screen[k] = on; this.stage.classList.toggle(k, on); }
    }
  }

  sizeReport() {
    const live = !!this.feed && this.screen.live;
    return sizeReport(this.tl, this.shownWidth(), live && this.feed.stream, this.still.want?.w);
  }

  requality() {
    if (!this.tl) return;
    if (this.feed) {
      if (this.playing) this.feed.requality(); else this.stop();
    }
    if (!this.playing) this.showStill();
    this.paint();
  }

  // In the screen's pixels, so the board's zoom counts.
  shownWidth() {
    return this.stage.getBoundingClientRect().width * (window.devicePixelRatio || 1);
  }

  sharpen() {
    if (!this.tl || !this.stage.isConnected) return;
    if (this.playing) this.feed?.refit();
    else this.still.sharpen(this.t);
  }

  failed(feed, e) {
    if (feed !== this.feed) return;
    this.stop();
    if (this.playing) { this.playing = false; this.vid.pause(); this.showStill(); this.paint(); this.onTime(this.t); }
    toast(`The preview can't play: ${e.message || e}`);
  }

  status() {
    const feed = this.feed?.status() ?? null, size = this.sizeReport();
    const phase = !this.playing ? (this.feed ? 'paused' : 'stopped') : this.jumping ? 'jumping' : feed?.phase ?? 'loading';
    return {
      phase, t: this.t, playing: this.playing, began: this.began(), screen: { ...this.screen },
      width: size?.w ?? null, why: size?.why ?? null, most: size?.most ?? null, full: isFull(),
      stream: feed, still: this.still.status(),
    };
  }
}

function go(v) {
  v.play().catch((e) => {
    if (e.name === 'NotAllowedError' && !v.muted) { v.muted = true; go(v); }
  });
}

// A part is made again when its key changes, so leave out only what can't change it.
function streamKeys(tl, find) {
  const but = (o, keys) => Object.fromEntries(Object.entries(o).filter(([k]) => !keys.includes(k)));
  const item = (c) => { const it = find(c); return it ? [it.kind, it.url, it.text] : null; };
  const heard = (c) => ['video', 'audio'].includes(find(c)?.kind);
  const all = but(tl, ['tracks', 'rev', 'name', 'duration']), end = duration(tl);
  const video = tl.tracks.map((t) => (t.kind === 'video' && !t.hidden && plays(tl, t)
    ? [but(t, ['id', 'name', 'muted', 'volume', 'solo', 'locked', 'hidden', 'clips']), t.clips.map((c) => [but(c, ['id', 'volume']), item(c)])] : 0));
  const audio = tl.tracks.map((t) => (!t.muted && plays(tl, t)
    ? [but(t, ['id', 'name', 'kind', 'hidden', 'solo', 'locked', 'clips']), t.clips.filter(heard).map((c) => [but(c, ['id', 'fit']), item(c)])] : 0));
  return {
    video: JSON.stringify([all, end, video]),
    audio: JSON.stringify([but(all, ['width', 'height', 'background']), end, audio]),
  };
}
