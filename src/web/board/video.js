// Videos: each is its still until it's pointed at, selected or played; only then it gets a player.

import { fileUrl, imageUrl } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { state } from '../core/state.js';
import { clockTime } from '../lib/format.js';
import { el, stopEvent, world } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { toolBtn } from './select.js';
import { makeStill, sizeStill } from './stills.js';
import { playerFor, sound } from './video-player.js';

export const video = {
  build(node) {
    const box = el('div', 'vid'), still = el('img', 'vid-still', { alt: '', draggable: false });
    const play = el('button', 'vid-play', { type: 'button', title: 'Play', onpointerdown: stopEvent, ondblclick: stopEvent });
    const time = el('span', 'vid-time'), bar = el('div', 'vid-bar', { tabIndex: 0 });
    bar.setAttribute('role', 'slider');
    bar.setAttribute('aria-label', 'Position in the video');
    box._parts = { node, play, time, bar, fill: el('i'), tip: el('span', 'vid-tip') };
    awaitUse(box);
    box.append(still, play, time, bar);
    return box;
  },

  update(node, it) {
    const box = node.querySelector('.vid');
    box.style.aspectRatio = it.iw && it.ih ? `${it.iw} / ${it.ih}` : '';
    if (it.seconds) box._parts.time.textContent = clockTime(it.seconds);
    box.querySelector('.vid-still').hidden = !it.poster;
    if (it.poster) sizeStill(node, it);
    else if (it.frames && !it.frames.length) makeStill(it);   // with frames, the server is taking one
    noteFile(box, imageUrl(it));
    if (box._player) load(box, it);
  },

  sharpen: sizeStill,
  use: (node) => equip(node.querySelector('.vid')),
  used: (node) => !!node.querySelector('.vid.started'),
  ownElement: true,
};

// Without a player: the first event gets one, whose own handlers then take over.
function awaitUse(box) {
  const { play, bar } = box._parts;
  const first = (handle) => (e) => { equip(box, true); if (box._player) handle(e); };
  box.onpointerenter = box.onpointermove = () => { if (!state.moving) equip(box); };
  bar.onfocus = () => equip(box);
  play.onclick = first((e) => play.onclick(e));
  bar.onpointerdown = first((e) => bar.onpointerdown(e));
  bar.onkeydown = (e) => { if (/^( |Arrow.*|Home|End)$/.test(e.key)) first(() => bar.onkeydown(e))(e); };
  bar.onpointerenter = bar.onpointermove = bar.onlostpointercapture = null;
}

// Give it a player. `must`: also if that takes one that's playing.
function equip(box, must = false) {
  if (box._player || !playerFor(box, must, awaitUse)) return;
  load(box, state.items.get(box._parts.node.dataset.id));
}

function noteFile(box, url) {
  if (box._src === url) return;
  box._src = url;
  box._at = null;
  box._frame?.remove();
  box._frame = null;
  box.classList.remove('broken', 'started');
}

function load(box, it) {
  const v = box._player.video, url = imageUrl(it);
  noteFile(box, url);
  v.style.aspectRatio = it.iw && it.ih ? `${it.iw} / ${it.ih}` : '';
  const poster = it.poster && !box._frame ? fileUrl(it.poster) : '';
  if ((v.getAttribute('poster') || '') !== poster) { if (poster) v.poster = poster; else v.removeAttribute('poster'); }
  if (v.dataset.src !== url) {
    v.dataset.src = url;
    v.preload = it.poster ? 'none' : 'metadata';   // with a still to show, nothing is downloaded until it's played
    v.src = url;
    box._player.loading.fresh();
  }
  box._player.showTime();
}

export function showMoment(node, seconds) {
  const box = node?.querySelector('.vid');
  if (!box) return;
  equip(box, true);
  box._player?.seekTo(seconds);
}

function soundTool(inner, item) {
  if (item.kind !== 'video') return;
  const look = () => icon(sound.on ? 'sound' : 'mute', 17);
  inner.append(toolBtn(look(), 'Sound', () => {
    sound.set(!sound.on);
    for (const b of document.querySelectorAll('.vid-sound')) b.innerHTML = look();
    const its = state.nodes.get(item.id)?.querySelector('video');
    for (const v of world.querySelectorAll('video')) v.muted = !sound.on || v !== its;
  }, 'vid-sound'));
}

// Space plays or pauses a fullscreen video, also when it isn't focused.
function fullscreenKeys(e) {
  const v = document.fullscreenElement;
  if (v?.tagName !== 'VIDEO' || e.target === v) return;
  e.stopPropagation();
  if (e.code !== 'Space') return;
  e.preventDefault();
  if (e.repeat) return;
  if (v.paused) v.play().catch(() => {}); else v.pause();
}

export function install() {
  document.addEventListener('keydown', fullscreenKeys, true);
  hooks.itemTools.push(soundTool);
}
