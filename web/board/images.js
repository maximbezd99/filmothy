// Images are shown from a copy about as wide as they appear on screen (the
// server makes 480/960/1920 px copies), and switch to a sharper one as you zoom
// in — never back down, so zooming out doesn't reload anything. Downloads that
// fail or stall (flaky mobile connections) are retried.

import { imageUrl } from '../core/api.js';
import { state } from '../core/state.js';
import { pictureHeight } from '../lib/geometry.js';
import { sizeStill } from './video.js';

const IMAGE_SIZES = [480, 960, 1920];
const sizeRank = (s) => (s ? s : Infinity);    // 0 means the original

// Is the item on screen (or close to it)?
function nearScreen(it) {
  const h = pictureHeight(it);
  const x = state.view.x + it.x * state.view.s, y = state.view.y + it.y * state.view.s;
  const pad = 300;
  return x + it.w * state.view.s > -pad && y + h * state.view.s > -pad &&
    x < state.vpRect.width + pad && y < state.vpRect.height + pad;
}

// `slack` > 1 asks "is a smaller copy clearly enough?" — used before stepping
// down, so an image doesn't flip between sizes when the zoom sits at a boundary.
function wantedSize(it, slack = 1) {
  // Off screen: the smallest copy for now; a sharper one loads when it scrolls into view.
  if (!nearScreen(it)) return it.iw > IMAGE_SIZES[0] ? IMAGE_SIZES[0] : 0;
  // Capped at 2x: phones are often 3x, but that extra detail isn't visible on a
  // moving board and costs a lot of memory and download time.
  const need = it.w * state.view.s * Math.min(window.devicePixelRatio || 1, 2) * slack;
  const s = IMAGE_SIZES.find((x) => x >= need);
  return !s || !it.iw || s >= it.iw ? 0 : s;
}

export function sizeImage(node, it, force) {
  const img = node.querySelector('img');
  const sameFile = node.dataset.file === (it.url || it.file);
  const have = +node.dataset.size;
  let want = wantedSize(it);
  // Stepping down: only when the smaller copy is clearly enough.
  if (sameFile && sizeRank(want) < sizeRank(have)) want = wantedSize(it, 1.3);
  if (sameFile && !force && want === have) { img._pending = null; return; }
  const url = imageUrl(it, want);
  const loaded = img.complete && img.naturalWidth > 0;
  if (!sameFile || force || !loaded) {
    // Nothing shown yet (or a different file): load it straight away.
    img._pending = null;
    node.dataset.file = it.url || it.file;
    node.dataset.size = String(want);
    loadImage(img, url);
    return;
  }
  // Showing a picture already: fetch and decode the other size in the
  // background, then swap — so the image never goes blank.
  if (img._pending === url) return;
  img._pending = url;
  const next = new Image();
  next.src = url;
  next.decode().then(() => {
    if (img._pending !== url || !img.isConnected) return;
    img._pending = null;
    img._url = url;
    img._tries = 0;
    img.src = url;                 // already decoded: shows at once
    node.dataset.size = String(want);
  }).catch(() => {
    if (img._pending === url) img._pending = null;   // try again after the next move
  });
}

function loadImage(img, url) {
  img._url = url;
  img._tries = 0;
  img.src = url;
  watchImage(img);
}

// Nothing after 30 s: start the download again.
function watchImage(img) {
  clearTimeout(img._watch);
  img._watch = setTimeout(() => {
    if (img.isConnected && !(img.complete && img.naturalWidth)) retryImage(img);
  }, 30000);
}

export function retryImage(img) {
  clearTimeout(img._watch);
  const n = (img._tries || 0) + 1;
  img._tries = n;
  if (n > 8 || !img.isConnected) { img.classList.add('loaded'); return; }
  const url = img._url;
  setTimeout(() => {
    if (!img.isConnected || img._url !== url) return;
    img.src = url + (url.includes('?') ? '&' : '?') + 'retry=' + n;
    watchImage(img);
  }, Math.min(15000, 500 * 2 ** n));
}

// After zooming in, load sharper copies of the images on screen.
let sizesTimer;
export function queueSizes() {
  clearTimeout(sizesTimer);
  // Once the board has stopped moving: every image gets the size it needs now
  // (sharper on screen when zoomed in, smaller when zoomed out or off screen).
  sizesTimer = setTimeout(() => {
    for (const [id, node] of state.nodes) {
      const it = state.items.get(id);
      if (it?.kind === 'image') sizeImage(node, it);
      else if (it?.kind === 'video') sizeStill(node, it);
    }
  }, 300);
}
