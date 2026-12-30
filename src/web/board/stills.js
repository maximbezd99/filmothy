// The stills videos are shown by, made here for those the server can't read.

import { fileUrl, imageUrl, itemUrl, reach, request } from '../core/api.js';
import { state } from '../core/state.js';
import { el } from '../ui/dom.js';
import { pixelsWide } from './images.js';

export function sizeStill(node, it) {
  const still = node.querySelector('img.vid-still');
  if (!still || !it.poster) return;
  const need = pixelsWide(it.w), base = fileUrl(it.poster), had = still._base === base ? still._w : 0;
  const w = need > 480 || (had === 960 && need > 370) ? 960 : 480;
  if (had === w) { still._next = null; return; }
  if (had) return swap(still, base, w);
  Object.assign(still, { _base: base, _w: w, _next: null, src: `${base}?w=${w}` });
  // Until it's there, the card that gpu/scene.js drew is still seen behind it.
  const box = still.parentElement;
  box.classList.add('waiting');
  still.decode().catch(() => {}).then(() => { if (still._base === base) box.classList.remove('waiting'); });
}

function swap(still, base, w) {
  const src = `${base}?w=${w}`;
  if (still._next === src) return;
  still._next = src;
  const next = new Image();
  next.src = src;
  next.decode()
    .then(() => { if (still._next === src) Object.assign(still, { _next: null, _w: w, src }); })
    .catch(() => { if (still._next === src) still._next = null; });
}

export function drawFrame(canvas, video, scale) {
  canvas.width = Math.round(video.videoWidth * scale);
  canvas.height = Math.round(video.videoHeight * scale);
  canvas.getContext('2d').drawImage(video, 0, 0, canvas.width, canvas.height);
}

// The server takes stills from the videos it can read (H.264). For others (HEVC, AV1) the first
// browser to show it sends one, for the board, previews and AI assistants. One at a time.
const wanted = new Map();   // url of a video without a still -> its item's id
let making = false;

export function makeStill(it) {
  const url = imageUrl(it);
  if (wanted.has(url)) return;
  wanted.set(url, it.id);
  if (!making) makeStills();
}

async function makeStills() {
  making = true;
  const v = el('video', '', { muted: true, playsInline: true });
  for (const [url, id] of wanted) {
    const it = state.items.get(id);
    if (!it || it.poster || imageUrl(it) !== url) { wanted.delete(url); continue; }
    try {
      await sendStill(v, url, id);
    } catch (err) {   // stays in `wanted`: not tried again until the page is reloaded
      if (err?.message === 'broken') state.nodes.get(id)?.querySelector('.vid')?.classList.add('broken');
    }
  }
  v.onerror = v.onseeked = v.onloadeddata = null;
  v.removeAttribute('src');
  v.load();
  making = false;
}

async function sendStill(v, url, id) {
  await new Promise((ok, no) => {
    v.onseeked = ok;
    v.onerror = async () => no(new Error(await reach(url) === 206 ? 'broken' : 'not there'));
    v.onloadeddata = () => { v.currentTime = Math.min(0.1, (v.duration || 1) / 2); };
    setTimeout(no, 20000);
    v.preload = 'auto';
    v.src = url;
  });
  const canvas = el('canvas');
  drawFrame(canvas, v, Math.min(1, 1280 / Math.max(v.videoWidth, v.videoHeight)));
  const jpeg = await new Promise((ok) => canvas.toBlob(ok, 'image/jpeg', 0.86));
  if (jpeg) await request('POST', itemUrl(id) + '/poster', jpeg);
}
