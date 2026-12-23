import { hooks } from '../core/hooks.js';
import { toWorld } from '../core/screen.js';
import { state } from '../core/state.js';
import { viewport } from '../ui/dom.js';
import { follow, moreFingers, press, release } from './drag.js';
import { editWords, newText } from './edit.js';
import { kinds } from './kinds.js';
import { lookAgain, pointerLeft, pointerMoved, pressedOn } from './point.js';

// These have a pointerdown of their own.
const GRIPS = '.vid-bar, .zone-label, .zone-grip';

// Before anything else gets it: an item lies over the edges and names of zones, and what's
// pressed may have no element yet.
function redirect(e) {
  if (moreFingers(e)) return;
  const target = pressedOn(e);
  if (target === e.target) return;
  if (e.target.closest('#zones')) e.stopPropagation();
  e._seen = true;
  const grip = target.closest(GRIPS), button = target.closest('button');
  if (grip) {
    const { pointerId, pointerType, isPrimary, button: which, buttons, clientX, clientY } = e;
    const init = { pointerId, pointerType, isPrimary, button: which, buttons, clientX, clientY, bubbles: true, cancelable: true };
    grip.dispatchEvent(new PointerEvent('pointerdown', init));
    e.preventDefault();
  } else if (button) {
    e.preventDefault();
    clickOnRelease(button, e);
  } else press(e, target);
}

function clickOnRelease(button, e) {
  document.addEventListener('pointerup', (u) => {
    if (u.pointerId === e.pointerId && Math.hypot(u.clientX - e.clientX, u.clientY - e.clientY) < 10) button.click();
  }, { once: true });
}

function doubleAt(clientX, clientY) {
  // Not the event's target: that's the viewport, which took the pointer when it was pressed.
  const there = document.elementFromPoint(clientX, clientY);
  if (!there || !viewport.contains(there)) return;
  const target = pressedOn({ target: there, clientX, clientY });
  if (state.locked || target.closest('[contenteditable], .tools')) return;
  const node = target.closest('.item'), it = state.items.get(node?.dataset.id);
  if (!node) {
    const p = toWorld(clientX, clientY);
    newText({ x: p.x, y: p.y - 18 });
  } else if (it && !kinds[it.kind].doubled?.(it, target)) editWords(it.id);
}

export function install() {
  let doubleTapped = -Infinity;
  const up = (e) => release(e, (x, y) => { doubleTapped = performance.now(); doubleAt(x, y); });
  viewport.addEventListener('pointermove', (e) => { pointerMoved(e); follow(e); });
  viewport.addEventListener('pointerleave', pointerLeft);
  viewport.addEventListener('pointerdown', redirect, true);
  viewport.addEventListener('pointerdown', (e) => { if (!e._seen) press(e, e.target); });
  viewport.addEventListener('pointerup', up);
  viewport.addEventListener('pointercancel', up);
  viewport.addEventListener('dblclick', (e) => { if (performance.now() - doubleTapped >= 600) doubleAt(e.clientX, e.clientY); });
  hooks.viewSettled.push(lookAgain);
}
