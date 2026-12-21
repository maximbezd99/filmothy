// A timeline's preview.
//
// Playing, it's one video the server makes as it's played (GET .../live): the frames put together
// there as for an export, its sound mixed, both encoded and sent as they're made, and played here
// with a Media Source. So nothing has to be loaded or got ready first, however long the clips are:
// it starts at once, from anywhere, and picture and sound can't drift apart (they're one video).
// It's made only as fast as it's watched: AHEAD seconds ahead, then the server waits.
//
// Stopped, it's the frame at the playhead as the server renders it (GET .../frame), as sharp as it's
// shown (made again when it's zoomed in on), double-buffered and asked for no faster than they
// come. While the stream is at the playhead (paused while playing), the video's own frame shows.
// Till the playhead's frame has come, what was on screen stays (the video's last frame, if it was
// that), under a veil: it's not where the playhead is yet.

import { duration, frameOf } from './model.js';
import { toast } from '../ui/dom.js';

const AHEAD = 20;     // seconds made ahead of the playhead, at most
const BEHIND = 8;     // seconds kept behind it
const IDLE = 30000;   // ms paused after which the server is let stop making it
const WIDE = 1280;    // the widest the stream is made
const STEPS = [320, 480, 640, 960, 1280, 1920, 2560, 3840];   // the widths frames are asked for at (so they're reused)
const MS = window.ManagedMediaSource || window.MediaSource;

export class Player {
  // `find(clip)`: the board item a clip shows, or null. `onTime(t)`: the playhead moved.
  constructor(stage, find, onTime) {
    Object.assign(this, { stage, find, onTime, t: 0, playing: false, tl: null, id: null, look: '', stream: null });
    this.vid = Object.assign(document.createElement('video'), { playsInline: true, preload: 'auto', disableRemotePlayback: true });
    this.vid.className = 'tl-live';
    this.pics = [0, 1].map(() => Object.assign(document.createElement('img'), { className: 'tl-frame', alt: '', decoding: 'async', draggable: false }));
    this.hold = Object.assign(document.createElement('canvas'), { className: 'tl-frame tl-hold' });   // (the video's last frame)
    this.held = false;
    this.frame = { want: null, loading: null, shown: null };   // the frame asked for, coming (its URL), shown: { key, w, url }
    stage.append(this.vid, ...this.pics, this.hold);
    this.loop = this.loop.bind(this);
  }

  // The timeline changed (or was first shown).
  set(it) {
    this.tl = it.timeline || null;
    this.id = it.id;
    if (!this.tl) return;
    this.stage.style.aspectRatio = `${this.tl.width} / ${this.tl.height}`;
    this.stage.style.background = this.tl.background || '#000';
    if (this.t > this.end()) this.t = this.end();
    const look = this.lookNow();
    if (look === this.look) return;
    this.look = look;
    // (what it shows changed: from here, as it is now)
    if (this.playing) this.start(this.t);
    else { this.stop(); this.show(); }
    this.paint();
  }

  end() { return this.tl ? duration(this.tl) : 0; }

  seek(t) {
    this.t = Math.max(0, Math.min(t, this.end()));
    if (this.playing) this.start(this.t);
    else { this.stop(); this.show(); this.paint(); }
    this.onTime(this.t);
  }

  // (called from the click or key that asked for it: only then may a page start sound)
  play() {
    if (!this.tl || this.playing || this.end() <= 0) return;
    if (this.t >= this.end() - 1e-3) this.t = 0;
    this.playing = true;
    clearTimeout(this.idle);
    this.vid.muted = false;
    if (this.at()) go(this.vid);   // (paused where it was: on from there)
    else this.start(this.t);
    requestAnimationFrame(this.loop);
    this.onTime(this.t);
  }

  pause() {
    if (!this.playing) return;
    this.playing = false;
    this.vid.pause();
    if (this.began()) this.t = Math.min(this.vid.currentTime, this.end());
    this.show();   // (the same frame, from the server: there when the stream's let go)
    this.idle = setTimeout(() => { this.stop(); this.paint(); }, IDLE);
    this.paint();
    this.onTime(this.t);
  }

  toggle() { if (this.playing) this.pause(); else this.play(); }

  // Play from `t`: a new stream from there.
  start(t) {
    this.stop();
    this.show();
    this.stream = new Stream(this, t);
    this.paint();
    go(this.vid);
  }

  // Let the stream go (the server stops making it). What it showed stays till the next frame's come.
  stop() {
    if (this.stream && this.stage._live) this.freeze();
    this.stream?.close();
    this.stream = null;
  }

  // Keep the video's frame on screen.
  freeze() {
    const v = this.vid, c = this.hold;
    if (v.readyState < 2 || !v.videoWidth) return;
    if (c.width !== v.videoWidth || c.height !== v.videoHeight) Object.assign(c, { width: v.videoWidth, height: v.videoHeight });
    c.getContext('2d').drawImage(v, 0, 0);
    this.held = true;
  }

  // The stream's begun: its video is at or past where it started.
  began() {
    const s = this.stream, v = this.vid;
    return !!s && v.readyState >= 1 && v.currentTime >= s.t0 - 0.01;
  }

  // The stream's video shows the frame at the playhead.
  at() {
    const v = this.vid;
    return this.began() && v.readyState >= 2 && !v.seeking && Math.abs(v.currentTime - this.t) < 1.5 / this.tl.fps;
  }

  loop() {
    if (!this.playing) return;
    if (!this.stage.isConnected) { this.pause(); return; }   // (its page or board was left)
    const v = this.vid;
    if (this.began()) this.t = Math.min(v.currentTime, this.end());
    if (v.ended || this.t >= this.end() - 0.5 / this.tl.fps) {
      this.t = this.end();
      this.pause();
      return;
    }
    this.paint();
    this.onTime(this.t);
    requestAnimationFrame(this.loop);
  }

  // What shows: the video, where it's at the playhead; else the server's frame, or what was on
  // screen (veiled) till the playhead's has come.
  paint() {
    const live = this.at(), f = this.frame, current = !!f.shown && f.shown.key === f.want?.key;
    if (live || current) this.held = false;
    const set = (k, on) => { if (this.stage['_' + k] !== on) { this.stage['_' + k] = on; this.stage.classList.toggle(k, on); } };
    set('live', live);
    set('held', this.held);
    set('stale', !live && !current);
  }

  // How wide it's shown, in the screen's pixels (zoomed in, wider).
  shows() {
    return this.stage.getBoundingClientRect().width * (window.devicePixelRatio || 1);
  }

  // How wide the stream's made: as it's shown, within the timeline's own size.
  width() {
    return Math.max(320, Math.min(this.tl.width, WIDE, Math.ceil(this.shows() / 16) * 16)) & ~1;
  }

  // How wide a frame's asked for: the step at or above how it's shown, within the timeline's size.
  frameWidth() {
    const shows = this.shows();
    return Math.min(STEPS.find((w) => w >= shows) || STEPS.at(-1), this.tl.width) & ~1;
  }

  // Ask for the frame at the playhead (unless it's what's shown or coming).
  show() {
    if (!this.tl) return;
    const n = frameOf(this.tl, this.t), t = (n + 0.25) / this.tl.fps, w = this.frameWidth();
    this.frame.want = { key: `${n}|${this.look}`, w, url: `/api/timelines/${encodeURIComponent(this.id)}/frame?t=${t.toFixed(4)}&width=${w}&v=${this.look}` };
    this.fetchFrame();
  }

  // Shown larger than the frame was made for (zoomed in on): it again, sharper.
  sharpen() {
    const want = this.frame.want;
    if (!this.tl || this.playing || !want || !this.stage.isConnected) return;
    if (this.frameWidth() > want.w) this.show();
  }

  fetchFrame() {
    const f = this.frame, want = f.want;
    if (!want || f.loading || want.url === f.shown?.url) return;
    const [front, back] = this.pics[0].classList.contains('on') ? this.pics : [this.pics[1], this.pics[0]];
    f.loading = want.url;
    back.onload = () => {
      Object.assign(f, { loading: null, shown: want });
      back.classList.add('on');
      front.classList.remove('on');
      this.paint();
      this.fetchFrame();
    };
    back.onerror = () => {
      f.loading = null;
      if (f.want !== want) this.fetchFrame();
    };
    back.src = want.url;
  }

  // What the timeline shows, in short: when it changes, what's shown is made again.
  lookNow() {
    let h = 0;
    const add = (s) => { for (const ch of s || '') h = (h * 31 + ch.charCodeAt(0)) | 0; };
    add(String(this.tl.rev));
    for (const track of this.tl.tracks) for (const c of track.clips) {
      const it = this.find(c);
      add(it ? `${it.url}|${it.text}` : '-');
    }
    return (h >>> 0).toString(36);
  }

  // The stream failed: stop, and say why.
  failed(s, e) {
    if (s !== this.stream) return;
    this.stream = null;
    if (this.playing) { this.playing = false; this.vid.pause(); this.paint(); this.onTime(this.t); }
    toast(`The preview can't play: ${e.message || e}`);
  }

  destroy() {
    this.playing = false;
    this.stop();
    clearTimeout(this.idle);
    const v = this.vid;
    v.pause();
    if (v.src.startsWith('blob:')) URL.revokeObjectURL(v.src);
    v.removeAttribute('src');
    v.load();
  }
}

// Start a video playing. (If the page won't let it play sound, then without.)
function go(v) {
  v.play().catch((e) => {
    if (e.name === 'NotAllowedError' && !v.muted) { v.muted = true; go(v); }
  });
}

// One stream: the timeline from `t0` on, pictures and sound, fed into the player's video.
class Stream {
  constructor(p, t0) {
    Object.assign(this, { p, t0: frameOf(p.tl, t0) / p.tl.fps, closed: false, cut: new AbortController() });
    this.ms = new MS();
    const v = p.vid, old = v.src;
    v.src = URL.createObjectURL(this.ms);
    if (old.startsWith('blob:')) URL.revokeObjectURL(old);
    this.ms.addEventListener('sourceopen', () => this.run().catch((e) => this.close(e)), { once: true });
    v.addEventListener('loadedmetadata', () => { if (!this.closed) v.currentTime = this.t0; }, { once: true });
  }

  async run() {
    const p = this.p, at = `/api/timelines/${encodeURIComponent(p.id)}/live?t=${this.t0.toFixed(4)}&width=${p.width()}&part=`;
    this.ms.duration = p.end();
    const got = await Promise.all(['video', 'audio'].map((part) => fetch(at + part, { signal: this.cut.signal, cache: 'no-store' })));
    for (const r of got) if (!r.ok) throw new Error((await r.json().catch(() => null))?.error || `the server said ${r.status}`);
    if (this.closed) return;
    // (both taken before either is fed: a Media Source wants all its parts at the start)
    const into = got.map((r) => {
      const type = r.headers.get('content-type');
      if (!MS.isTypeSupported(type)) throw new Error(`this browser can't play ${type}`);
      const sb = this.ms.addSourceBuffer(type);
      sb.timestampOffset = parseFloat(r.headers.get('x-start')) || this.t0;   // (the moment it starts at: for sound, a little before)
      return sb;
    });
    await Promise.all(got.map((r, i) => this.pump(r.body.getReader(), into[i])));
    if (!this.closed && this.ms.readyState === 'open' && !into.some((sb) => sb.updating)) this.ms.endOfStream();
  }

  // Feed one part as it comes, no further ahead than AHEAD, letting go of what's long been played.
  async pump(reader, sb) {
    const v = this.p.vid;
    for (;;) {
      const { done, value } = await reader.read();
      if (done || this.closed) return;
      while (!this.closed && (ahead(sb, Math.max(v.currentTime, this.t0)) > AHEAD || this.ms.streaming === false)) await sleep(250);
      if (this.closed) return;
      await this.append(sb, value);
      const b = sb.buffered, behind = v.currentTime - BEHIND;
      if (b.length && b.start(0) < behind - 4) await updated(sb, () => sb.remove(0, behind));
    }
  }

  async append(sb, data) {
    for (let tries = 0; ; tries++) {
      try { return await updated(sb, () => sb.appendBuffer(data)); }
      catch (e) {
        // (full: let what's been played go, and try again)
        if (e.name !== 'QuotaExceededError' || tries > 20 || this.closed) throw e;
        const behind = this.p.vid.currentTime - 1;
        if (sb.buffered.length && sb.buffered.start(0) < behind) await updated(sb, () => sb.remove(0, behind));
        await sleep(500);
      }
    }
  }

  // Stop (`e`: because of it).
  close(e) {
    if (this.closed) return;
    this.closed = true;
    this.cut.abort();
    if (e && e.name !== 'AbortError') this.p.failed(this, e);
  }
}

// Seconds buffered ahead of `t`.
function ahead(sb, t) {
  const b = sb.buffered;
  for (let i = 0; i < b.length; i++) if (b.end(i) > t) return b.end(i) - Math.max(t, b.start(i));
  return 0;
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
