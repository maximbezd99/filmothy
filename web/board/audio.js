// Sounds on the board: a card with the sound's waveform, its name and length, and a
// play button. The player (an <audio>) is made when it's first played.

import { clockTime } from '../lib/format.js';
import { el, stopEvent } from '../ui/dom.js';
import { icon } from '../ui/icons.js';

let playing = null;   // the <audio> playing now: one at a time

export function buildAudio(node, it) {
  const box = el('div', 'aud');
  const play = el('button', 'aud-play', { type: 'button', title: 'Play', innerHTML: icon('play', 18), onpointerdown: stopEvent, ondblclick: stopEvent });
  const name = el('div', 'aud-name');
  const time = el('div', 'aud-time');
  const wave = el('div', 'aud-wave');
  const head = el('div', 'aud-fill');
  wave.append(head);
  // Clicking the waveform plays from there.
  wave.onpointerdown = (e) => {
    e.stopPropagation();
    const r = wave.getBoundingClientRect();
    const a = player(box);
    const at = Math.max(0, Math.min(1, (e.clientX - r.left) / r.width));
    const go = () => { a.currentTime = at * (a.duration || 0); if (a.paused) toggle(box); };
    if (a.readyState >= 1) go(); else a.addEventListener('loadedmetadata', go, { once: true });
  };
  play.onclick = (e) => { e.stopPropagation(); toggle(box); };
  box.append(play, el('div', 'aud-text', ''), wave);
  box.querySelector('.aud-text').append(name, time);
  box._parts = { play, name, time, wave, head };
  return box;
}

function player(box) {
  if (box._audio) return box._audio;
  const a = box._audio = el('audio', '', { preload: 'auto', src: box._src });
  const { play, head, time } = box._parts;
  a.onplay = () => { play.innerHTML = icon('pause', 18); play.title = 'Pause'; tick(); };
  a.onpause = a.onended = () => { play.innerHTML = icon('play', 18); play.title = 'Play'; };
  const tick = () => {
    head.style.width = (a.duration ? (a.currentTime / a.duration) * 100 : 0) + '%';
    time.textContent = clockTime(a.currentTime) + ' / ' + clockTime(a.duration || box._seconds || 0);
    if (!a.paused) requestAnimationFrame(tick);
  };
  return a;
}

function toggle(box) {
  const a = player(box);
  if (a.paused) {
    if (playing && playing !== a) playing.pause();
    playing = a;
    a.play().catch(() => {});
  } else a.pause();
}

export function updateAudio(node, it) {
  const box = node.querySelector('.aud');
  const { name, time, wave } = box._parts;
  const file = (it.file || '').split('/').pop().replace(/\.[^.]+$/, '');
  name.textContent = it.caption || file;
  box._seconds = it.seconds;
  if (!box._audio || box._audio.paused) time.textContent = it.seconds ? clockTime(it.seconds) : '';
  if (box._src !== it.url) {
    box._src = it.url;
    if (box._audio) { box._audio.pause(); box._audio.src = it.url; }
  }
  const sig = (it.wave || []).join();
  if (wave._sig !== sig) {
    wave._sig = sig;
    for (const b of wave.querySelectorAll('i')) b.remove();
    for (const v of it.wave || []) {
      const bar = el('i');
      bar.style.height = Math.max(4, (v / 255) * 100) + '%';
      wave.append(bar);
    }
    wave.classList.toggle('empty', !it.wave);
  }
}
