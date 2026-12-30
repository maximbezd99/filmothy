import { state } from '../core/state.js';
import { clockTenths, clockTime } from '../lib/format.js';
import { clamp } from '../lib/geometry.js';
import { el, stopEvent, toast, viewport, world } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { drawFrame } from './stills.js';
import { Loading } from './video-loading.js';

export const sound = {
  on: (() => { try { return localStorage.getItem('sound') !== '0'; } catch { return true; } })(),
  set(on) {
    sound.on = on;
    try { localStorage.setItem('sound', on ? '1' : '0'); } catch {}
  },
};

// Players are by far the heaviest thing on a page: there are only a few, which move from video
// to video. The one that hasn't been used for longest goes first.
const MOST = 3;
const players = [];   // the last used at the end
const spare = [];     // <video> elements nobody uses

// Give a video's box a player, if one is free. `must`: or else one that's playing. `gone(box)`:
// it was taken away again.
export function playerFor(box, must, gone) {
  if (players.length >= MOST) {
    const from = players.find((p) => !p.busy()) || (must && players.find((p) => !p.fullscreen()));
    if (!from) return null;
    from.leave();
  }
  const video = spare.pop() || el('video', '', { loop: true, playsInline: true, draggable: false });
  return box._player = new Player(box, video, gone);
}

// Scrolled away, or removed: stop playing. (A fullscreen one is gone from the board, but watched.)
const seen = new IntersectionObserver((changes) => {
  for (const e of changes) if (!e.isIntersecting && document.fullscreenElement !== e.target) e.target.pause();
}, { root: viewport });

const VIDEO_EVENTS = ['onplay', 'onpause', 'onseeking', 'onseeked', 'onwaiting', 'onplaying', 'onprogress', 'onloadeddata',
  'onloadedmetadata', 'onerror', 'onfullscreenchange', 'onkeydown', 'onpointerdown', 'ondblclick', 'onwheel'];

class Player {
  constructor(box, video, gone) {
    this.box = box;
    this.video = video;
    this.gone = gone;
    this.wanted = box._at ?? null;   // where it's being moved to, until the video is there
    this.resume = false;             // it was playing when the bar was pressed
    players.push(this);
    const { play, bar, fill, tip } = box._parts;
    box.onpointerenter = box.onpointermove = bar.onfocus = null;
    this.addControls(play);
    this.loading = new Loading(box, video, () => this.wanted ?? video.currentTime);
    this.loading.onreload = () => { this.wanted ??= video.currentTime || null; };
    this.followVideo(box._parts.time);
    this.followBar(bar, tip);
    this.showState();
    if (!fill.isConnected) bar.append(fill, tip);
    play.before(video);
    bar.before(this.controls);
    seen.observe(video);
  }

  fullscreen() { return document.fullscreenElement === this.video; }
  busy() { return !this.video.paused || this.fullscreen() || this.box.classList.contains('scrubbing'); }
  used() { players.push(...players.splice(players.indexOf(this), 1)); }

  addControls(play) {
    this.toggle = el('button', 'vid-btn vid-toggle', { type: 'button' });
    this.now = el('span', 'vid-now');
    this.end = el('span', 'vid-now vid-end');
    this.full = el('button', 'vid-btn vid-full', {
      type: 'button', title: 'Fullscreen', innerHTML: icon('expand', 15), onpointerdown: stopEvent, ondblclick: stopEvent,
      onclick: (e) => { e.stopPropagation(); this.goFullscreen(); },
    });
    play.onclick = this.toggle.onclick = (e) => {
      e.stopPropagation();
      if (this.video.paused) this.start(); else this.video.pause();
    };
    this.controls = el('div', 'vid-ctl', { onpointerdown: stopEvent, ondblclick: stopEvent });
    this.controls.append(this.toggle, this.now, this.end, this.full);
  }

  followVideo(time) {
    const v = this.video;
    const tick = () => { this.showTime(); if (this.box._player === this && !v.paused && this.box.isConnected) requestAnimationFrame(tick); };
    v.onplay = () => { this.showState(); this.loading.look(); requestAnimationFrame(tick); };
    v.onseeking = v.onwaiting = v.onplaying = () => this.loading.look();
    v.onprogress = () => this.loading.data();
    v.onpause = () => { this.showState(); this.showTime(); this.loading.look(); };
    v.onloadedmetadata = () => { if (v.duration && isFinite(v.duration)) time.textContent = clockTime(v.duration); this.showTime(); };
    v.onloadeddata = () => { this.seek(); this.loading.look(); };
    v.onseeked = () => {
      if (this.wanted != null && Math.abs(v.currentTime - this.wanted) < 0.05) this.wanted = null;
      this.seek();
      this.showTime();
      this.loading.look();
    };
    v.onerror = () => this.loading.ask();
    v.onfullscreenchange = () => {
      v.controls = this.fullscreen();
      if (v.controls) v.focus();
    };
    // Fullscreen, the board behind it would take the clicks (selecting the item), keys and wheel.
    v.onkeydown = v.onpointerdown = v.ondblclick = v.onwheel = stopEvent;
  }

  followBar(bar, tip) {
    const { box } = this;
    const pointed = (e) => { const r = bar.getBoundingClientRect(); return clamp((e.clientX - r.left) / r.width, 0, 1); };
    const showTip = (e) => {
      tip.style.setProperty('--at', pointed(e) * 100 + '%');
      tip.textContent = clockTenths(pointed(e) * this.length());
    };
    bar.onpointerdown = (e) => {
      e.stopPropagation();
      if (e.button) return;
      e.preventDefault();
      bar.setPointerCapture(e.pointerId);
      this.used();
      this.resume = !this.video.paused;
      this.video.pause();
      box.classList.add('scrubbing');
      showTip(e);
      this.seekTo(pointed(e) * this.length());
    };
    bar.onpointerenter = showTip;
    bar.onpointermove = (e) => {
      showTip(e);
      if (!box.classList.contains('scrubbing')) return;
      e.stopPropagation();
      this.seekTo(pointed(e) * this.length());
    };
    bar.onlostpointercapture = () => {
      box.classList.remove('scrubbing');
      if (this.resume) this.video.play().catch(() => {});
      this.resume = false;
    };
    bar.onkeydown = (e) => this.key(e);
    bar.ondblclick = stopEvent;
  }

  key(e) {
    const step = { ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1 }[e.key];
    if (step) this.seekTo((this.wanted ?? this.video.currentTime) + step * (e.shiftKey ? 0.1 : 1));
    else if (e.key === 'Home') this.seekTo(0);
    else if (e.key === 'End') this.seekTo(this.length());
    else if (e.key === ' ') this.toggle.click();
    else return;
    e.preventDefault();
    e.stopPropagation();
  }

  start() {
    const v = this.video;
    this.used();
    v.muted = !sound.on;
    this.box.classList.add('started');
    if (v.error) return this.loading.anew();
    if (this.wanted == null && v.currentTime < 0.2) v.currentTime = 0;
    // One sound at a time; silent ones may play side by side.
    if (sound.on) for (const o of world.querySelectorAll('video')) if (o !== v) o.muted = true;
    v.play().catch((err) => { if (err.name !== 'AbortError' && !v.error) toast('This browser can’t play that video'); });
  }

  goFullscreen() {
    const v = this.video;
    this.full.blur();
    if (v.requestFullscreen) v.requestFullscreen().catch(() => toast('This browser doesn’t allow fullscreen here'));
    else if (v.webkitEnterFullscreen) v.webkitEnterFullscreen();   // all that iPhones have
    else return toast('This browser has no fullscreen');
    if (v.paused) this.start();
  }

  length() {
    const v = this.video;
    return v.duration && isFinite(v.duration) ? v.duration : state.items.get(this.box._parts.node.dataset.id)?.seconds || 0;
  }

  seekTo(seconds) {
    const d = this.length();
    if (!d) return;
    this.box.classList.add('started');
    this.wanted = clamp(seconds, 0, Math.max(0, d - 0.05));   // the very end would loop to the start
    this.showTime();
    this.seek();
  }

  // One seek at a time, always ending at the last place asked for.
  seek() {
    const v = this.video;
    if (this.wanted == null || v.seeking) return;
    if (!v.readyState) {
      if (v.preload !== 'auto') { v.preload = 'auto'; v.load(); this.loading.look(); }
      return;
    }
    if (Math.abs(v.currentTime - this.wanted) > 0.01) v.currentTime = this.wanted;
    else { this.wanted = null; this.showTime(); }
  }

  showState() {
    const { paused } = this.video;
    this.box.classList.toggle('playing', !paused);
    this.toggle.innerHTML = icon(paused ? 'play' : 'pause', 16);
    this.toggle.title = paused ? 'Play' : 'Pause';
  }

  showTime() {
    const { bar, fill } = this.box._parts;
    const d = this.length(), at = this.wanted ?? (this.box.classList.contains('started') ? this.video.currentTime : 0);
    fill.style.width = d ? clamp(at / d, 0, 1) * 100 + '%' : '0';
    this.now.textContent = d ? clockTime(Math.floor(at + 0.01)) : '';
    this.end.textContent = d ? '/ ' + clockTime(d) : '';
    bar.setAttribute('aria-valuemax', d.toFixed(1));
    bar.setAttribute('aria-valuenow', at.toFixed(1));
    bar.setAttribute('aria-valuetext', `${clockTenths(at)} of ${clockTenths(d)}`);
  }

  leave() {
    const { box, video: v } = this;
    players.splice(players.indexOf(this), 1);
    for (const k of VIDEO_EVENTS) v[k] = null;
    v.pause();
    this.loading.leave();
    if (box.classList.contains('started')) {
      box._at = this.wanted ?? v.currentTime;
      if (v.readyState >= 2 && v.videoWidth) this.keepFrame();
    }
    box.classList.remove('playing', 'scrubbing');
    this.controls.remove();
    seen.unobserve(v);
    v.remove();
    v.removeAttribute('src');
    v.removeAttribute('poster');
    v.controls = false;
    delete v.dataset.src;
    v.load();   // lets go of the file and the decoder
    spare.push(v);
    box._player = null;
    this.gone(box);
  }

  keepFrame() {
    const { box, video: v } = this;
    box._frame ||= el('canvas', 'vid-still');
    drawFrame(box._frame, v, Math.min(1, 960 / v.videoWidth));
    box._parts.play.before(box._frame);
  }
}
