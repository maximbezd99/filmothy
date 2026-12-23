// A press on the board, till it's let go of: panning, pinching, and moving or resizing an item.

import { hooks } from '../core/hooks.js';
import { toWorld } from '../core/screen.js';
import { maxZ, place } from '../core/space.js';
import { state } from '../core/state.js';
import { scene } from '../gpu/scene.js';
import { clamp } from '../lib/geometry.js';
import { viewport } from '../ui/dom.js';
import { draw, putNode, queueDraw } from './draw.js';
import { recordPatch, save } from './edit.js';
import { lookSoon } from './point.js';
import { select } from './select.js';
import { ZOOM_MAX, ZOOM_MIN, queueView, stopAnimation } from './view.js';

const NARROWEST = 60;                    // board units
const DOUBLE_TAP = { ms: 350, px: 30 };
const STILL = 10;                        // px a finger may move and still tap

const touches = new Map();   // the fingers on the screen: pointerId -> { x, y }

export const moreFingers = (e) => touches.size > 0 && e.pointerType === 'touch';

export function press(e, target) {
  if (e.pointerType === 'touch') {
    touches.set(e.pointerId, { x: e.clientX, y: e.clientY });
    if (touches.size >= 2) { startPinch(); return capture(e); }
  }
  if (target.closest('[contenteditable]')) return;
  if (state.editing) state.editing.blur();
  const node = target.closest('.item');
  if (!node || e.button === 1 || state.spaceHeld || state.locked) {
    if (e.button !== 0 && e.button !== 1) return;
    startPan(e, node);
  } else {
    const it = state.items.get(node.dataset.id);
    if (e.button !== 0 || !it) return;
    startMove(e, it, node, target.classList.contains('handle') ? 'resize' : 'move');
  }
  capture(e);
}

function capture(e) {
  viewport.setPointerCapture(e.pointerId);
  e.preventDefault();
}

function startPan(e, node) {
  // Locked, a tap selects an item (to see its tags) once the finger lifts: a pan that starts on
  // an item doesn't select it (and restyle it) on the way.
  const tap = state.locked ? node?.dataset.id ?? null : undefined;
  if (!state.spaceHeld && !state.locked) select(null);
  stopAnimation();
  state.drag = { type: 'pan', sx: e.clientX, sy: e.clientY, ox: state.view.x, oy: state.view.y, tap };
  viewport.classList.add('panning');
}

function startMove(e, it, node, type) {
  select(it.id);
  const top = maxZ(), tops = [...state.items.values()].filter((i) => (i.z || 0) === top).length;
  const raised = (it.z || 0) < top || tops > 1;
  if (raised) { it.z = top + 1; node.style.zIndex = it.z; scene.changed(); }
  state.drag = { type, id: it.id, sx: e.clientX, sy: e.clientY, ox: it.x, oy: it.y, ow: it.w, moved: false, raised };
}

const fingers = () => {
  const [a, b] = [...touches.values()];
  return { d: Math.hypot(a.x - b.x, a.y - b.y) || 1, mx: (a.x + b.x) / 2, my: (a.y + b.y) / 2 };
};

function startPinch() {
  const d = state.drag;
  if (d?.type === 'move' && d.moved && state.items.has(d.id)) putBack(d);   // the first finger's move
  if (touches.size !== 2) return;
  stopAnimation();
  const { left, top } = state.vpRect;
  state.drag = { type: 'pinch', start: fingers(), view: { ...state.view }, left, top };
  viewport.classList.add('panning');
}

function putBack(d) {
  const it = state.items.get(d.id), node = state.nodes.get(d.id);
  it.x = d.ox;
  it.y = d.oy;
  if (node) putNode(node, it);
  place(it);
}

export function follow(e) {
  state.lastPointer = toWorld(e.clientX, e.clientY);
  if (touches.has(e.pointerId)) touches.set(e.pointerId, { x: e.clientX, y: e.clientY });
  const d = state.drag;
  if (!d) return;
  if (d.type === 'pinch') return pinch(d);
  const dx = e.clientX - d.sx, dy = e.clientY - d.sy, far = Math.hypot(dx, dy);
  if (d.type === 'pan') {
    if (far >= STILL) d.moved = true;
    state.view.x = d.ox + dx;
    state.view.y = d.oy + dy;
    return queueView();
  }
  if (!d.moved && far < 3) return;
  if (!d.moved) { d.moved = true; if (d.type === 'resize') draw(true); }
  moveItem(d, dx, dy, e);
}

function pinch({ start, view, left, top }) {
  if (touches.size < 2) return;
  const now = fingers(), s = clamp(view.s * now.d / start.d, ZOOM_MIN, ZOOM_MAX);
  const x = (start.mx - left - view.x) / view.s, y = (start.my - top - view.y) / view.s;
  Object.assign(state.view, { s, x: now.mx - left - x * s, y: now.my - top - y * s });
  queueView();
}

function moveItem(d, dx, dy, e) {
  const it = state.items.get(d.id), node = state.nodes.get(d.id);
  if (!it || !node) return;
  if (d.type === 'move') {
    it.x = Math.round(d.ox + dx / state.view.s);
    it.y = Math.round(d.oy + dy / state.view.s);
    d.at = [e.clientX, e.clientY];
  } else it.w = Math.round(Math.max(NARROWEST, d.ow + dx / state.view.s));
  putNode(node, it);
  if (d.type === 'move') for (const f of hooks.dragging) f(it, ...d.at);
  place(it);
}

function endDrag() {
  const d = state.drag;
  if (!d) return;
  state.drag = null;
  viewport.classList.remove('panning');
  if (d.type === 'resize') queueDraw();
  lookSoon();
  if (d.type === 'pan' && d.tap !== undefined && !d.moved) select(d.tap);
  const it = state.items.get(d.id);
  if (it) keepMove(d, it);
}

function keepMove(d, it) {
  const raised = d.raised ? { z: it.z } : {};
  let moved = null;   // [undo label, before, after]
  if (d.moved && d.type === 'resize') moved = ['Resize', { w: d.ow }, { w: it.w }];
  else if (d.moved && d.at && hooks.dropped.some((f) => f(it, ...d.at))) putBack(d);
  else if (d.moved) moved = ['Move', { x: d.ox, y: d.oy }, { x: it.x, y: it.y }];
  const patch = { ...moved?.[2], ...raised };
  if (Object.keys(patch).length) save(it.id, patch);
  if (moved) recordPatch(it.id, ...moved);
}

// `doubleTap(x, y)`: browsers on phones don't send dblclick reliably, so two quick taps in the
// same place are spotted here.
let lastTap = null;
export function release(e, doubleTap) {
  if (e.pointerType !== 'touch') return endDrag();
  const d = state.drag;
  touches.delete(e.pointerId);
  if (d?.type === 'pinch') {
    if (touches.size < 2) { state.drag = null; viewport.classList.remove('panning'); lastTap = null; }
    return;
  }
  const still = d && !d.moved && Math.hypot(e.clientX - d.sx, e.clientY - d.sy) < STILL;
  endDrag();
  const tap = e.type === 'pointerup' && still ? { t: performance.now(), x: e.clientX, y: e.clientY } : null;
  const double = tap && lastTap && tap.t - lastTap.t < DOUBLE_TAP.ms && Math.hypot(tap.x - lastTap.x, tap.y - lastTap.y) < DOUBLE_TAP.px;
  lastTap = double ? null : tap;
  if (double) doubleTap(tap.x, tap.y);
}
