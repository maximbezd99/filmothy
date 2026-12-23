// The wheel, a trackpad's scroll and pinch, and Safari's pinch events.

import { state } from '../core/state.js';
import { clamp } from '../lib/geometry.js';
import { viewport } from '../ui/dom.js';
import { draw } from './draw.js';
import { queueView, stopAnimation, zoomAt } from './view.js';

function wheel(e) {
  e.preventDefault();
  if (state.drag) return;
  stopAnimation();
  const unit = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? state.vpRect.height : 1;
  if (e.metaKey || e.ctrlKey || state.spaceHeld) {
    const pinch = e.ctrlKey && !e.metaKey && !state.spaceHeld;   // macOS reports a pinch as Ctrl and the wheel
    zoomAround(e, state.view.s * clamp(Math.exp(-e.deltaY * unit * (pinch ? 0.01 : 0.004)), 0.8, 1.25));
  } else {
    state.view.x -= e.deltaX * unit;
    state.view.y -= e.deltaY * unit;
    queueView();
  }
}

const zoomAround = (e, s) => zoomAt(e.clientX - state.vpRect.left, e.clientY - state.vpRect.top, s);

// Safari sends a whole pinch to the element it started on: if that went away (an item's, when
// the pointer rested on it), the rest would never arrive. So it stays (`state.pinched`).
let startScale = 1, endTimer = 0;
const pinchEnded = () => {
  clearTimeout(endTimer);
  if (state.pinched) { state.pinched = null; draw(true); }
};

export function install() {
  viewport.addEventListener('wheel', wheel, { passive: false });
  viewport.addEventListener('gesturestart', (e) => {
    e.preventDefault();
    state.pinched = e.target.closest?.('.item')?.dataset.id || null;
    startScale = state.view.s;
  });
  viewport.addEventListener('gestureend', (e) => { e.preventDefault(); pinchEnded(); });
  viewport.addEventListener('gesturechange', (e) => {
    e.preventDefault();
    clearTimeout(endTimer);
    endTimer = setTimeout(pinchEnded, 1000);   // its end may never come
    zoomAround(e, startScale * e.scale);
  });
  document.addEventListener('gesturestart', (e) => e.preventDefault());
  // A pinch over a menu or a panel doesn't zoom the page either; first, so that nothing that
  // keeps a wheel to itself lets one through.
  document.addEventListener('wheel', (e) => { if (e.ctrlKey) e.preventDefault(); }, { capture: true, passive: false });
}
