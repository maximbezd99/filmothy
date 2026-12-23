// Where every item lies on the page, without asking the browser; a coarse grid of cells finds those in an area.

import { inside, linesOf, pictureHeight, roughHeight } from '../lib/geometry.js';
import { words } from '../lib/item.js';
import { hooks } from './hooks.js';
import { state } from './state.js';

const CELL = 1600;

export const boxes = new Map();   // id -> { x0, y0, x1, y1, cells }
const cells = new Map();          // "column,row" -> ids of the items that touch it
const measured = new Map();       // id -> { h, w, font, text }: heights as last seen drawn
const order = new Map();          // id -> its place among items that lie equally high
let orderNext = 0;
let bounds;                       // of all content; undefined: to be worked out again

export function clearSpace() {
  for (const m of [boxes, cells, measured, order]) m.clear();
  boundsChanged();
}

// Its height as last seen drawn, if it still looks the same.
export function knownHeight(it) {
  const m = measured.get(it.id);
  return m && m.w === it.w && m.font === it.font && m.text === words(it) ? m.h : null;
}

export function noteHeight(it, h) {
  measured.set(it.id, { h, w: it.w, font: it.font, text: words(it) });
  place(it);
}

function heightOf(it) {
  const known = knownHeight(it);
  if (known != null) return known;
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
  for (const f of hooks.itemPlaced) f();
}

export function forgetPlace(id) {
  boundsChanged();
  if (boxes.has(id)) forgetCells(id, boxes.get(id));
  boxes.delete(id);
  measured.delete(id);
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

// The ids of the items that overlap an area; some more than once.
export function* itemsNear(area) {
  for (const c of area.cells || cellsOf(area)) for (const id of cells.get(c) || []) if (inside(boxes.get(id), area)) yield id;
}

export function itemAt(p) {
  let top = null;
  for (const id of cells.get(cellsOf({ x0: p.x, y0: p.y, x1: p.x, y1: p.y })[0]) || []) {
    const b = boxes.get(id), over = b && p.x >= b.x0 && p.x <= b.x1 && p.y >= b.y0 && p.y <= b.y1;
    if (over && (!top || byDepth(state.items.get(id), top) > 0)) top = state.items.get(id);
  }
  return top?.id || null;
}

export const byDepth = (a, b) => (a.z || 0) - (b.z || 0) || order.get(a.id) - order.get(b.id);
export const orderOf = (id) => order.get(id);

export function maxZ() {
  let z = 0;
  for (const it of state.items.values()) z = Math.max(z, it.z || 0);
  return z;
}

// Where something new goes, to the right of an item.
export function besideItem(id) {
  const it = state.items.get(id);
  if (!it) return null;
  const h = it.kind === 'text' ? heightOf(it) : pictureHeight(it);
  return { x: it.x + it.w + 40 + 160, y: it.y + h / 2 };
}

export function boundsChanged() { bounds = undefined; }

export function contentBounds() {
  if (bounds !== undefined) return bounds;
  let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
  for (const b of [...boxes.values(), ...hooks.content.flatMap((f) => f())]) {
    x0 = Math.min(x0, b.x0);
    y0 = Math.min(y0, b.y0);
    x1 = Math.max(x1, b.x1);
    y1 = Math.max(y1, b.y1);
  }
  bounds = isFinite(x0) ? { x0, y0, x1, y1 } : null;
  return bounds;
}
