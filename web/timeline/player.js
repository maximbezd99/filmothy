// A timeline's preview.
//
// Playing, it's one video the server makes as it's played (GET .../live): the frames put together
// there as for an export, its sound mixed as for one, both encoded and sent as they're made, and
// played here with a Media Source (feed.js). So nothing has to be loaded or got ready first,
// however long the clips are: it starts at once, from anywhere; picture and sound are one video,
// so they can't drift apart; and what's heard is what's exported.
//
// Changed while it plays (an edit here or an assistant's, a track muted or hidden), it plays on:
// only the part that changed (the picture or the sound) is made again, from a moment a little
// ahead, and takes the place of what was there from then. Nothing stops or waits for it.
//
// Paused, moved within what the stream has, the video's own frame shows. Stopped, it's the frame
// at the playhead as the server renders it (GET .../frame), as sharp as it's shown (made again
// when it's zoomed in on), double-buffered and asked for no faster than they come; those around
// the playhead, and some along the timeline, are fetched ahead (frames.js), so a step or a drag
// shows one at once. Till the playhead's frame (or one near it) has come, what was on screen stays
// (the video's last frame, if it was that), under a veil: it's not where the playhead is yet.

import { duration, frameOf, plays } from './model.js';
import { toast } from '../ui/dom.js';
import { Feed, net } from './feed.js';
import { Frames } from './frames.js';
import { prefs } from './quality.js';

const IDLE = 30000;   // ms paused after which the server is let stop making it
const WIDE = 1280;    // the widest the stream is made
const JUMPS = 200;    // ms between jumps while playing, at least (dragged: not a stream for each move)
const STEPS = [320, 480, 640, 960, 1280, 1920, 2560, 3840];   // the widths frames are asked for at (so they're reused)

export class Player {
  // `find(clip)`: the board item a clip shows, or null. `onTime(t)`: the playhead moved.
  constructor(stage, find, onTime) {
    Object.assign(this, { stage, find, onTime, t: 0, playing: false, tl: null, id: null, keys: {}, feed: null, jumped: 0, jumping: null });
    this.client = Math.random().toString(36).slice(2);   // (so the server knows a stream asked for again replaces this page's last)
    this.vid = Object.assign(document.createElement('video'), { playsInline: true, preload: 'auto', disableRemotePlayback: true });
    this.vid.className = 'tl-live';
    this.pics = [0, 1].map(() => Object.assign(document.createElement('img'), { className: 'tl-frame', alt: '', decoding: 'async', draggable: false }));
    this.hold = Object.assign(document.createElement('canvas'), { className: 'tl-frame tl-hold' });   // (the video's last frame)
    this.held = false;
    this.frame = { want: null, loading: null, shown: null };   // the frame asked for, coming (its key and width), shown: { key, w, url, near }
    this.frames = new Frames(this);
    stage.append(this.vid, ...this.pics, this.hold);
    // (the moment of the frame on screen: the browser may have shown one past where its clock is)
    const seen = (_, md) => { this.seenT = md.mediaTime; this.vid.requestVideoFrameCallback(seen); };
    this.vid.requestVideoFrameCallback(seen);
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
    this.frames.changed();
    const keys = looks(this.tl, this.find), parts = ['video', 'audio'].filter((k) => keys[k] !== this.keys[k]);
    if (!parts.length) return;
    this.keys = keys;
    // (playing: held there till that part is made again; paused, only its sound changed: made again)
    if (this.feed && (this.playing || !parts.includes('video'))) this.feed.restart(parts);
    else this.stop();
    if (parts.includes('video') && !this.at()) this.show();
    this.paint();
  }

  end() { return this.tl ? duration(this.tl) : 0; }


  seek(t) {
    this.t = Math.max(0, Math.min(t, this.end()));
    this.moved = true;
    if (this.playing && this.feed) this.jump();
    else if (this.feed?.has(this.t)) {
      // (paused, to what the video has: its own frame, at once; kept a while longer)
      this.vid.currentTime = this.t;
      this.idling();
      this.paint();
    } else { this.stop(); this.show(); this.paint(); }
    this.onTime(this.t);
  }

  // Paused: the stream's let go of after a while (the server stops making it).
  idling() {
    clearTimeout(this.idle);
    this.idle = setTimeout(() => { this.stop(); this.show(); this.paint(); }, IDLE);
  }

  // Frames may be fetched ahead: it's been moved about in (seeked) and nothing else is asked for
  // (stopped, no frame coming, shown).
  free() { return this.moved && !this.playing && !this.frame.loading && this.stage.isConnected; }

  // Playing, to the playhead: in what's there already, at once. Else what's on screen stays,
  // veiled, and a stream from there is asked for (the playhead dragged: once it rests).
  jump() {
    const f = this.feed, v = this.vid;
    if (f.has(this.t)) { v.currentTime = this.t; this.paint(); return; }
    if (this.stage._live) this.freeze();
    f.halt();
    if (f.began) v.currentTime = this.t;
    this.show();
    this.paint();
    // (one after another: from where the last one's left, once they stop coming)
    const now = performance.now(), quick = now - this.jumped < JUMPS;
    this.jumped = now;
    clearTimeout(this.jumping);
    this.jumping = setTimeout(() => {
      this.jumping = null;
      if (!this.playing || this.feed !== f) return;
      if (f.began) f.jump(this.t); else this.start(this.t);
    }, quick ? JUMPS : 0);
  }

  // (called from the click or key that asked for it: only then may a page start sound)
  play() {
    if (!this.tl || this.playing || this.end() <= 0) return;
    if (this.t >= this.end() - 1e-3) this.t = 0;
    this.playing = true;
    clearTimeout(this.idle);
    this.frames.stop();
    this.vid.muted = false;
    if (this.feed?.began && Math.abs(this.vid.currentTime - this.t) < 1.5 / this.tl.fps) {
      // (paused where it was: on from there, as large as it's shown now; once a change has come)
      if (this.feed.holding) this.feed.onward(); else { go(this.vid); this.feed.refit(); }
    }
    else this.start(this.t);
    requestAnimationFrame(this.loop);
    this.onTime(this.t);
  }

  // On, after waiting for a change to come (Feed.onward).
  onward() { if (this.playing) go(this.vid); }

  pause() {
    if (!this.playing) return;
    this.playing = false;
    this.vid.pause();
    if (this.jumping) this.stop();   // (it was on its way elsewhere)
    if (this.began()) this.t = Math.min(this.vid.currentTime, this.end());
    this.show();   // (the same frame, from the server: there when the stream's let go)
    this.idling();
    this.paint();
    this.onTime(this.t);
  }

  toggle() { if (this.playing) this.pause(); else this.play(); }

  // Play from `t`: a new stream from there.
  start(t) {
    this.stop();
    this.show();
    this.feed = new Feed(this, t);
    this.paint();
    go(this.vid);
  }

  // Let the stream go (the server stops making it). What it showed stays till the next frame's come.
  stop() {
    if (this.feed && this.stage._live) this.freeze();
    clearTimeout(this.jumping);
    this.jumping = null;
    this.feed?.close();
    this.feed = null;
  }

  // Keep the video's frame on screen.
  freeze() {
    const v = this.vid, c = this.hold;
    if (v.readyState < 2 || !v.videoWidth) return;
    if (c.width !== v.videoWidth || c.height !== v.videoHeight) Object.assign(c, { width: v.videoWidth, height: v.videoHeight });
    c.getContext('2d').drawImage(v, 0, 0);
    this.held = true;
  }

  // The stream's begun: its video is where the playhead is (or on its way there).
  began() {
    return !!this.feed?.began && this.vid.readyState >= 1;
  }

  // The stream's video shows the frame at the playhead.
  at() {
    const v = this.vid;
    return this.began() && Math.abs(v.currentTime - this.t) < 1.5 / this.tl.fps && (v.readyState >= 2 && !v.seeking || this.feed.has(v.currentTime));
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
    // (the playhead moved once a frame of the timeline, not each of the screen's)
    const n = frameOf(this.tl, this.t);
    if (n !== this.frameShown) { this.frameShown = n; this.onTime(this.t); }
    requestAnimationFrame(this.loop);
  }

  // What shows: the video, where it's at the playhead; else the server's frame, or what was on
  // screen (veiled) till the playhead's has come. Run dry while a stream's asked for again after
  // failing: a spinner, nothing more.
  paint() {
    // (a frame kept near the playhead's, standing in for it while it's dragged, is current enough)
    const live = this.at(), f = this.frame, current = !!f.shown && !!f.want && (f.shown.key === f.want.key || f.shown.for === f.want.key), v = this.vid;
    if (live || current) this.held = false;
    const set = (k, on) => { if (this.stage['_' + k] !== on) { this.stage['_' + k] = on; this.stage.classList.toggle(k, on); } };
    set('live', live);
    set('held', this.held);
    set('stale', !live && !current);
    set('dry', this.playing && this.began() && ((v.readyState < 3 && !v.seeking && !!this.feed.down()) || !!this.feed.holding));
    const look = this.look(), said = look && `${look.w}|${look.h}|${look.why}|${prefs.full}`;
    if (said !== this.said) { this.said = said; this.onLook?.(look); }
  }

  // What it shows now, to say so (quality.js): its size, and why it's that size; or null.
  look() {
    const tl = this.tl, live = !!this.feed && !!this.stage._live;
    const w = live ? this.feed.size?.[0] || this.feed.width : this.frame.want?.w;
    if (!tl || !w) return null;
    const h = live && this.feed.size ? this.feed.size[1] : Math.round((w * tl.height) / tl.width / 2) * 2;
    const why = prefs.full ? 'full' : w >= tl.width ? 'own' : live && net.width < this.width() ? 'link'
      : live && this.width() >= WIDE ? 'most' : 'shown';
    return { w: Math.min(w, tl.width), h: Math.min(h, tl.height), why };
  }

  // The preview quality's been chosen again (quality.js): playing, made so from just ahead;
  // stopped, its frame again.
  requality() {
    if (!this.tl) return;
    if (this.feed) {
      if (this.playing) { this.feed.width = this.feed.pick(); this.feed.restart(['video', 'audio']); } else this.stop();
    }
    if (!this.playing) this.show();
    this.paint();
  }

  // How wide it's shown, in the screen's pixels (zoomed in, wider).
  shows() {
    return this.stage.getBoundingClientRect().width * (window.devicePixelRatio || 1);
  }

  // How wide the stream's made, at most: as it's shown, within the timeline's own size.
  width() {
    return Math.max(320, Math.min(this.tl.width, WIDE, Math.ceil(this.shows() / 16) * 16)) & ~1;
  }

  // How wide a frame's asked for: the step at or above how it's shown, within the timeline's size.
  frameWidth() {
    if (prefs.full) return this.tl.width & ~1;
    const shows = this.shows();
    return Math.min(STEPS.find((w) => w >= shows) || STEPS.at(-1), this.tl.width) & ~1;
  }

  // Show the frame at the playhead: kept, at once; else the nearest kept (within a second) till
  // it's come. Then the frames around it are fetched ahead.
  show() {
    if (!this.tl) return;
    const n = frameOf(this.tl, this.t), w = this.frameWidth(), f = this.frame;
    f.want = { n, key: this.frames.key(n), w };
    const kept = this.frames.best(n, w);
    if (kept && kept.url !== f.shown?.url) this.put({ ...kept, for: f.want.key });
    else if (kept) f.shown.for = f.want.key;
    this.fetchFrame();
  }

  // Shown larger or smaller (zoomed): playing, the stream made as large as it's shown; stopped,
  // the frame again, sharper.
  sharpen() {
    const want = this.frame.want;
    if (!this.tl || !this.stage.isConnected) return;
    if (this.playing) this.feed?.refit();
    else if (want && this.frameWidth() > want.w) this.show();
  }

  // Fetch the frame wanted (one at a time: dragged, the latest asked for once one's come), then
  // the ones around it.
  fetchFrame() {
    const f = this.frame, want = f.want;
    if (!want || f.loading) return;
    if (f.shown?.key === want.key && f.shown.w >= want.w) { this.frames.around(want.n, want.w); return; }
    f.loading = want;
    this.frames.fetch(want.n, want.w).then((kept) => {
      f.loading = null;
      if (f.want?.key === want.key && f.shown?.url !== kept.url) this.put({ ...kept, for: want.key });
      else this.fetchFrame();
    }, () => {
      f.loading = null;
      if (f.want !== want) this.fetchFrame();
    });
  }

  // Put frame `kept` on screen (in the picture behind, shown once it's drawn).
  put(kept) {
    const f = this.frame;
    const [front, back] = this.pics[0].classList.contains('on') ? this.pics : [this.pics[1], this.pics[0]];
    f.putting = kept;
    back.onload = () => {
      if (f.putting !== kept) return;
      f.shown = kept;
      back.classList.add('on');
      front.classList.remove('on');
      this.paint();
      this.fetchFrame();
    };
    back.onerror = () => { if (f.putting === kept) this.fetchFrame(); };
    back.src = kept.url;
  }

  // The stream can't be played (asking again won't help): stop, and say why.
  failed(feed, e) {
    if (feed !== this.feed) return;
    this.stop();
    if (this.playing) { this.playing = false; this.vid.pause(); this.show(); this.paint(); this.onTime(this.t); }
    toast(`The preview can't play: ${e.message || e}`);
  }

  destroy() {
    this.playing = false;
    this.stop();
    this.frames.destroy();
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

// What the timeline shows, and how it sounds, in short: when one changes, that part is made
// again. (Anything that could change it is in it; left out is only what can't: a track's sound
// for the picture, a hidden track's picture, a clip's fit for the sound.)
function looks(tl, find) {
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
