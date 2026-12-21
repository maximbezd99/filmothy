// Popover menus: in screen space, one at a time, hanging from the button that opened
// them (the tag, page, zone and reference menus). A mouse resting on the button opens
// its menu too (hoverMenu).

import { clamp } from '../lib/geometry.js';
import { el, stopEvent, world } from './dom.js';

export let lbMenu = null;   // { root, anchor, itemId, refresh }

// Redraw an open menu after an outside change, unless a tag name is being edited.
export function lbSoftRefresh() {
  if (!lbMenu) return;
  const a = document.activeElement;
  if (a?.classList.contains('lb-name') && lbMenu.root.contains(a)) return;
  lbMenu.refresh();
}

export function lbClose() {
  if (!lbMenu) return;
  const { root, onClose } = lbMenu;
  lbMenu = null;
  root.remove();
  onClose?.();
}

export function lbPlace() {
  if (!lbMenu) return;
  const { root, anchor } = lbMenu;
  const r = anchor.getBoundingClientRect();
  const pad = 12, gap = 8;
  const w = root.offsetWidth, h = root.offsetHeight;
  const vw = window.innerWidth, vh = window.innerHeight;
  let left = r.right - w;                          // line up with the button's right edge
  left = clamp(left, pad, Math.max(pad, vw - w - pad));
  let top = r.bottom + gap;                        // prefer below the button
  if (top + h > vh - pad && r.top - gap - h >= pad) top = r.top - gap - h;
  top = clamp(top, pad, Math.max(pad, vh - h - pad));
  root.style.left = left + 'px';
  root.style.top = top + 'px';
}

// Open a menu under `anchor` (a toolbar button). Clicking the same button again closes it.
export function lbOpen(anchor, itemId, cls, build) {
  const same = lbMenu && lbMenu.anchor === anchor;
  // Opened by hovering, then clicked: keep it open (it stays until a click elsewhere).
  if (same && lbMenu.hover) { lbMenu.hover = false; return; }
  lbClose();
  if (same) return;
  const root = el('div', 'lb-pop ' + cls, { onpointerdown: (e) => { e.stopPropagation(); if (lbMenu) lbMenu.hover = false; }, ondblclick: stopEvent, onwheel: stopEvent });
  root.addEventListener('keydown', () => { if (lbMenu) lbMenu.hover = false; });
  root.addEventListener('pointerenter', () => clearTimeout(lbHover.close));
  root.addEventListener('pointerleave', (e) => { if (e.pointerType === 'mouse') lbHoverClose(); });
  lbMenu = { root, anchor, itemId, refresh() {} };
  document.body.append(root);
  build(root, lbMenu);
  lbPlace();
}

// Toolbar buttons with a menu open it when the mouse rests on them, and it
// closes again when the mouse leaves both (unless it was clicked or typed in).
const lbHover = { open: 0, close: 0 };
function lbHoverClose() {
  clearTimeout(lbHover.close);
  lbHover.close = setTimeout(() => { if (lbMenu?.hover) lbClose(); }, 280);
}
export function hoverMenu(btn, open) {
  btn.addEventListener('pointerenter', (e) => {
    if (e.pointerType !== 'mouse' || e.buttons) return;
    clearTimeout(lbHover.close);
    clearTimeout(lbHover.open);
    if (lbMenu?.anchor === btn) return;
    // Quick when moving between menu buttons; a short pause otherwise, so
    // passing over the toolbar doesn't pop menus open.
    const fromMenu = !!lbMenu?.hover;
    lbHover.open = setTimeout(() => {
      if (!btn.isConnected || lbMenu?.anchor === btn) return;
      if (lbMenu && !lbMenu.hover) return;   // a pinned menu stays until clicked away
      open();
      if (lbMenu?.anchor === btn) lbMenu.hover = true;
    }, fromMenu ? 60 : 180);
  });
  // A click decides by itself (open / pin / close): drop a pending hover-open.
  btn.addEventListener('pointerdown', () => clearTimeout(lbHover.open));
  btn.addEventListener('pointerleave', (e) => {
    if (e.pointerType !== 'mouse') return;
    clearTimeout(lbHover.open);
    if (lbMenu?.anchor === btn) lbHoverClose();
  });
}

// Clicks, keys, wheel and moves elsewhere close the menu.
export function install() {
  document.addEventListener('pointerdown', (e) => {
    if (!lbMenu) return;
    if (lbMenu.root.contains(e.target) || lbMenu.anchor.contains(e.target)) return;
    lbClose();
  }, true);
  document.addEventListener('keydown', (e) => {
    if (lbMenu && e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); lbMenu.cancelled = true; lbClose(); }
  }, true);
  document.addEventListener('wheel', (e) => {
    if (lbMenu && !lbMenu.root.contains(e.target)) lbClose();
  }, { capture: true, passive: true });
  window.addEventListener('resize', lbClose);
  window.addEventListener('blur', () => { if (!lbMenu?.root.contains(document.activeElement)) lbClose(); });
  // Panning or zooming moves the button away from the menu: close it.
  new MutationObserver(lbClose).observe(world, { attributes: true, attributeFilter: ['style'] });
}
