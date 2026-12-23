// What's under the pointer: an item gets its element only once the pointer or the board has come to rest there.

import { hooks } from '../core/hooks.js';
import { toWorld } from '../core/screen.js';
import { itemAt } from '../core/space.js';
import { state } from '../core/state.js';
import { coarse } from '../ui/dom.js';
import { draw } from './draw.js';
import { kinds } from './kinds.js';

const OTHERS = '.generating, #zone-sheet';   // on the board, but not items
const OWN = '.tools, .handle, [contenteditable]';

let at = null;   // the mouse's place in the window; null: it isn't over the board
let on = null;   // the element there

export function pointerMoved(e) {
  at = e.pointerType === 'mouse' ? [e.clientX, e.clientY] : null;
  on = e.target;
  look();
}
export function pointerLeft() { at = null; look(); }

export function lookAgain() {
  if (!at) return;
  on = document.elementFromPoint(...at);
  look();
}

export const lookSoon = () => { if (at) setTimeout(look); };

function look() {
  if (!state.board || state.moving || state.drag) return;
  const id = itemUnder();
  if (id !== state.hovered) hover(id);
  const free = at && !id && !on?.closest?.('.item, ' + OTHERS);
  for (const f of hooks.offItems) f(...(free ? at : []));
}

function itemUnder() {
  if (!at) return null;
  const node = on?.closest?.('.item');
  if (node && (!node.dataset.id || on.closest(OWN))) return node.dataset.id || null;
  if (!node && on?.closest?.(OTHERS)) return null;
  return itemAt(toWorld(...at));
}

function hover(id) {
  state.hovered = id;
  draw(true);
  for (const f of hooks.hovered) f(id);
  if (id && !coarse) kinds[state.items.get(id).kind].use?.(state.nodes.get(id));
}

// What's pressed there: a finger comes out of nowhere, so the item (or a zone's name or edge)
// may only get its element now.
export function pressedOn({ target, clientX, clientY }) {
  const node = target.closest('.item, .generating'), inZones = target.closest('#zones');
  if (target.closest(OWN + ', #zone-sheet') || (node && !node.dataset.id) || (inZones && state.spaceHeld)) return target;
  const id = itemAt(toWorld(clientX, clientY));
  if (!id) {
    const other = !node && !inZones && !state.spaceHeld && hooks.offItems.some((f) => f(clientX, clientY));
    return other && document.elementFromPoint(clientX, clientY)?.closest('.zone-label, .zone-grip') || target;
  }
  if (node?.dataset.id === id) return target;
  hover(id);
  const now = document.elementFromPoint(clientX, clientY), its = state.nodes.get(id);
  return its.contains(now) ? now : its;
}
