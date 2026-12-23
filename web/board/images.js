// Images, shown from a copy about as wide as they appear on screen; failed downloads are tried again.

import { imageUrl } from '../core/api.js';
import { seenArea } from '../core/screen.js';
import { state } from '../core/state.js';
import { inside, pictureHeight } from '../lib/geometry.js';
import { el } from '../ui/dom.js';
import { kinds } from './kinds.js';

const SIZES = [480, 960, 1920];
const NEAR = 300;           // px around the screen that count as on it
const STALLED = 30000;      // ms
const TRIES = 8;
const rank = (size) => size || Infinity;   // 0: the original

export const image = {
  build() {
    const img = el('img', '', { alt: '', draggable: false });
    img.onload = () => { clearTimeout(img._watch); img.classList.add('loaded'); };
    img.onerror = () => retry(img);
    return img;
  },
  update(node, it) {
    // Its height is right before it has loaded.
    node.querySelector('img').style.aspectRatio = it.iw && it.ih ? `${it.iw} / ${it.ih}` : '';
    size(node, it);
  },
  shown(node, it) {
    if (!node.querySelector('img').naturalWidth) size(node, it, true);
  },
  sharpen: size,
};

let timer;
export function sharpenSoon() {
  clearTimeout(timer);
  timer = setTimeout(() => {
    for (const [id, node] of state.nodes) {
      const it = state.items.get(id);
      if (it) kinds[it.kind].sharpen?.(node, it);
    }
  }, 300);
}

// Pixels a picture `w` board units wide takes. Capped at 2x: phones are often 3x, but that can't
// be seen on a moving board, and costs a lot of memory and download time.
export const pixelsWide = (w) => w * state.view.s * Math.min(window.devicePixelRatio || 1, 2);

function wantedSize(it, slack) {
  const seen = seenArea(), pad = NEAR / state.view.s;
  const near = { x0: seen.x0 - pad, y0: seen.y0 - pad, x1: seen.x1 + pad, y1: seen.y1 + pad };
  if (!inside({ x0: it.x, y0: it.y, x1: it.x + it.w, y1: it.y + pictureHeight(it) }, near)) return it.iw > SIZES[0] ? SIZES[0] : 0;
  const s = SIZES.find((x) => x >= pixelsWide(it.w) * slack);
  return !s || !it.iw || s >= it.iw ? 0 : s;
}

function size(node, it, force) {
  const img = node.querySelector('img'), file = it.url || it.file, sameFile = node.dataset.file === file;
  const have = +node.dataset.size;
  let want = wantedSize(it, 1);
  // With some slack for a smaller one, so that it doesn't flip between two sizes at a boundary.
  if (sameFile && rank(want) < rank(have)) want = wantedSize(it, 1.3);
  if (sameFile && !force && want === have) { img._pending = null; return; }
  const url = imageUrl(it, want);
  if (sameFile && !force && img.complete && img.naturalWidth > 0) return swap(node, img, url, want);
  img._pending = null;
  node.dataset.file = file;
  node.dataset.size = String(want);
  load(img, url);
}

// Fetch and decode another size on the side, then show it: the image never goes blank.
function swap(node, img, url, size) {
  if (img._pending === url) return;
  img._pending = url;
  const next = new Image();
  next.src = url;
  next.decode().then(() => {
    if (img._pending !== url || !img.isConnected) return;
    img._pending = null;
    img._url = url;
    img._tries = 0;
    img.src = url;
    node.dataset.size = String(size);
  }).catch(() => {
    if (img._pending === url) img._pending = null;   // tried again after the next move
  });
}

function load(img, url) {
  img._url = url;
  img._tries = 0;
  img.src = url;
  watch(img);
}

function watch(img) {
  clearTimeout(img._watch);
  img._watch = setTimeout(() => {
    if (img.isConnected && !(img.complete && img.naturalWidth)) retry(img);
  }, STALLED);
}

function retry(img) {
  clearTimeout(img._watch);
  const n = (img._tries || 0) + 1;
  img._tries = n;
  if (n > TRIES || !img.isConnected) { img.classList.add('loaded'); return; }
  const url = img._url;
  setTimeout(() => {
    if (!img.isConnected || img._url !== url) return;
    img.src = url + (url.includes('?') ? '&' : '?') + 'retry=' + n;
    watch(img);
  }, Math.min(15000, 500 * 2 ** n));
}
