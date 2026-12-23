// Elements for the few items that need one (`_real`: showing the item, else only buttons and
// tags over its card); the graphics card draws all others.

import { hooks } from '../core/hooks.js';
import { seenArea } from '../core/screen.js';
import { boxes, byDepth, clearSpace, forgetPlace, itemsNear, noteHeight, orderOf, place } from '../core/space.js';
import { onPage, state, testing } from '../core/state.js';
import { scene } from '../gpu/scene.js';
import { inside } from '../lib/geometry.js';
import { $, el, world } from '../ui/dom.js';
import * as popover from '../ui/popover.js';
import { kinds } from './kinds.js';

const SPARES = 250;
const MOST_REAL = 60;

export let drawnArea = null;      // the part of the board that counts as near the screen (a box)
export const spare = new Map();   // id -> element of an item that was drawn recently

export function updateEmpty() {
  $('#empty-hint').hidden = state.items.size > 0 || world.children.length > 0;
}

export function upsert(it) {
  state.all.set(it.id, it);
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

export function putNode(node, it) {
  node.style.left = it.x + 'px';
  node.style.top = it.y + 'px';
  node.style.width = it.w + 'px';
  node.style.setProperty('--vw', it.w + 'px');
}

export function paint(node, it) {
  // Rewriting identical text still makes the browser lay out and redraw it.
  const sig = JSON.stringify(it) + (it.id === state.selectedId);
  if (node._sig === sig) return;
  node._sig = sig;
  putNode(node, it);
  node.style.zIndex = it.z || 0;
  kinds[it.kind].update(node, it);
  const cap = node.querySelector('.caption');
  if (cap && cap !== state.editing && cap.textContent !== (it.caption || '')) cap.textContent = it.caption || '';
  node.classList.toggle('selected', it.id === state.selectedId);
  for (const f of hooks.itemRender) f(node, it);
  if (state.editing && node.contains(state.editing)) node._sig = null;   // what's being edited wasn't written
}

export function resetDrawn() {
  for (const id of [...state.nodes.keys()]) undraw(id);
  spare.clear();
  clearSpace();
  drawnArea = null;
  state.hovered = null;
}

// Give elements to just the items that need one. Does nothing until the view gets near the edge
// of `drawnArea`, unless asked to (`again`).
export function draw(again) {
  if (!state.board || !state.vpRect.width || !state.vpRect.height) return false;
  const seen = seenArea();
  if (!again && drawnArea && covers(drawnArea, seen)) return false;
  const mx = (seen.x1 - seen.x0) * 0.5, my = (seen.y1 - seen.y0) * 0.6;
  drawnArea = { x0: seen.x0 - mx, y0: seen.y0 - my, x1: seen.x1 + mx, y1: seen.y1 + my };

  const real = realItems(), want = new Set([...inUse(), ...real]);
  for (const id of [...state.nodes.keys()]) if (!want.has(id)) undraw(id);
  for (const id of want) {
    const node = state.nodes.get(id) || drawItem(id);
    node._real = real.has(id);
    node.classList.toggle('card', !node._real);
  }
  scene.render();
  return true;
}

let drawQueued = false;
export function queueDraw() {
  if (drawQueued) return;
  drawQueued = true;
  requestAnimationFrame(() => { drawQueued = false; draw(true); });
}

// (Zoomed in a lot, an area drawn before is far too large.)
const covers = (area, seen) => seen.x0 >= area.x0 && seen.y0 >= area.y0 && seen.x1 <= area.x1 && seen.y1 <= area.y1
  && area.x1 - area.x0 < (seen.x1 - seen.x0) * 4;

const near = (id) => inside(boxes.get(id), drawnArea);
const editedId = () => state.editing?.closest('.item')?.dataset.id;

function inUse() {
  const fullscreen = document.fullscreenElement?.closest?.('.item')?.dataset.id;
  const ids = [state.selectedId, state.drag?.id, editedId(), popover.current?.itemId, fullscreen, state.pinched, state.hovered];
  if (testing.allElements) ids.push(...[...state.items.keys()].filter(near));
  return new Set(ids.filter((id) => id && state.items.has(id)));
}

function realItems() {
  const real = new Set();
  for (const id of itemsNear(drawnArea)) if (scene.needs(state.items.get(id))) real.add(id);
  for (const [id, n] of state.nodes) if (kinds[n._kind].used?.(n) && near(id)) real.add(id);
  for (const id of inUse()) if (kinds[state.items.get(id).kind].ownElement || !scene.has(id)) real.add(id);
  if (state.items.has(editedId())) real.add(editedId());
  if (state.drag?.type === 'resize' && state.drag.moved) real.add(state.drag.id);
  // One that just changed stays until its card looks the same.
  for (const [id, n] of state.nodes) {
    n._leaving = n._real && !real.has(id) && state.items.has(id) && near(id) && !scene.fresh(state.items.get(id));
    if (n._leaving) real.add(id);
  }
  addThoseAbove(real);
  return real;
}

// Elements are in front of all cards, so what lies on a real one has to be one too.
function addThoseAbove(real) {
  const lying = [...real];
  while (lying.length && real.size < MOST_REAL) {
    const id = lying.pop(), b = boxes.get(id);
    if (!b) continue;
    for (const o of itemsNear(b)) {
      if (!real.has(o) && byDepth(state.items.get(o), state.items.get(id)) > 0) { real.add(o); lying.push(o); }
    }
  }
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
  if (kept) kinds[it.kind].shown?.(node, it);
  insertInOrder(node, orderOf(id));
  heights.observe(node);
  return node;
}

function buildNode(it) {
  const node = el('div', 'item ' + it.kind);
  node.dataset.id = it.id;
  node._kind = it.kind;
  node.append(kinds[it.kind].build(node, it));
  if (it.kind !== 'text') node.append(el('div', 'caption'));
  return node;
}

// Items that lie equally high cover each other in the order of the document.
function insertInOrder(node, order) {
  node._order = order;
  let next = world.lastElementChild, before = null;
  while (next && !(next._order < order)) { before = next; next = next.previousElementSibling; }
  world.insertBefore(node, before);
}

// Its element is kept for a while: coming back to it is then instant, and a video is still where it was.
function undraw(id) {
  const node = state.nodes.get(id);
  heights.unobserve(node);
  node.querySelector('video')?.pause();
  node.remove();
  state.nodes.delete(id);
  spare.set(id, node);
  if (spare.size > SPARES) spare.delete(spare.keys().next().value);
}

const heights = new ResizeObserver((seen) => {
  for (const { target, contentRect } of seen) {
    const it = state.items.get(target.dataset.id);
    if (it && contentRect.height && state.nodes.get(it.id) === target) noteHeight(it, contentRect.height);
  }
});

export function removeNode(id) {
  if (state.nodes.has(id)) undraw(id);
  spare.delete(id);
  forgetPlace(id);
  state.items.delete(id);
  if (state.selectedId === id) state.selectedId = null;
  if (state.hovered === id) state.hovered = null;
  scene.changed();
  updateEmpty();
}
