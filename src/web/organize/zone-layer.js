// How zones look. gpu/scene.js draws them; only the one in use has an element, for its name and edges to be pressed.

import { select } from '../board/select.js';
import { placed } from '../core/screen.js';
import { boundsChanged } from '../core/space.js';
import { state, testing } from '../core/state.js';
import { NARROW_ZONE, scene } from '../gpu/scene.js';
import { clamp } from '../lib/geometry.js';
import { $, coarse, el } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { boxOf, inZone, pageZones, zoneTag, zoning } from './zone-data.js';

export const zoneLayer = $('#zones');
export const zoneViews = new Map();   // zone id -> { node, ...how it's drawn (scene.setZones) }

const dark = matchMedia('(prefers-color-scheme: dark)');
const EDGES = ['n', 's', 'w', 'e', 'nw', 'ne', 'sw', 'se'];
const OFF_SCREEN = 400;     // px
const NAME = { above: 31, below: 5, narrowest: 90 };   // px over the zone's top edge
const NAMELESS = 'New zone';

export const labelOf = (id) => zoneViews.get(id)?.node.querySelector('.zone-label');

function newView(id) {
  const node = el('div', 'zone');
  node.dataset.zone = id;
  node.append(el('button', 'zone-label', { type: 'button' }));
  for (const edge of EDGES) {
    const grip = el('div', 'zone-grip' + (edge.length > 1 ? ' knob' : ''));
    grip.dataset.e = edge;
    node.append(grip);
  }
  return { id, node };
}

export function renderZones() {
  const { draft } = zoning, shown = pageZones().concat(draft?.page === state.currentPage ? [draft] : []);
  const keep = new Set(shown.map((z) => z.id));
  for (const [id, { node }] of zoneViews) if (!keep.has(id)) { node.remove(); zoneViews.delete(id); }
  if (zoning.selected && !keep.has(zoning.selected)) zoning.selected = null;
  // The largest is lowest, so that the name of one inside another is on top.
  shown.sort((a, b) => b.w * b.h - a.w * a.h);
  shown.forEach((z, i) => {
    if (!zoneViews.has(z.id)) zoneViews.set(z.id, newView(z.id));
    const view = zoneViews.get(z.id);
    if (zoneLayer.children[i] !== view.node) zoneLayer.insertBefore(view.node, zoneLayer.children[i] || null);
    dress(view, z);
    layZone(Object.assign(view, boxOf(z)));
  });
  boundsChanged();
  scene?.setZones(shown.map((z) => zoneViews.get(z.id)));
}

function dress(view, z) {
  const { node } = view, t = zoneTag(z), name = t?.name || NAMELESS, skip = !!t?.skip;
  const color = t?.color || z.color || 'blue', tint = color + dark.matches;
  if (view.name !== name || view.skip !== skip) Object.assign(view, { name, skip, nameWidth: undefined });
  view.selected = z.id === zoning.selected || !!z.drawing;
  node.className = 'zone lb-c-' + color;
  node.classList.toggle('skip', skip);
  node.classList.toggle('selected', view.selected);
  node.classList.toggle('dragging', zoning.drag?.zone.id === z.id);
  if (view.tint !== tint) {
    const css = getComputedStyle(node);
    Object.assign(view, { tint, color: css.getPropertyValue('--c').trim(), ink: css.getPropertyValue('--c-ink').trim() });
  }
  const label = node.querySelector('.zone-label'), key = name + '|' + skip;
  if (label.dataset.key === key) return;
  label.dataset.key = key;
  label.innerHTML = skip ? icon('eyeOff', 14) : '';
  label.append(el('span', '', name));
  label.title = (skip ? 'Assistants skip it. ' : '') + 'Click for options, drag to move';
}

export function placeZone(z) {
  const view = zoneViews.get(z.id);
  if (!view) return;
  layZone(Object.assign(view, boxOf(z)));
  scene.dirty();
}

// Its element is laid out in pixels of the screen, and cut off not far outside of it: scaled
// along with the board, a large one would be a layer of gigabytes to a phone.
function layZone({ id, node, x, y, w, h }) {
  const on = testing.allElements || [zoning.pointed, zoning.selected, zoning.drag?.zone.id, zoning.draft?.id].includes(id);
  node.classList.toggle('on', on);
  if (!on) return;
  const { s } = state.view, at = placed(), { width, height } = state.vpRect;
  const left = clamp(x * s + at.x, -OFF_SCREEN, width + OFF_SCREEN), right = clamp((x + w) * s + at.x, -OFF_SCREEN, width + OFF_SCREEN);
  const top = clamp(y * s + at.y, -OFF_SCREEN, height + OFF_SCREEN), bottom = clamp((y + h) * s + at.y, -OFF_SCREEN, height + OFF_SCREEN);
  Object.assign(node.style, { left: left + 'px', top: top + 'px', width: right - left + 'px', height: bottom - top + 'px' });
  node.toggleAttribute('data-narrow', w * s < NARROW_ZONE);
}
export const layZones = () => zoneViews.forEach(layZone);

export function pointZone(id) {
  if (id === zoning.pointed) return;
  zoning.pointed = id;
  layZones();
}

export function selectZone(id) {
  if (id) select(null);
  zoning.selected = id;
  renderZones();
}

export function zoneAt(clientX, clientY) {
  if (state.locked) return null;
  const x = clientX - state.vpRect.left, y = clientY - state.vpRect.top, { s } = state.view, near = coarse ? 10 : 6;
  let edge = null;
  for (const node of [...zoneLayer.children].reverse()) {
    const id = node.dataset.zone, z = zoneViews.get(id);
    const x0 = z.x * s + state.view.x, y0 = z.y * s + state.view.y, w = z.w * s, h = z.h * s;
    const nameEnd = x0 + Math.min(z.nameWidth || NAME.narrowest, Math.max(NAME.narrowest, w));
    if (x >= x0 && x <= nameEnd && y >= y0 - NAME.above && y <= y0 - NAME.below) return id;
    const outside = Math.max(x0 - x, x - x0 - w, y0 - y, y - y0 - h);
    if (!edge && Math.abs(outside) <= near) edge = id;
  }
  return edge;
}

export function showCaught(z) {
  scene.caught(z ? new Set(inZone(z)) : new Set(), z && zoneViews.get(z.id)?.color);
}
