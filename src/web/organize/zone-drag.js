// Moving a zone by its name (with what's in it, if asked to), and resizing it by its edges.

import { draw, paint, putNode } from '../board/draw.js';
import { place } from '../core/space.js';
import { state } from '../core/state.js';
import { undoLog } from '../core/undo.js';
import { toast } from '../ui/dom.js';
import * as popover from '../ui/popover.js';
import { boxOf, inZone, saveZone, zoneById, zoning } from './zone-data.js';
import { placeZone, renderZones, selectZone, showCaught, zoneViews } from './zone-layer.js';
import { menuIsOf, zoneMenu } from './zone-menu.js';

const SMALLEST = 40;   // board units
const STARTS = 4;      // px the pointer moves before it's a drag

const far = (a, b) => Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY);

// A press on a zone's name (`how`: 'move') or one of its edges ('n', 'se', …).
export function pressZone(e, grip, id, how) {
  if (state.locked || state.spaceHeld || e.button !== 0 || zoning.drag) return;   // the board pans
  if (how !== 'move' && zoning.selected !== id) return selectOnClick(e, id);
  e.stopPropagation();
  e.preventDefault();
  if (state.editing) state.editing.blur();
  const z = zoneById(id);
  if (!z) return;
  const wasSelected = zoning.selected === id;
  selectZone(id);
  drag(e, grip, z, how, wasSelected);
}

// An edge of one that isn't selected: a click selects it, while dragging there pans, as anywhere.
function selectOnClick(e, id) {
  document.addEventListener('pointerup', (u) => {
    if (far(u, e) < STARTS && zoneViews.has(id)) { selectZone(id); zoneMenu(id); }
  }, { once: true });
}

function drag(e, grip, z, how, wasSelected) {
  const from = boxOf(z), carried = how === 'move' && z !== zoning.draft && zoning.carries !== e.shiftKey ? carriedBy(z) : [];
  const d = zoning.drag = { zone: z, ids: carried.map((c) => c.it.id) };
  let moved = false, last = e, queued = false;
  grip.setPointerCapture(e.pointerId);

  const follow = () => {
    queued = false;
    if (zoning.drag !== d) return;
    const dx = Math.round((last.clientX - e.clientX) / state.view.s), dy = Math.round((last.clientY - e.clientY) / state.view.s);
    Object.assign(z, how === 'move' ? { x: from.x + dx, y: from.y + dy } : resized(from, how, dx, dy));
    placeZone(z);
    moveAlong(carried, dx, dy);
    if (!carried.length) showCaught(z);
  };
  const onMove = (m) => {
    last = m;
    if (!moved && far(m, e) < STARTS) return;
    if (!moved) { moved = true; popover.close(); zoneViews.get(z.id)?.node.classList.add('dragging'); }
    if (!queued) { queued = true; requestAnimationFrame(follow); }
  };
  const onEnd = (u) => {
    const cancelled = u.type === 'pointercancel';
    if (moved && !cancelled) { last = u; follow(); }
    grip.removeEventListener('pointermove', onMove);
    for (const t of ['pointerup', 'pointercancel']) grip.removeEventListener(t, onEnd);
    const to = boxOf(z);
    if (cancelled) {
      Object.assign(z, from);
      moveAlong(carried, 0, 0);
    }
    zoning.drag = null;
    drawAnew(carried);
    if (cancelled) return;
    if (moved) keep(z.id, how, from, to, d.ids);
    else if (how === 'move' && z !== zoning.draft) { if (wasSelected && menuIsOf(z.id)) popover.close(); else zoneMenu(z.id); }
  };
  grip.addEventListener('pointermove', onMove);
  for (const t of ['pointerup', 'pointercancel']) grip.addEventListener(t, onEnd);
}

const carriedBy = (z) => inZone(z).map((id) => state.items.get(id)).map((it) => ({ it, x: it.x, y: it.y }));

function moveAlong(carried, dx, dy) {
  for (const { it, x, y } of carried) {
    it.x = x + dx;
    it.y = y + dy;
    const node = state.nodes.get(it.id);
    if (node) putNode(node, it);
  }
}

function resized(from, how, dx, dy) {
  const b = { ...from };
  if (how.includes('e')) b.w = Math.max(SMALLEST, from.w + dx);
  if (how.includes('s')) b.h = Math.max(SMALLEST, from.h + dy);
  if (how.includes('w')) { b.w = Math.max(SMALLEST, from.w - dx); b.x = from.x + from.w - b.w; }
  if (how.includes('n')) { b.h = Math.max(SMALLEST, from.h - dy); b.y = from.y + from.h - b.h; }
  return b;
}

function drawAnew(carried) {
  showCaught(null);
  for (const { it } of carried) {
    place(it);
    if (state.nodes.has(it.id)) paint(state.nodes.get(it.id), it);
  }
  if (carried.length) draw(true);
  renderZones();
}

function keep(id, how, from, to, ids) {
  const keys = Object.keys(to).filter((k) => to[k] !== from[k]);
  if (!keys.length) return;
  const patch = (box) => ({ ...Object.fromEntries(keys.map((k) => [k, box[k]])), ...(ids.length ? { items: ids } : {}) });
  const save = (box) => saveZone(id, patch(box));
  save(to).catch((err) => toast('Couldn’t save that change: ' + err.message));
  undoLog.record({ label: how === 'move' ? 'Move zone' : 'Resize zone', undo: () => save(from), redo: () => save(to) });
}
