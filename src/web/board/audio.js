// Sounds: a waveform, a name and length, and a player that's made when it's first played.

import { clockTime } from '../lib/format.js';
import { clamp } from '../lib/geometry.js';
import { fileStem } from '../lib/item.js';
import { el, stopEvent } from '../ui/dom.js';
import { icon } from '../ui/icons.js';

let playing = null;

export const audio = {
  build() {
    const box = el('div', 'aud'), text = el('div', 'aud-text');
    const play = el('button', 'aud-play', {
      type: 'button', title: 'Play', innerHTML: icon('play', 18), onpointerdown: stopEvent, ondblclick: stopEvent,
      onclick: (e) => { e.stopPropagation(); toggle(box); },
    });
    const name = el('div', 'aud-name'), time = el('div', 'aud-time');
    const wave = el('div', 'aud-wave'), head = el('div', 'aud-fill');
    wave.append(head);
    wave.onpointerdown = (e) => { e.stopPropagation(); playFrom(box, wave, e.clientX); };
    text.append(name, time);
    box.append(play, text, wave);
    box._parts = { play, name, time, wave, head };
    return box;
  },

  update(node, it) {
    const box = node.querySelector('.aud'), { name, time, wave } = box._parts;
    name.textContent = it.caption || fileStem(it.file);
    box._seconds = it.seconds;
    if (!box._audio || box._audio.paused) time.textContent = it.seconds ? clockTime(it.seconds) : '';
    if (box._src !== it.url) {
      box._src = it.url;
      if (box._audio) { box._audio.pause(); box._audio.src = it.url; }
    }
    drawWave(wave, it.wave);
  },
};

function drawWave(wave, heights) {
  const sig = (heights || []).join();
  if (wave._sig === sig) return;
  wave._sig = sig;
  for (const b of wave.querySelectorAll('i')) b.remove();
  for (const v of heights || []) {
    const bar = el('i');
    bar.style.height = Math.max(4, (v / 255) * 100) + '%';
    wave.append(bar);
  }
  wave.classList.toggle('empty', !heights);
}

function player(box) {
  if (box._audio) return box._audio;
  const a = box._audio = el('audio', '', { preload: 'auto', src: box._src });
  const { play, head, time } = box._parts;
  const tick = () => {
    head.style.width = (a.duration ? (a.currentTime / a.duration) * 100 : 0) + '%';
    time.textContent = clockTime(a.currentTime) + ' / ' + clockTime(a.duration || box._seconds || 0);
    if (!a.paused) requestAnimationFrame(tick);
  };
  a.onplay = () => { play.innerHTML = icon('pause', 18); play.title = 'Pause'; tick(); };
  a.onpause = a.onended = () => { play.innerHTML = icon('play', 18); play.title = 'Play'; };
  return a;
}

function playFrom(box, wave, clientX) {
  const r = wave.getBoundingClientRect(), at = clamp((clientX - r.left) / r.width, 0, 1), a = player(box);
  const go = () => { a.currentTime = at * (a.duration || 0); if (a.paused) toggle(box); };
  if (a.readyState >= 1) go(); else a.addEventListener('loadedmetadata', go, { once: true });
}

function toggle(box) {
  const a = player(box);
  if (!a.paused) return a.pause();
  if (playing && playing !== a) playing.pause();
  playing = a;
  a.play().catch(() => {});
}
