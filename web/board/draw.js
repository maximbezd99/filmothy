// What's drawn: every item's place on the page (a grid of cells finds the ones in an
// area fast), and elements for the few items that need one. The graphics card
// (gpu/scene.js) draws everything else.

import { hooks } from '../core/hooks.js';
import { state, testing } from '../core/state.js';
import { scene } from '../gpu/scene.js';
import { inside, linesOf, pictureHeight, roughHeight, words } from '../lib/geometry.js';
import { $, el, world } from '../ui/dom.js';
import { lbMenu } from '../ui/popover.js';
import { retryImage, sizeImage } from './images.js';
import { onPage } from './open.js';
import { pinchedOn } from './pointer.js';
import { equip, queueToolsFit } from './select.js';
import { buildVideo, updateVideo } from './video.js';
import { buildAudio, updateAudio } from './audio.js';
import { buildTimeline, updateTimeline } from '../timeline/item.js';
import { boundsChanged } from './view.js';

export function maxZ() {
  let z = 0;
  for (const it of state.items.values()) z = Math.max(z, it.z || 0);
  return z;
}

export function updateEmpty() {
  $('#empty-hint').hidden = state.items.size > 0 || world.children.length > 0;
}

// ---------- rendering items ----------

// An item is new or has changed: show it, if it's on this page.
export function upsert(it) {
  state.all.set(it.id, it);
  // Not on the page being shown (e.g. moved to another page): take it off screen.
  if (!onPage(it)) {
    if (state.items.has(it.id)) removeNode(it.id);
    return null;
  }
  state.items.set(it.id, it);
  place(it);
  const node = state.nodes.get(it.id);
  if (node) paint(node, it);
  else if (scene.needs(it)) queueDraw();
  scene.changed();
}

// Make an item's element look like the item.
export function paint(node, it) {
  // Unchanged since it was last drawn: leave the page alone. Rewriting
  // identical text still makes the browser lay out and redraw it.
  const sig = JSON.stringify(it) + (it.id === state.selectedId);
  if (node._sig === sig) return;
  node._sig = sig;
  node.style.left = it.x + 'px';
  node.style.top = it.y + 'px';
  node.style.width = it.w + 'px';
  if (it.kind === 'video') node.style.setProperty('--vw', it.w + 'px');
  node.style.zIndex = it.z || 0;
  if (it.kind === 'text') {
    const t = node.querySelector('.text');
    if (t !== state.editing && t.textContent !== (it.text || '')) t.textContent = it.text || '';
    t.style.fontSize = (it.font || 28) + 'px';
  } else {
    if (it.kind === 'image') {
      // Reserve the right height before the image has loaded.
      node.querySelector('img').style.aspectRatio = it.iw && it.ih ? `${it.iw} / ${it.ih}` : '';
      sizeImage(node, it);
    } else if (it.kind === 'audio') updateAudio(node, it);
    else if (it.kind === 'timeline') updateTimeline(node, it);
    else updateVideo(node, it);
    const cap = node.querySelector('.caption');
    if (cap !== state.editing && cap.textContent !== (it.caption || '')) cap.textContent = it.caption || '';
  }
  node.classList.toggle('selected', it.id === state.selectedId);
  if (it.id === state.selectedId) { equip(node, it); queueToolsFit(); }
  for (const f of hooks.itemRender) f(node, it);
  // Being edited: some of it wasn't written, so draw it again next time.
  if (state.editing && node.contains(state.editing)) node._sig = null;
}

// ---------- what's drawn ----------
// The graphics card draws the items (gpu/scene.js); only the few that need an element
// are in the document. `boxes` knows where every item is without asking the browser,
// and a coarse grid of cells finds the ones in an area without going through all.

export const boxes = new Map();      // id -> { x0, y0, x1, y1, cells }
const cells = new Map();      // "column,row" -> ids of the items that touch it
const CELL = 1600;
export const measured = new Map();   // id -> { h, w, font, text }: heights as last seen drawn
export const order = new Map();      // id -> its place among items that lie equally high
let orderNext = 0;
export let drawnArea = null;         // the part of the board that counts as near the screen (a box)
export const spare = new Map();      // id -> element of an item that was drawn recently
const SPARES = 250;

export function resetDrawn() {
  for (const id of [...state.nodes.keys()]) undraw(id);
  for (const m of [boxes, cells, measured, order, spare]) m.clear();
  drawnArea = null;
  state.hovered = null;
  boundsChanged();
}

// An item's height: as it was when last drawn, or else a good guess.
function heightOf(it) {
  const m = measured.get(it.id);
  if (m && m.w === it.w && m.font === it.font && m.text === words(it)) return m.h;
  return it.kind === 'text' ? roughHeight(it) : pictureHeight(it) + (it.caption ? 10 + linesOf(it.caption, 13, it.w) * 18.85 : 0);
}

// Note where an item is (call it whenever that changes).
export function place(it) {
  if (!order.has(it.id)) order.set(it.id, orderNext++);
  const old = boxes.get(it.id);
  const b = { x0: it.x, y0: it.y, x1: it.x + it.w, y1: it.y + heightOf(it) };
  if (old && old.x0 === b.x0 && old.y0 === b.y0 && old.x1 === b.x1 && old.y1 === b.y1) return;
  boundsChanged();
  b.cells = cellsOf(b);
  if (old && old.cells.join() !== b.cells.join()) forgetCells(it.id, old);
  for (const c of b.cells) {
    if (!cells.has(c)) cells.set(c, new Set());
    cells.get(c).add(it.id);
  }
  boxes.set(it.id, b);
  scene.dirty();
}
function cellsOf(b) {
  const out = [], at = (v) => Math.floor(v / CELL);
  for (let i = at(b.x0); i <= at(b.x1); i++) for (let j = at(b.y0); j <= at(b.y1); j++) out.push(i + ',' + j);
  return out;
}
function forgetCells(id, b) {
  for (const c of b.cells) {
    const ids = cells.get(c);
    ids?.delete(id);
    if (ids && !ids.size) cells.delete(c);
  }
}

// Drawn wherever they are: what the user is busy with.
function keptDrawn() {
  const full = document.fullscreenElement?.closest?.('.item')?.dataset.id;
  const kept = [state.selectedId, state.drag?.id, state.editing?.closest('.item')?.dataset.id, lbMenu?.itemId, full, pinchedOn].filter((id) => id && state.items.has(id));
  if (!testing.allElements) return kept;
  return [...new Set([...kept, ...[...state.items.keys()].filter((i) => inside(boxes.get(i), drawnArea))])];
}

// The item that's on top at a place on the board, if any.
export function itemAt(p) {
  let top = null;
  const point = { x0: p.x, y0: p.y, x1: p.x, y1: p.y };
  for (const id of cells.get(cellsOf(point)[0]) || []) {
    const b = boxes.get(id);
    if (b && p.x >= b.x0 && p.x <= b.x1 && p.y >= b.y0 && p.y <= b.y1 && (!top || isAbove(state.items.get(id), top))) top = state.items.get(id);
  }
  return top?.id || null;
}
const isAbove = (a, b) => ((a.z || 0) - (b.z || 0) || order.get(a.id) - order.get(b.id)) > 0;


// Keep elements for just the items that need one. Most only carry buttons, tags and
// the like, over the item's card (class `card`); `_real` ones show the item itself.
// Does nothing until the view gets near the edge of `drawnArea`, unless asked to (`again`).
export function draw(again) {
  const { width, height } = state.vpRect;
  if (!state.board || !width || !height) return false;
  const x0 = -state.view.x / state.view.s, y0 = -state.view.y / state.view.s;
  const see = { x0, y0, x1: x0 + width / state.view.s, y1: y0 + height / state.view.s };
  const a = drawnArea;
  if (a && !again && see.x0 >= a.x0 && see.y0 >= a.y0 && see.x1 <= a.x1 && see.y1 <= a.y1
    && a.x1 - a.x0 < (see.x1 - see.x0) * 4) return false;   // (zoomed in a lot: less is needed now)
  const px = (see.x1 - see.x0) * 0.5, py = (see.y1 - see.y0) * 0.6;
  drawnArea = { x0: see.x0 - px, y0: see.y0 - py, x1: see.x1 + px, y1: see.y1 + py };

  const want = new Set(keptDrawn()), real = new Set();
  if (state.hovered && state.items.has(state.hovered)) want.add(state.hovered);
  for (const c of cellsOf(drawnArea)) {
    for (const id of cells.get(c) || []) if (scene.needs(state.items.get(id)) && inside(boxes.get(id), drawnArea)) real.add(id);
  }
  // A video that was started stays as it is; a used one has its player.
  for (const [id, n] of state.nodes) if (n._kind === 'video' && n.querySelector('.vid.started') && inside(boxes.get(id), drawnArea)) real.add(id);
  for (const id of want) if (state.items.get(id).kind === 'video' || !scene.has(id)) real.add(id);
  const edited = state.editing?.closest('.item')?.dataset.id;
  if (edited && state.items.has(edited)) real.add(edited);
  if (state.drag?.type === 'resize' && state.drag.moved) real.add(state.drag.id);
  // One that just changed stays until its card looks the same.
  for (const [id, n] of state.nodes) {
    n._leaving = n._real && !real.has(id) && state.items.has(id) && inside(boxes.get(id), drawnArea) && !scene.fresh(state.items.get(id));
    if (n._leaving) real.add(id);
  }
  // Elements are in front of all cards, so what lies on a real one has to be one too.
  const lying = [...real];
  while (lying.length && real.size < 60) {
    const id = lying.pop(), b = boxes.get(id);
    for (const c of b?.cells || []) for (const o of cells.get(c)) {
      if (!real.has(o) && inside(boxes.get(o), b) && isAbove(state.items.get(o), state.items.get(id))) { real.add(o); lying.push(o); }
    }
  }
  for (const id of real) want.add(id);
  for (const id of [...state.nodes.keys()]) if (!want.has(id)) undraw(id);
  for (const id of want) {
    const node = state.nodes.get(id) || drawItem(id);
    node._real = real.has(id);
    node.classList.toggle('card', !node._real);
  }
  scene.render();   // (now: together with the elements)
  return true;
}
let drawQueued = false;
export function queueDraw() {
  if (drawQueued) return;
  drawQueued = true;
  requestAnimationFrame(() => { drawQueued = false; draw(true); });
}

export function drawItem(id) {
  const it = state.items.get(id), kept = spare.get(id);
  const node = kept?._kind === it.kind ? kept : buildNode(it);
  spare.delete(id);
  state.nodes.set(id, node);
  node._sig = null;
  node._real = false;
  node.classList.add('card');
  paint(node, it);
  const img = kept && it.kind === 'image' && node.querySelector('img');
  if (img && !img.naturalWidth) sizeImage(node, it, true);   // it hadn't loaded: start again
  // Items that lie equally high cover each other in the order of the document.
  const n = order.get(id);
  node._order = n;
  let next = world.lastElementChild, before = null;
  while (next && !(next._order < n)) { before = next; next = next.previousElementSibling; }
  world.insertBefore(node, before);
  heights.observe(node);
  return node;
}

function undraw(id) {
  const node = state.nodes.get(id);
  heights.unobserve(node);
  node.querySelector('video')?.pause();
  node.remove();
  state.nodes.delete(id);
  // Kept for a while: coming back to it is then instant, and a video is still where it was.
  spare.set(id, node);
  if (spare.size > SPARES) spare.delete(spare.keys().next().value);
}

// The browser tells the height of what's drawn, whenever it changes.
const heights = new ResizeObserver((seen) => {
  for (const { target, contentRect } of seen) {
    const it = state.items.get(target.dataset.id);
    if (!it || !contentRect.height || state.nodes.get(it.id) !== target) continue;
    measured.set(it.id, { h: contentRect.height, w: it.w, font: it.font, text: words(it) });
    place(it);
  }
});

function buildNode(it) {
  const node = el('div', 'item ' + it.kind);
  node.dataset.id = it.id;
  node._kind = it.kind;
  if (it.kind === 'image') {
    const img = el('img', '', { alt: '', draggable: false, onload: () => { clearTimeout(img._watch); img.classList.add('loaded'); }, onerror: () => retryImage(img) });
    node.append(img, el('div', 'caption'));
  } else if (it.kind === 'video') {
    node.append(buildVideo(node, it), el('div', 'caption'));
  } else if (it.kind === 'audio') {
    node.append(buildAudio(node, it), el('div', 'caption'));
  } else if (it.kind === 'timeline') {
    node.append(buildTimeline(node, it), el('div', 'caption'));
  } else {
    node.append(el('div', 'text'));
  }
  return node;
}

// Take an item off the page.
export function removeNode(id) {
  boundsChanged();
  if (state.nodes.has(id)) undraw(id);
  if (boxes.has(id)) forgetCells(id, boxes.get(id));
  for (const m of [spare, boxes, measured, state.items]) m.delete(id);
  if (state.selectedId === id) state.selectedId = null;
  if (state.hovered === id) state.hovered = null;
  scene.changed();
  updateEmpty();
}

// Board point to the right of an item, for a new image next to it.
export function besideItem(id) {
  const it = state.items.get(id);
  if (!it) return null;
  const h = it.kind === 'text' ? heightOf(it) : pictureHeight(it);
  return { x: it.x + it.w + 40 + 160, y: it.y + h / 2 };
}
