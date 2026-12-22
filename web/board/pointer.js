// The pointer on the board: what it points at, pressing, dragging and resizing items,
// panning, pinching (fingers, and Safari's gestures), the wheel and double-clicks.

import { hooks } from '../core/hooks.js';
import { state } from '../core/state.js';
import { scene } from '../gpu/scene.js';
import { clamp } from '../lib/geometry.js';
import { showChipsOf } from '../organize/tags.js';
import { pointZone, zoneAt } from '../organize/zones.js';
import { coarse, viewport } from '../ui/dom.js';
import { draw, itemAt, maxZ, place, queueDraw } from './draw.js';
import { newText, recordPatch, save, startEdit } from './edit.js';
import { select } from './select.js';
import { ZOOM_MAX, ZOOM_MIN, movingTimer, queueView, stopAnimation, toWorld, zoomAt } from './view.js';

// What's under the pointer gets its element, when the pointer or the board has come to rest there.
let pointerAt = null, pointerOn = null;
function pointed() {
  if (!state.board || movingTimer || state.drag) return;
  let id = null;
  if (pointerAt) {
    const node = pointerOn?.closest?.('.item');
    if (node ? node.dataset.id && pointerOn.closest('.tools, .handle, [contenteditable]') : pointerOn?.closest?.('.generating, #zone-sheet')) id = node?.dataset.id || null;
    else if (!node || node.dataset.id) id = itemAt(toWorld(...pointerAt));
  }
  if (id !== state.hovered) point(id);
  pointZone(pointerAt && !id && !pointerOn?.closest?.('.item, .generating, #zone-sheet') ? zoneAt(...pointerAt) : null);
}
// The board came to rest (see applyView): what's under the pointer now?
export function repoint() {
  if (pointerAt) { pointerOn = document.elementFromPoint(...pointerAt); pointed(); }
}
function point(id) {
  state.hovered = id;
  draw(true);
  showChipsOf(id);
  if (id && !coarse) state.nodes.get(id)?.querySelector('.vid')?._equip();
}

// Safari reports pinch as gesture events.
let gestureBase = 1;
// Safari sends a whole pinch to the element it started on: if that element went away (an
// item's, when the pointer rested on it), the rest of the pinch would never arrive. So it stays.
export let pinchedOn = null;
let pinchTimer = 0;
const pinchEnded = () => { clearTimeout(pinchTimer); if (pinchedOn) { pinchedOn = null; draw(true); } };

// ---------- pointer: pan, move, resize ----------

// Fingers on the screen (touch only), for pinch-zoom.
const touches = new Map();   // pointerId -> { x, y }
const pinchInfo = () => {
  const [a, b] = [...touches.values()];
  return { d: Math.hypot(a.x - b.x, a.y - b.y) || 1, mx: (a.x + b.x) / 2, my: (a.y + b.y) / 2 };
};

// What's pressed: an item has an element (with its buttons) only once it's pointed at,
// and a finger comes out of nowhere. So look what's there, and give it one.
function pressed(e) {
  const t = e.target, node = t.closest('.item, .generating');
  if (t.closest('.tools, .handle, [contenteditable], #zone-sheet') || (node && !node.dataset.id)) return t;
  if (t.closest('#zones') && state.spaceHeld) return t;
  const id = itemAt(toWorld(e.clientX, e.clientY));
  if (id && node?.dataset.id === id) return t;
  if (!id) {
    const z = !node && !state.spaceHeld && !t.closest('#zones') && zoneAt(e.clientX, e.clientY);
    if (!z) return t;
    pointZone(z);
    return document.elementFromPoint(e.clientX, e.clientY)?.closest('.zone-label, .zone-grip') || t;
  }
  point(id);
  const now = document.elementFromPoint(e.clientX, e.clientY), its = state.nodes.get(id);
  return its.contains(now) ? now : its;
}
function press(e, target) {
  if (e.pointerType === 'touch') {
    touches.set(e.pointerId, { x: e.clientX, y: e.clientY });
    if (touches.size >= 2) {
      // A second finger: pinch to zoom (and pan). Undo a move the first finger started.
      if (state.drag?.type === 'move' && state.drag.moved) {
        const it = state.items.get(state.drag.id), node = state.nodes.get(state.drag.id);
        if (it && node) { it.x = state.drag.ox; it.y = state.drag.oy; node.style.left = it.x + 'px'; node.style.top = it.y + 'px'; place(it); }
      }
      if (touches.size === 2) {
        stopAnimation();
        const r = state.vpRect;
        state.drag = { type: 'pinch', start: pinchInfo(), view: { ...state.view }, left: r.left, top: r.top };
        viewport.classList.add('panning');
      }
      viewport.setPointerCapture(e.pointerId);
      e.preventDefault();
      return;
    }
  }
  if (target.closest('[contenteditable]')) return;
  if (state.editing) state.editing.blur();
  const node = target.closest('.item');

  if (!node || e.button === 1 || state.spaceHeld || state.locked) {
    if (e.button !== 0 && e.button !== 1) return;
    // Locked: tapping an item selects it (to see its tags), dragging pans.
    // Selecting waits for the finger to lift, so a scroll that starts on an
    // image doesn't select it (and restyle it) on the way.
    const tap = state.locked ? (node ? node.dataset.id : null) : undefined;
    if (!state.spaceHeld && tap === undefined) select(null);
    stopAnimation();
    state.drag = { type: 'pan', sx: e.clientX, sy: e.clientY, ox: state.view.x, oy: state.view.y, tap };
    viewport.classList.add('panning');
  } else {
    if (e.button !== 0) return;
    const it = state.items.get(node.dataset.id);
    if (!it) return;
    select(it.id);
    const top = maxZ();
    let tops = 0;
    for (const i of state.items.values()) if ((i.z || 0) === top) tops++;
    const raised = (it.z || 0) < top || tops > 1;
    if (raised) { it.z = top + 1; node.style.zIndex = it.z; scene.changed(); }
    state.drag = {
      type: target.classList.contains('handle') ? 'resize' : 'move',
      id: it.id, sx: e.clientX, sy: e.clientY,
      ox: it.x, oy: it.y, ow: it.w, moved: false, raised,
    };
  }
  viewport.setPointerCapture(e.pointerId);
  e.preventDefault();
}

function endDrag() {
  if (!state.drag) return;
  const d = state.drag;
  state.drag = null;
  viewport.classList.remove('panning');
  if (d.type === 'resize') queueDraw();
  if (pointerAt) setTimeout(pointed);
  if (d.type === 'pan' && d.tap !== undefined && !d.moved) select(d.tap);
  if (d.type === 'pan' || d.type === 'pinch') return;
  const it = state.items.get(d.id);
  if (!it) return;
  // Dropped onto something that takes it (a timeline's track): it stays where it was.
  if (d.moved && d.type === 'move' && d.cx != null && hooks.dropped.some((f) => f(it, d.cx, d.cy))) {
    it.x = d.ox; it.y = d.oy;
    const node = state.nodes.get(it.id);
    if (node) { node.style.left = it.x + 'px'; node.style.top = it.y + 'px'; node.classList.remove('carried'); }
    place(it);
    if (d.raised) save(it.id, { z: it.z });
    return;
  }
  const patch = {};
  if (d.moved && d.type === 'move') Object.assign(patch, { x: it.x, y: it.y });
  if (d.moved && d.type === 'resize') patch.w = it.w;
  if (d.raised) patch.z = it.z;
  if (Object.keys(patch).length) save(it.id, patch);
  if (d.moved && d.type === 'move') recordPatch(it.id, 'Move', { x: d.ox, y: d.oy }, { x: it.x, y: it.y });
  if (d.moved && d.type === 'resize') recordPatch(it.id, 'Resize', { w: d.ow }, { w: it.w });
}
// Double-tap: browsers on phones don't send dblclick reliably, so spot two
// quick taps in the same place ourselves.
let lastTap = null, lastTouchDouble = 0;
function touchUp(e) {
  if (e.pointerType !== 'touch') { endDrag(); return; }
  const wasPinch = state.drag?.type === 'pinch';
  const d = state.drag;
  touches.delete(e.pointerId);
  if (wasPinch) {
    if (touches.size < 2) { state.drag = null; viewport.classList.remove('panning'); lastTap = null; }
    return;
  }
  const still = d && !d.moved && Math.hypot(e.clientX - d.sx, e.clientY - d.sy) < 10;
  endDrag();
  if (e.type !== 'pointerup' || !still) { lastTap = null; return; }
  const now = performance.now();
  if (lastTap && now - lastTap.t < 350 && Math.hypot(e.clientX - lastTap.x, e.clientY - lastTap.y) < 30) {
    lastTap = null;
    lastTouchDouble = now;
    doubleAt(e.clientX, e.clientY);
  } else {
    lastTap = { t: now, x: e.clientX, y: e.clientY };
  }
}

// Double-click / double-tap: edit an item's text or caption, or add text on the board.
function doubleAt(clientX, clientY) {
  // (not the event's target: that's the viewport, which took the pointer when it was pressed)
  const there = document.elementFromPoint(clientX, clientY);
  if (!there || !viewport.contains(there)) return;
  const target = pressed({ target: there, clientX, clientY });
  if (state.locked || target.closest('[contenteditable], .tools')) return;
  const node = target.closest('.item');
  if (node) {
    const it = state.items.get(node.dataset.id);
    if (it) startEdit(node.querySelector(it.kind === 'text' ? '.text' : '.caption'), it.id);
  } else {
    const p = toWorld(clientX, clientY);
    newText({ x: p.x, y: p.y - 18 });
  }
}

// Pointing, pressing, dragging, pinching, wheel and double-click on the board.
export function install() {
  viewport.addEventListener('pointermove', (e) => {
    pointerAt = e.pointerType === 'mouse' ? [e.clientX, e.clientY] : null;
    pointerOn = e.target;
    pointed();
  }, { passive: true });
  viewport.addEventListener('pointerleave', () => { pointerAt = null; pointed(); });
  // Trackpad / wheel: scroll pans. Zoom with ⌘ or Space held, or by pinching.
  viewport.addEventListener('wheel', (e) => {
    e.preventDefault();
    if (state.drag) return;
    const unit = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? state.vpRect.height : 1;
    const dx = e.deltaX * unit, dy = e.deltaY * unit;
    if (e.metaKey || e.ctrlKey || state.spaceHeld) {
      stopAnimation();
      const r = state.vpRect;
      const pinch = e.ctrlKey && !e.metaKey && !state.spaceHeld;   // macOS reports pinch as ctrl+wheel
      const factor = clamp(Math.exp(-dy * (pinch ? 0.01 : 0.004)), 0.8, 1.25);
      zoomAt(e.clientX - r.left, e.clientY - r.top, state.view.s * factor);
    } else {
      stopAnimation();
      state.view.x -= dx;
      state.view.y -= dy;
      queueView();
    }
  }, { passive: false });
  viewport.addEventListener('gesturestart', (e) => {
    e.preventDefault();
    pinchedOn = e.target.closest?.('.item')?.dataset.id || null;
    gestureBase = state.view.s;
  });
  viewport.addEventListener('gestureend', (e) => { e.preventDefault(); pinchEnded(); });
  viewport.addEventListener('gesturechange', (e) => {
    e.preventDefault();
    // (in case its end never comes)
    clearTimeout(pinchTimer); pinchTimer = setTimeout(pinchEnded, 1000);
    const r = state.vpRect;
    zoomAt(e.clientX - r.left, e.clientY - r.top, gestureBase * e.scale);
  });
  document.addEventListener('gesturestart', (e) => e.preventDefault());
  // (nor anywhere else: a pinch over a menu, a bar or a panel isn't the browser's to zoom the
  // page with; first, so nothing that keeps a wheel to itself lets one through)
  document.addEventListener('wheel', (e) => { if (e.ctrlKey) e.preventDefault(); }, { capture: true, passive: false });
  // (Before anything else gets it: an item lies over the edges and names of zones.)
  viewport.addEventListener('pointerdown', (e) => {
    if (touches.size && e.pointerType === 'touch') return;
    const target = pressed(e);
    if (target === e.target) return;
    if (e.target.closest('#zones')) e.stopPropagation();
    e._seen = true;
    // A button or timeline that just appeared: the press is for it.
    const grip = target.closest('.vid-bar, .zone-label, .zone-grip');
    if (grip) {
      grip.dispatchEvent(new PointerEvent('pointerdown', { pointerId: e.pointerId, pointerType: e.pointerType, isPrimary: e.isPrimary, button: e.button, buttons: e.buttons, clientX: e.clientX, clientY: e.clientY, bubbles: true, cancelable: true }));
      e.preventDefault();
    } else if (target.closest('button')) {
      e.preventDefault();
      document.addEventListener('pointerup', (u) => {
        if (u.pointerId === e.pointerId && Math.hypot(u.clientX - e.clientX, u.clientY - e.clientY) < 10) target.closest('button').click();
      }, { once: true });
    } else press(e, target);
  }, true);
  viewport.addEventListener('pointerdown', (e) => { if (!e._seen) press(e, e.target); });
  viewport.addEventListener('pointermove', (e) => {
    state.lastPointer = toWorld(e.clientX, e.clientY);
    if (touches.has(e.pointerId)) touches.set(e.pointerId, { x: e.clientX, y: e.clientY });
    if (!state.drag) return;
    if (state.drag.type === 'pinch') {
      if (touches.size < 2) return;
      const { start, view: v0, left, top } = state.drag, now = pinchInfo();
      const s = clamp(v0.s * now.d / start.d, ZOOM_MIN, ZOOM_MAX);
      // keep the board point that was between the fingers between them
      const wx = (start.mx - left - v0.x) / v0.s, wy = (start.my - top - v0.y) / v0.s;
      Object.assign(state.view, { s, x: now.mx - left - wx * s, y: now.my - top - wy * s });
      queueView();
      return;
    }
    const dx = e.clientX - state.drag.sx, dy = e.clientY - state.drag.sy;
    if (state.drag.type === 'pan') {
      if (!state.drag.moved && Math.hypot(dx, dy) >= 10) state.drag.moved = true;
      state.view.x = state.drag.ox + dx;
      state.view.y = state.drag.oy + dy;
      queueView();
      return;
    }
    if (!state.drag.moved && Math.hypot(dx, dy) < 3) return;
    if (!state.drag.moved) { state.drag.moved = true; if (state.drag.type === 'resize') draw(true); }
    const it = state.items.get(state.drag.id), node = state.nodes.get(state.drag.id);
    if (!it || !node) return;
    if (state.drag.type === 'move') {
      it.x = Math.round(state.drag.ox + dx / state.view.s);
      it.y = Math.round(state.drag.oy + dy / state.view.s);
      node.style.left = it.x + 'px';
      node.style.top = it.y + 'px';
      state.drag.cx = e.clientX; state.drag.cy = e.clientY;
      for (const f of hooks.dragging) f(it, e.clientX, e.clientY);
    } else {
      it.w = Math.round(Math.max(60, state.drag.ow + dx / state.view.s));
      node.style.width = it.w + 'px';
      if (it.kind === 'video') node.style.setProperty('--vw', it.w + 'px');
    }
    place(it);
  });
  viewport.addEventListener('pointerup', touchUp);
  viewport.addEventListener('pointercancel', touchUp);
  viewport.addEventListener('dblclick', (e) => {
    if (performance.now() - lastTouchDouble < 600) return;   // already handled as a double-tap
    doubleAt(e.clientX, e.clientY);
  });
}
