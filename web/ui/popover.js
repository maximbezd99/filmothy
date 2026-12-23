// A panel hanging from what opened it (a button, or a point { x, y } in the window), one at a
// time. It goes when something else is pressed, scrolled or zoomed, or with Escape.

import { clamp } from '../lib/geometry.js';
import { el, stopEvent, world } from './dom.js';

// The open one: { root, anchor, itemId, refresh, onClose, hover, cancelled }, or null.
export let current = null;

const DEFAULTS = {
  itemId: null,      // the board item it's for: that keeps its element meanwhile
  side: 'below',     // or 'above'; the other one if there's no room
  align: 'right',    // which edges line up, or 'left'
  shift: 0,          // px to the right
  gap: 8,            // px from the anchor
  margin: 12,        // px kept free at the window's edges
  scale: 1,
};

// Opened again from the same anchor, it closes.
export function open(anchor, options, build) {
  const same = current?.anchor === anchor;
  if (same && current.hover) { current.hover = false; return; }   // opened by hovering, then clicked: it stays
  close();
  if (same) return;
  const root = el('div', options.cls, { onpointerdown: (e) => { e.stopPropagation(); pin(); }, ondblclick: stopEvent, onwheel: stopEvent });
  root.addEventListener('keydown', pin);
  root.addEventListener('pointerenter', () => clearTimeout(timers.close));
  root.addEventListener('pointerleave', (e) => { if (e.pointerType === 'mouse') closeSoon(); });
  current = { ...DEFAULTS, ...options, root, anchor, refresh() {}, onClose: null, hover: false, cancelled: false };
  document.body.append(root);
  build(root, current);
  place();
}

export function close() {
  if (!current) return;
  const { root, onClose } = current;
  current = null;
  root.remove();
  onClose?.();
}

// Put it where it belongs; call it when its size changed.
export function place() {
  if (!current) return;
  const { root, anchor, side, align, shift, gap, margin, scale } = current;
  const at = anchor instanceof Element ? anchor.getBoundingClientRect() : new DOMRect(anchor.x, anchor.y, 0, 0);
  if (scale !== 1) Object.assign(root.style, { transformOrigin: '0 0', transform: `scale(${scale})` });
  const w = root.offsetWidth * scale, h = root.offsetHeight * scale;
  const left = (align === 'right' ? at.right - w : at.left) + shift;
  const above = at.top - gap - h, below = at.bottom + gap;
  const fitsAbove = above >= margin, fitsBelow = below + h <= window.innerHeight - margin;
  const top = side === 'above' ? (fitsAbove ? above : below) : fitsBelow || !fitsAbove ? below : above;
  root.style.left = clamp(left, margin, Math.max(margin, window.innerWidth - w - margin)) + 'px';
  root.style.top = clamp(top, margin, Math.max(margin, window.innerHeight - h - margin)) + 'px';
}

export function refresh() {
  if (!current) return;
  // Drawing it anew would take a name off the page while it's being typed, which saves it half done.
  const typing = document.activeElement;
  if (typing?.matches('.lb-name, .pg-input') && current.root.contains(typing)) return;
  current.refresh();
}

const pin = () => { if (current) current.hover = false; };

const timers = { open: 0, close: 0 };
function closeSoon() {
  clearTimeout(timers.close);
  timers.close = setTimeout(() => { if (current?.hover) close(); }, 280);
}

// A mouse resting on `btn` opens its panel too (`openIt`); it closes again when the mouse leaves
// both, unless it was clicked or typed in.
export function onHover(btn, openIt) {
  btn.addEventListener('pointerenter', (e) => {
    if (e.pointerType !== 'mouse' || e.buttons) return;
    clearTimeout(timers.close);
    clearTimeout(timers.open);
    if (current?.anchor === btn) return;
    // A pause, so that passing over the toolbar doesn't pop panels open; shorter from one to the next.
    timers.open = setTimeout(() => {
      if (!btn.isConnected || current?.anchor === btn || (current && !current.hover)) return;
      openIt();
      if (current?.anchor === btn) current.hover = true;
    }, current?.hover ? 60 : 180);
  });
  btn.addEventListener('pointerdown', () => clearTimeout(timers.open));
  btn.addEventListener('pointerleave', (e) => {
    if (e.pointerType !== 'mouse') return;
    clearTimeout(timers.open);
    if (current?.anchor === btn) closeSoon();
  });
}

export function install() {
  document.addEventListener('pointerdown', (e) => {
    if (!current || current.root.contains(e.target) || (current.anchor instanceof Element && current.anchor.contains(e.target))) return;
    close();
  }, true);
  document.addEventListener('keydown', (e) => {
    if (current && e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); current.cancelled = true; close(); }
  }, true);
  document.addEventListener('wheel', (e) => {
    if (current && !current.root.contains(e.target)) close();
  }, { capture: true, passive: true });
  window.addEventListener('resize', close);
  window.addEventListener('blur', () => { if (!current?.root.contains(document.activeElement)) close(); });
  // Panning or zooming moves the anchor away. (Other styles of the board's change a little after a zoom.)
  let shown = '';
  new MutationObserver(() => {
    if (world.style.transform === shown) return;
    shown = world.style.transform;
    close();
  }).observe(world, { attributes: true, attributeFilter: ['style'] });
}
