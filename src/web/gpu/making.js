// Having cards made: the ones that are missing, those on screen first, a few at a time.

import { seenArea } from '../core/screen.js';
import { boxes, knownHeight, noteHeight } from '../core/space.js';
import { state } from '../core/state.js';
import { inside } from '../lib/geometry.js';
import { coarse } from '../ui/dom.js';
import { CardMaker } from './cards.js';
import { cantBeCard, cardOf, dropGone, makeRoom, nameOf, nearlyFull, noteFailure, putCard, putName } from './deck.js';
import { itemJob, nameFill, nameFont, nameJob, signature } from './jobs.js';
import { surface } from './surface.js';
import { theme } from './theme.js';

const SMALL = 0.25;   // pixels per board unit of the card every item on the page has
const IN_PLACE = new Set(['audio', 'timeline', 'character', 'making']);
const LIMITS = coarse   // see ROOM in deck.js
  ? { pictures: 20e6, near: .8, atOnce: 3, waiting: 4 }
  : { pictures: 150e6, near: 1.6, atOnce: 12, waiting: 80 };
  // bytes of unpacked pictures, how far around the middle of the screen (in screens) cards are
  // sharp, how many are made and how many are waiting at once

let handlers = null;        // { tick, show, redraw }: see startMaking
let page = null, worker = null;
let count = 0;
const asked = new Map();    // number -> { key, ... } of what's being made
const underway = new Set(); // the keys of those: "item|sharp" or "zone|id"
const arrived = [];         // made, not on the graphics card yet

let todo = [];              // [distance, item, k, sharp], the nearest last
let planned = '';           // the view `todo` was made for
let stale = true;           // something on the page changed since
let again = false;          // a card was asked for while an older one of it was being made
let lacking = true;         // some items don't have their small card yet
let lastScale = 0, zoomedAt = 0, zoomTimer = 0;

// `tick()`: come by again with the next frame. `show()`: there's something new to see.
// `redraw()`: which items need an element may have changed.
export async function startMaking(h) {
  handlers = h;
  page = new CardMaker((result, canvas) => {
    if (!surface.lost) take(result, canvas);
    handlers.tick();
  }, LIMITS.pictures);
  worker = await startWorker();
  if (!worker) return;
  worker.onmessage = ({ data }) => { arrived.push(data); refill(); handlers.tick(); };
}

// The worker, if it writes with the same letters as the page.
function startWorker() {
  return new Promise((ok) => {
    let w = null, timer = 0;
    const done = (good) => {
      clearTimeout(timer);
      if (!good) w?.terminate(); else w.onerror = () => {};
      ok(good ? w : null);
    };
    try {
      w = new Worker(new URL('./cards.js', import.meta.url), { type: 'module' });
      const here = page.probe(theme.font);
      w.onerror = () => done(false);
      w.onmessage = ({ data }) => done(Math.abs(data.probe - here) < here * .001);
      w.postMessage({ probe: theme.font, room: LIMITS.pictures });
      timer = setTimeout(() => done(false), 3000);
    } catch { done(false); }
  });
}

export function forgetMaking() {
  asked.clear();
  underway.clear();
  arrived.length = 0;
}

export const markStale = () => { stale = true; };
export const anyArrived = () => arrived.length > 0;
export const makingStats = () => ({ worker: !!worker, making: asked.size, todo: todo.length + arrived.length });
export const heightOfCard = (it) => page.heightOf(itemJob(it, 1, false));

function ask(job, info) {
  job.n = ++count;
  asked.set(job.n, info);
  underway.add(info.key);
  if (worker) worker.postMessage(job); else page.make(job);
}

// Put cards that were made on the graphics card: 3 ms of them per frame.
export function takeArrived() {
  const t0 = performance.now();
  while (arrived.length) {
    const r = arrived.shift();
    take(r, r.bitmap);
    r.bitmap?.close();
    if (performance.now() - t0 > 3) break;
  }
}

function take(result, picture) {
  const info = asked.get(result.n);
  asked.delete(result.n);
  if (!info) return;
  underway.delete(info.key);
  if (info.zone) takeName(info, result, picture); else takeCard(info, result, picture);
}

function takeName({ zone, look }, result, picture) {
  if (result.failed) return;
  putName(zone.id, { tex: surface.gpu.upload(picture, result.w, result.h), w: result.w, h: result.h, look });
  handlers.show();
}

function takeCard({ it: { id }, sharp, sig, want, x, y }, result, picture) {
  const it = state.items.get(id);
  if (!it) return;
  if (result.failed) {
    noteFailure(sig);
    if (cantBeCard(it)) handlers.redraw();
    return;
  }
  const { w, h, k, px, py } = result;
  putCard(id, sharp, { tex: surface.gpu.upload(picture, w, h), w, h, k, want, px, py, x, y, sig });
  if (inside(boxes.get(id), seenArea())) handlers.show();
  if (sig !== signature(it)) return;
  const known = knownHeight(it);
  if (known == null || Math.abs(known - result.height) > .6) noteHeight(it, result.height);
  if (sharp && state.nodes.get(id)?._leaving) handlers.redraw();
}

// A zone's name, as wide as fits on its zone (`width`: of that, on screen), or undefined till it's made.
export function zoneName(zone, width) {
  zone.nameWidth ??= widthOfName(zone);
  const max = Math.round(Math.min(zone.nameWidth, Math.max(90, width)));
  const look = [zone.name, zone.skip, max, nameFill(zone.color), zone.ink, surface.dpr].join('|');
  const made = nameOf(zone.id), key = 'zone|' + zone.id;
  if (made?.look !== look && !underway.has(key)) ask(nameJob(zone, max, surface.dpr), { zone, look, key });
  return made;
}

let ruler = null;
function widthOfName(zone) {
  ruler ||= document.createElement('canvas').getContext('2d');
  ruler.font = nameFont();
  return Math.ceil(ruler.measureText(zone.name).width) + 23 + (zone.skip ? 20 : 0);
}

export function plan() {
  if (!state.board || surface.lost || !surface.w) return;
  const { x, y, s } = state.view, now = performance.now();
  if (s !== lastScale) { lastScale = s; zoomedAt = now; }
  const zooming = now - zoomedAt < 160 || state.drag?.type === 'pinch';
  const key = [s, Math.round(x / 100), Math.round(y / 100), surface.dpr, zooming].join();
  if (stale || key !== planned) {
    const all = stale;
    stale = false;
    planned = key;
    look(all, zooming);
  }
  refill();
  if (!todo.length && again && !asked.size) { again = false; stale = true; handlers.tick(); }
  if (zooming && !zoomTimer) zoomTimer = setTimeout(() => { zoomTimer = 0; handlers.tick(); }, 170);
}

function refill() {
  const atOnce = worker ? LIMITS.atOnce : 2;
  while (todo.length && asked.size - arrived.length < atOnce && arrived.length < LIMITS.waiting) {
    const [, it, k, sharp] = todo.pop(), key = it.id + '|' + sharp;
    if (state.items.get(it.id) !== it) continue;
    if (underway.has(key)) { again = true; continue; }
    ask(itemJob(it, k, sharp), { it, sharp, sig: signature(it), want: k, x: it.x, y: it.y, key });
  }
}

function look(all, zooming) {
  const near = nearlyFull() ? .55 : LIMITS.near, k = state.view.s * surface.dpr, away = distance(seenArea());
  todo = [];
  if (all) { dropGone(); lacking = true; }
  let some = false;
  for (const it of state.items.values()) {
    const b = boxes.get(it.id);
    if (!b || cantBeDrawn(it)) continue;
    const c = cardOf(it.id), far = away(b);
    if (!all && far >= near && !(lacking && !c?.small)) continue;
    const sig = signature(it);
    if (c?.small?.sig !== sig) { some = true; todo.push([far + (c?.big?.sig === sig ? 2 : .4), it, SMALL, false]); }
    if (far < near && wantsSharp(it, c?.big, sig, k, zooming ? far : null)) todo.push([far, it, k, true]);
  }
  if (lacking && !some) lacking = false;
  todo.sort((a, b) => b[0] - a[0]);
  makeRoom();
}

function distance(seen) {
  const w = seen.x1 - seen.x0, h = seen.y1 - seen.y0, cx = seen.x0 + w / 2, cy = seen.y0 + h / 2;
  return (b) => Math.max((b.x0 - cx) / w, (cx - b.x1) / w, (b.y0 - cy) / h, (cy - b.y1) / h, 0);
}

// Whether an item's sharp card `t` isn't right for `k`. While zooming (`far`: not null) only what
// would look really coarse is made, on phones nothing: it will be another size at once.
function wantsSharp(it, t, sig, k, far) {
  const right = t && t.sig === sig;
  if (far == null) return !(right && t.x === it.x && t.y === it.y && t.want === k);
  return !coarse && far < .5 && !(right && t.k > k * .55) && !(SMALL > k * .55);
}

// Shown by its element instead: moving pictures, what's on another site, videos without a still
// yet (their element makes one), and the kinds that are used in place.
export function cantBeDrawn(it) {
  if (it.kind === 'image') return !it.file || /\.gif$/i.test(it.file) || cantBeCard(it);
  if (it.kind === 'video') return !it.poster;
  return IN_PLACE.has(it.kind);
}
