// Videos on the board: each is its still until it's pointed at, selected or played;
// only then it gets a player and controls. Stills for videos the server can't read
// are made here.

import { fileUrl, imageUrl, request } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { gen, state } from '../core/state.js';
import { openGen } from '../generate/panel.js';
import { addRefs, refFromItem, roleMenu } from '../generate/refs.js';
import { clockTenths, clockTime } from '../lib/format.js';
import { clamp } from '../lib/geometry.js';
import { $, el, stopEvent, toast, viewport, world } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { besideItem } from './draw.js';
import { toolBtn } from './select.js';
import { movingTimer } from './view.js';

// ---------- videos on the board ----------

let soundOn = (() => { try { return localStorage.getItem('sound') !== '0'; } catch { return true; } })();

// Scrolled away, removed, or its page was left: stop playing.
const videoSeen = new IntersectionObserver((seen) => {
  // (a fullscreen one counts as gone from the board, but it's being watched)
  for (const e of seen) if (!e.isIntersecting && document.fullscreenElement !== e.target) e.target.pause();
}, { root: viewport });

// A video on the board is just its still, until it's pointed at, selected or
// played: only then it gets a player and controls. Players are by far the
// heaviest thing on a page, so there are only a few, which move from video to
// video; the one that hasn't been used for longest goes first. A video that
// loses its player keeps the frame and the position it was at.
const PLAYERS = 3;
const players = [];       // videos (their boxes) with a player, the last used at the end
const freePlayers = [];   // <video> elements nobody uses

const inUse = (box) => !box._video.paused || document.fullscreenElement === box._video || box.classList.contains('scrubbing');
const lastUsed = (box) => { const i = players.indexOf(box); if (i >= 0) players.push(...players.splice(i, 1)); };

// A player for this video. Pointing at one doesn't take the player of another
// that's playing; playing it does (`must`).
function takePlayer(must) {
  if (players.length >= PLAYERS) {
    const from = players.find((b) => !inUse(b)) || (must && players.find((b) => document.fullscreenElement !== b._video));
    if (!from) return null;
    releasePlayer(from);
  }
  return freePlayers.pop() || el('video', '', { loop: true, playsInline: true, draggable: false });
}

function releasePlayer(box) {
  const v = box._video;
  players.splice(players.indexOf(box), 1);
  box._video = null;
  for (const k of Object.keys(v)) if (k.startsWith('_')) delete v[k];
  for (const k of ['onplay', 'onpause', 'onseeked', 'onloadeddata', 'onloadedmetadata', 'onerror', 'onfullscreenchange', 'onkeydown', 'onpointerdown', 'ondblclick', 'onwheel']) v[k] = null;
  v.pause();
  if (box.classList.contains('started')) {
    box._at = box._wanted() ?? v.currentTime;
    if (v.readyState >= 2 && v.videoWidth) {
      const c = box._frame || el('canvas', 'vid-still');
      const k = Math.min(1, 960 / v.videoWidth);
      c.width = Math.round(v.videoWidth * k);
      c.height = Math.round(v.videoHeight * k);
      c.getContext('2d').drawImage(v, 0, 0, c.width, c.height);
      box._frame = c;
      box.querySelector('.vid-play').before(c);
    }
  }
  box.classList.remove('playing', 'scrubbing');
  box.querySelector('.vid-ctl').remove();
  videoSeen.unobserve(v);
  v.remove();
  v.removeAttribute('src');
  v.removeAttribute('poster');
  v.controls = false;
  delete v.dataset.src;
  v.load();   // lets go of the file and the decoder
  freePlayers.push(v);
  box._idle();
}

// The file this video shows; a new one starts from the beginning.
function noteFile(box, url) {
  if (box._src === url) return;
  box._src = url;
  box._at = null;
  box._frame?.remove();
  box._frame = null;
  box.classList.remove('broken', 'started');
}

export function buildVideo(node, it) {
  const box = el('div', 'vid'), still = el('img', 'vid-still', { alt: '', draggable: false });
  // (stopped: not a drag or a selection)
  const play = el('button', 'vid-play', { type: 'button', title: 'Play', onpointerdown: stopEvent, ondblclick: stopEvent });
  const time = el('span', 'vid-time');
  // The timeline is always there, along the bottom edge; the controls only when pointed at.
  const bar = el('div', 'vid-bar', { tabIndex: 0 });
  bar.setAttribute('role', 'slider');
  bar.setAttribute('aria-label', 'Position in the video');
  const fill = el('i'), tip = el('span', 'vid-tip');   // (put in with the first player)
  box._equip = (must) => {
    if (box._video) return;
    const v = takePlayer(must === true);
    if (v) equipVideo(node, box, v, { play, time, bar, fill, tip });
  };
  // Without a player: the first event gets one, whose own handlers then take over.
  box._idle = () => {
    const first = (k) => (e) => { box._equip(true); if (box._video) k(e); };
    // (not for one that only passes by under the pointer: see `applyView`)
    box.onpointerenter = box.onpointermove = () => { if (!movingTimer) box._equip(); };
    bar.onfocus = () => box._equip();
    play.onclick = first((e) => play.onclick(e));
    bar.onpointerdown = first((e) => bar.onpointerdown(e));
    bar.onkeydown = (e) => { if (/^( |Arrow.*|Home|End)$/.test(e.key)) first((e) => bar.onkeydown(e))(e); };
    bar.onpointerenter = bar.onpointermove = bar.onlostpointercapture = null;
  };
  box._idle();
  box.append(still, play, time, bar);
  return box;
}

function equipVideo(node, box, v, { play, time, bar, fill, tip }) {
  const stop = stopEvent;
  box._video = v;
  players.push(box);
  box.onpointerenter = box.onpointermove = bar.onfocus = null;
  const ctl = el('div', 'vid-ctl'), toggle = el('button', 'vid-btn vid-toggle', { type: 'button' });
  const now = el('span', 'vid-now'), end = el('span', 'vid-now vid-end');
  const showState = () => {
    box.classList.toggle('playing', !v.paused);
    toggle.innerHTML = icon(v.paused ? 'play' : 'pause', 16);
    toggle.title = v.paused ? 'Play' : 'Pause';
  };
  const start = () => {
    lastUsed(box);
    v.muted = !soundOn;
    box.classList.add('started');
    if (wanted == null && v.currentTime < 0.2) v.currentTime = 0;
    // One sound at a time (silent ones may play side by side).
    if (soundOn) for (const o of world.querySelectorAll('video')) if (o !== v) o.muted = true;
    v.play().catch((err) => { if (err.name !== 'AbortError') toast('This browser can’t play that video'); });
  };
  play.onclick = toggle.onclick = (e) => {
    e.stopPropagation();
    if (v.paused) start(); else v.pause();
  };
  const full = el('button', 'vid-btn vid-full', { type: 'button', title: 'Fullscreen', innerHTML: icon('expand', 15), onpointerdown: stop, ondblclick: stop });
  full.onclick = async (e) => {
    e.stopPropagation();
    full.blur();
    // (iPhones only have their own fullscreen player)
    if (v.requestFullscreen) v.requestFullscreen().catch(() => toast('This browser doesn’t allow fullscreen here'));
    else if (v.webkitEnterFullscreen) v.webkitEnterFullscreen();
    else return toast('This browser has no fullscreen');
    if (v.paused) start();
  };
  // The browser's own controls, only in fullscreen.
  v.onfullscreenchange = () => {
    v.controls = document.fullscreenElement === v;
    if (v.controls) v.focus();
  };
  // In fullscreen everything is for the player: the board behind it would take the
  // clicks (they'd select the item instead of playing or pausing), keys and wheel.
  v.onkeydown = v.onpointerdown = v.ondblclick = v.onwheel = stop;

  const length = () => (v.duration && isFinite(v.duration) ? v.duration : state.items.get(node.dataset.id)?.seconds || 0);
  let wanted = box._at ?? null;   // where it's being moved to, until the video is there
  box._wanted = () => wanted;
  const showTime = () => {
    const d = length(), at = wanted ?? (box.classList.contains('started') ? v.currentTime : 0);
    fill.style.width = d ? clamp(at / d, 0, 1) * 100 + '%' : '0';
    // (whole seconds passed, as players count them; the bubble is exact)
    now.textContent = d ? clockTime(Math.floor(at + 0.01)) : '';
    end.textContent = d ? '/ ' + clockTime(d) : '';
    bar.setAttribute('aria-valuemax', d.toFixed(1));
    bar.setAttribute('aria-valuenow', at.toFixed(1));
    bar.setAttribute('aria-valuetext', `${clockTenths(at)} of ${clockTenths(d)}`);
  };
  // One seek at a time, always ending at the last place asked for.
  const seek = () => {
    if (wanted == null || v.seeking) return;
    if (!v.readyState) {   // (nothing is loaded until it's needed)
      if (v.preload !== 'auto') { v.preload = 'auto'; v.load(); }
      return;
    }
    if (Math.abs(v.currentTime - wanted) > 0.01) v.currentTime = wanted;
    else { wanted = null; showTime(); }
  };
  const seekTo = (s) => {
    const d = length();
    if (!d) return;
    box.classList.add('started');
    wanted = clamp(s, 0, Math.max(0, d - 0.05));   // (the very end would loop to the start)
    showTime();
    seek();
  };
  v.onseeked = () => {
    if (wanted != null && Math.abs(v.currentTime - wanted) < 0.05) wanted = null;
    seek();
    showTime();
  };
  const pointed = (e) => {
    const r = bar.getBoundingClientRect();
    return clamp((e.clientX - r.left) / r.width, 0, 1);
  };
  const showTip = (e) => {
    const k = pointed(e);
    tip.style.setProperty('--at', k * 100 + '%');
    tip.textContent = clockTenths(k * length());
  };
  let resume = false;
  bar.onpointerdown = (e) => {
    e.stopPropagation();
    if (e.button) return;
    e.preventDefault();
    bar.setPointerCapture(e.pointerId);
    lastUsed(box);
    resume = !v.paused;
    v.pause();
    box.classList.add('scrubbing');
    showTip(e);
    seekTo(pointed(e) * length());
  };
  bar.onpointerenter = showTip;
  bar.onpointermove = (e) => {
    showTip(e);
    if (!box.classList.contains('scrubbing')) return;
    e.stopPropagation();
    seekTo(pointed(e) * length());
  };
  bar.onlostpointercapture = () => {
    box.classList.remove('scrubbing');
    if (resume) v.play().catch(() => {});
    resume = false;
  };
  bar.onkeydown = (e) => {
    const step = { ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1 }[e.key];
    const at = wanted ?? v.currentTime;
    if (step) seekTo(at + step * (e.shiftKey ? 0.1 : 1));
    else if (e.key === 'Home') seekTo(0);
    else if (e.key === 'End') seekTo(length());
    else if (e.key === ' ') play.click();
    else return;
    e.preventDefault();
    e.stopPropagation();
  };
  ctl.onpointerdown = stop;   // (a press on a button isn't a drag of the item)
  ctl.ondblclick = bar.ondblclick = stop;
  // Smoother than the browser's own few updates a second.
  const tick = () => { showTime(); if (box._video === v && !v.paused && box.isConnected) requestAnimationFrame(tick); };
  v.onplay = () => { showState(); requestAnimationFrame(tick); };
  v.onpause = () => { showState(); showTime(); };
  v.onloadedmetadata = () => { if (v.duration && isFinite(v.duration)) time.textContent = clockTime(v.duration); showTime(); };
  v.onloadeddata = seek;
  box._showTime = showTime;
  box._seekTo = seekTo;   // (search: the moment that matched)
  v.onerror = () => box.classList.add('broken');
  showState();
  ctl.append(toggle, now, end, full);
  if (!fill.isConnected) bar.append(fill, tip);
  play.before(v);
  bar.before(ctl);
  videoSeen.observe(v);
  loadVideo(box, state.items.get(node.dataset.id));
}

export function updateVideo(node, it) {
  const box = node.querySelector('.vid');
  const still = box.querySelector('.vid-still');
  box.style.aspectRatio = it.iw && it.ih ? `${it.iw} / ${it.ih}` : '';
  if (it.seconds) box.querySelector('.vid-time').textContent = clockTime(it.seconds);
  still.hidden = !it.poster;
  if (it.poster) sizeStill(node, it);
  else if (it.frames && !it.frames.length) makeStill(it);   // (else the server is taking its keyframes)
  noteFile(box, imageUrl(it));
  if (box._video) loadVideo(box, it);
}

// The still at the size it's shown at: the small copy unless it's zoomed in.
export function sizeStill(node, it) {
  const still = node.querySelector('img.vid-still');
  if (!still || !it.poster) return;
  const need = it.w * state.view.s * Math.min(window.devicePixelRatio || 1, 2);
  const base = fileUrl(it.poster), had = still._base === base ? still._w : 0;
  const w = need > 480 || (had === 960 && need > 370) ? 960 : 480;
  if (had === w) { still._next = null; return; }
  const src = base + '?w=' + w;
  if (!had) {
    still._base = base; still._w = w; still._next = null; still.src = src;
    // Until it's there nothing of this is shown: what gpu/scene.js drew is still behind it.
    const box = still.parentElement;
    box.classList.add('waiting');
    still.decode().catch(() => {}).then(() => { if (still._base === base) box.classList.remove('waiting'); });
    return;
  }
  if (still._next === src) return;
  still._next = src;
  const next = new Image();   // ready before it's swapped in, so it never goes blank
  next.src = src;
  next.decode().then(() => { if (still._next === src) { still._next = null; still._w = w; still.src = src; } })
    .catch(() => { if (still._next === src) still._next = null; });
}

function loadVideo(box, it) {
  const v = box._video, url = imageUrl(it);
  noteFile(box, url);
  v.style.aspectRatio = it.iw && it.ih ? `${it.iw} / ${it.ih}` : '';
  // (one that was playing before shows the frame it was at instead)
  const poster = it.poster && !box._frame ? fileUrl(it.poster) : '';
  if ((v.getAttribute('poster') || '') !== poster) { if (poster) v.poster = poster; else v.removeAttribute('poster'); }
  if (v.dataset.src !== url) {
    v.dataset.src = url;
    // With a still to show, nothing is downloaded until it's played.
    v.preload = it.poster ? 'none' : 'metadata';
    v.src = url;
  }
  box._showTime();
}

// The server takes stills from the videos it can read (H.264). For others
// (HEVC, AV1), the first browser to show it sends a still, used on the
// board, for previews, and to let AI assistants see it.
// One at a time, with a player of its own.
const stills = new Map();   // url of a video without a still -> its item's id
let stillNow = false;
function makeStill(it) {
  const url = imageUrl(it);
  if (stills.has(url)) return;
  stills.set(url, it.id);
  if (!stillNow) nextStill();
}
async function nextStill() {
  stillNow = true;
  const v = el('video', '', { muted: true, playsInline: true });
  for (const [url, id] of stills) {   // (goes on with those added meanwhile)
    const it = state.items.get(id);
    if (!it || it.poster || imageUrl(it) !== url) { stills.delete(url); continue; }
    try {
      await new Promise((ok, no) => {
        v.onseeked = ok;
        v.onerror = () => no(new Error('broken'));
        v.onloadeddata = () => { v.currentTime = Math.min(0.1, (v.duration || 1) / 2); };
        setTimeout(no, 20000);
        v.preload = 'auto';
        v.src = url;
      });
      const k = Math.min(1, 1280 / Math.max(v.videoWidth, v.videoHeight));
      const c = document.createElement('canvas');
      c.width = Math.round(v.videoWidth * k);
      c.height = Math.round(v.videoHeight * k);
      c.getContext('2d').drawImage(v, 0, 0, c.width, c.height);
      const jpeg = await new Promise((ok) => c.toBlob(ok, 'image/jpeg', 0.86));
      if (jpeg) await request('POST', `/api/items/${encodeURIComponent(id)}/poster`, jpeg);
    } catch (err) {   // (not tried again until the page is reloaded)
      if (err?.message === 'broken') state.nodes.get(id)?.querySelector('.vid')?.classList.add('broken');
    }
  }
  v.onerror = v.onseeked = v.onloadeddata = null;
  v.removeAttribute('src');
  v.load();
  stillNow = false;
}

// Fullscreen keys, and the sound button.
export function install() {
  // Space always plays or pauses a fullscreen video, also when it isn't focused.
  document.addEventListener('keydown', (e) => {
    const v = document.fullscreenElement;
    if (v?.tagName !== 'VIDEO' || e.target === v) return;
    e.stopPropagation();
    if (e.code !== 'Space') return;
    e.preventDefault();
    if (e.repeat) return;
    if (v.paused) v.play().catch(() => {}); else v.pause();
  }, true);
  hooks.itemTools.push((inner, item) => {
    if (item.kind === 'video') {
      inner.append(toolBtn(icon(soundOn ? 'sound' : 'mute', 17), 'Sound', () => {
        soundOn = !soundOn;
        try { localStorage.setItem('sound', soundOn ? '1' : '0'); } catch {}
        for (const x of document.querySelectorAll('.vid-sound')) x.innerHTML = icon(soundOn ? 'sound' : 'mute', 17);
        for (const v of world.querySelectorAll('video')) v.muted = !soundOn || v !== state.nodes.get(item.id)?.querySelector('video');
      }, 'vid-sound'));
    } else if (item.kind === 'image') {
      // What the image is for is the user's choice, every time.
      const b = toolBtn(icon('video', 17), 'Use in a video…', () => {
        const others = gen.mode === 'video' ? gen.refs : [];
        roleMenu(b, { others }, async (role) => {
          const it = state.items.get(item.id);
          if (!it) return;
          await openGen({ mode: 'video', at: besideItem(it.id) || undefined });
          if (gen.mode === 'video' && !$('#gen').hidden) addRefs([refFromItem(it)], role);
        });
      });
      inner.append(b);
    }
  });
}
