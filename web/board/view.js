// The view: panning and zooming the board, keeping it near what's on it, and
// remembering where it was (per board and page).

import { hooks } from '../core/hooks.js';
import { state } from '../core/state.js';
import { scene } from '../gpu/scene.js';
import { clamp } from '../lib/geometry.js';
import { showChipsOf } from '../organize/tags.js';
import { layZones, pointZone, zoneBoxes } from '../organize/zones.js';
import { $, MOD, viewport, world } from '../ui/dom.js';
import { boxes, draw } from './draw.js';
import { queueSizes } from './images.js';
import { repoint } from './pointer.js';
import { queueToolsFit, select } from './select.js';

// ---------- settings ----------

export const ZOOM_DEFAULT = 1;     // boards open at 100%
export const ZOOM_MIN = 0.02;   // (far enough to see a whole long page: 30,000 px tall fits a screen at 3%)
export const ZOOM_MAX = 3;
export const GRID = 24;            // dot spacing at 100%
const PAN_MARGIN = 2000;    // max empty canvas space (at 100% zoom: px) between the content and the window edge


// The viewport's position on the page. Kept up to date here, because measuring
// it on every pointer move forces the browser to lay out the page each time.
export const measureViewport = () => { state.vpRect = viewport.getBoundingClientRect(); };

// ---------- view: pan & zoom ----------

const zoomLabel = $('#zoom-label');

// Content bounds are cached and recomputed only after items change.
let boundsCache;
export const boundsChanged = () => { boundsCache = undefined; };

/// Keep the view from drifting too far from the content: at most PAN_MARGIN of
/// empty canvas between content and the window edge (so it scales with zoom).
/// Content smaller than the window stays fully in view instead.
function clampView(v) {
  if (boundsCache === undefined) boundsCache = contentBounds();
  const b = boundsCache;
  if (!b) return v;
  const m = PAN_MARGIN * v.s;                  // margin in canvas units, shown on screen
  const axis = (pos, b0, b1, size) => {
    const lo = size - m - b1 * v.s;            // far edge reaches the margin
    const hi = m - b0 * v.s;                   // near edge reaches the margin
    return clamp(pos, Math.min(lo, hi), Math.max(lo, hi));
  };
  return {
    s: v.s,
    x: axis(v.x, b.x0, b.x1, state.vpRect.width),
    y: axis(v.y, b.y0, b.y1, state.vpRect.height),
  };
}

// Called on every pan/zoom step (once per frame: see queueView), so keep it cheap:
// the graphics card draws the items at their new places, and the few elements there
// are move along. Everything else is updated when its value changes, or shortly after
// the movement stops.
let shownZoom = null, shownInv = null, invTimer = 0;
export let movingTimer = 0;
const zoomIn = $('#zoom-in'), zoomOut = $('#zoom-out');
// Where the board is put: on whole pixels, so that text looks the same wherever it is.
export function placed() {
  const r = window.devicePixelRatio || 1;
  return { x: Math.round(state.view.x * r) / r, y: Math.round(state.view.y * r) / r };
}

export function applyView() {
  Object.assign(state.view, clampView(state.view));
  const at = placed();
  world.style.transform = `translate(${at.x}px, ${at.y}px) scale(${state.view.s})`;
  viewQueued = false;
  const starts = !movingTimer;
  clearTimeout(movingTimer);
  movingTimer = setTimeout(() => {
    if (viewQueued) return;   // (a slow frame: it still moves, and applyView sets this again)
    movingTimer = 0;
    repoint();
    draw(true);
    if (state.selectedId && !state.locked) queueToolsFit();   // measuring forces a layout: only once stopped
    for (const f of hooks.viewSettled) f();
  }, 120);
  if (starts) pointZone(null);
  if (starts && state.hovered) { state.hovered = null; showChipsOf(null); }
  const pct = Math.round(state.view.s * 100);
  if (pct !== shownZoom) {
    shownZoom = pct;
    zoomLabel.textContent = pct + '%';
    zoomIn.disabled = state.view.s >= ZOOM_MAX - 1e-6;
    zoomOut.disabled = state.view.s <= ZOOM_MIN + 1e-6;
  }
  // --inv keeps toolbars, outlines and tags the same size on screen. Changing it
  // restyles what's below, so during a zoom only the selected item follows; the
  // rest does once it stops.
  if (1 / state.view.s !== shownInv) {
    if (state.selectedId) state.nodes.get(state.selectedId)?.style.setProperty('--inv', 1 / state.view.s);
    clearTimeout(invTimer);
    invTimer = setTimeout(() => {
      shownInv = 1 / state.view.s;
      world.style.setProperty('--inv', shownInv);
    }, shownInv === null ? 0 : 160);
  }
  layZones();
  if (!draw(starts)) scene.render();
  saveViewSoon();
  queueSizes();
}
// Wheel, pinch and finger events can arrive faster than the screen refreshes: apply at most once per frame.
export let viewQueued = false;
export function queueView() {
  if (viewQueued) return;
  viewQueued = true;
  requestAnimationFrame(() => { if (viewQueued) applyView(); });
}

let saveViewTimer;
function saveViewSoon() {
  clearTimeout(saveViewTimer);
  saveViewTimer = setTimeout(saveViewNow, 300);
}

const viewKey = () => 'view:' + state.board.path + (state.currentPage && state.currentPage !== state.board.pages?.[0]?.id ? '#' + state.currentPage : '');
export function saveViewNow() {
  try { if (state.board) localStorage.setItem(viewKey(), JSON.stringify(state.view)); } catch {}
}

export function restoreView() {
  try {
    const v = JSON.parse(localStorage.getItem(viewKey()));
    if (v && isFinite(v.x) && isFinite(v.y) && v.s > 0) {
      Object.assign(state.view, { x: v.x, y: v.y, s: clamp(v.s, ZOOM_MIN, ZOOM_MAX) });
      applyView();
      return true;
    }
  } catch {}
  return false;
}

export function zoomTarget(cx, cy, s) {
  s = clamp(s, ZOOM_MIN, ZOOM_MAX);
  const k = s / state.view.s;
  return { x: cx - (cx - state.view.x) * k, y: cy - (cy - state.view.y) * k, s };
}

export function zoomAt(cx, cy, s) {
  Object.assign(state.view, zoomTarget(cx, cy, s));
  queueView();
}

let anim = 0;
export const stopAnimation = () => cancelAnimationFrame(anim);
export function animateTo(target) {
  cancelAnimationFrame(anim);
  target = clampView(target);
  const from = { ...state.view };
  const t0 = performance.now();
  const step = (now) => {
    const p = Math.min(1, (now - t0) / 240);
    const e = 1 - Math.pow(1 - p, 3);
    state.view.s = from.s * Math.pow(target.s / from.s, e);
    state.view.x = from.x + (target.x - from.x) * e;
    state.view.y = from.y + (target.y - from.y) * e;
    applyView();
    if (p < 1) anim = requestAnimationFrame(step);
  };
  anim = requestAnimationFrame(step);
}

export function zoomStep(dir) {
  const steps = [0.02, 0.05, 0.1, 0.15, 0.25, 0.33, 0.5, 0.67, 0.8, 1, 1.25, 1.5, 2, 2.5, 3];
  const cur = state.view.s;
  const next = dir > 0
    ? steps.find((s) => s > cur + 0.01) ?? ZOOM_MAX
    : [...steps].reverse().find((s) => s < cur - 0.01) ?? ZOOM_MIN;
  animateTo(zoomTarget(state.vpRect.width / 2, state.vpRect.height / 2, next));
}

export function toWorld(clientX, clientY) {
  const r = state.vpRect;
  return { x: (clientX - r.left - state.view.x) / state.view.s, y: (clientY - r.top - state.view.y) / state.view.s };
}

export function viewCenter() {
  return toWorld(state.vpRect.width / 2, state.vpRect.height / 2);
}

function contentBounds() {
  let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
  for (const b of [...boxes.values(), ...zoneBoxes()]) {
    x0 = Math.min(x0, b.x0);
    y0 = Math.min(y0, b.y0);
    x1 = Math.max(x1, b.x1);
    y1 = Math.max(y1, b.y1);
  }
  return isFinite(x0) ? { x0, y0, x1, y1 } : null;
}

function viewFor(s, b) {
  const w = state.vpRect.width, h = state.vpRect.height;
  if (!b) return { x: w / 2, y: h / 2, s };
  return {
    s,
    x: w / 2 - ((b.x0 + b.x1) / 2) * s,
    y: h / 2 - ((b.y0 + b.y1) / 2) * s,
  };
}

/// Center the content at a given zoom (used when a board is first opened).
export function centerContent(s) {
  Object.assign(state.view, viewFor(s, contentBounds()));
  applyView();
}

/// Zoom to show everything (never past 100%).
export function fit() {
  const b = contentBounds();
  if (!b) return animateTo(viewFor(ZOOM_DEFAULT, null));
  const pad = 120;
  const s = clamp(Math.min(
    (state.vpRect.width - pad * 2) / (b.x1 - b.x0 || 1),
    (state.vpRect.height - pad * 2) / (b.y1 - b.y0 || 1),
    ZOOM_DEFAULT,
  ), ZOOM_MIN, ZOOM_MAX);
  animateTo(viewFor(s, b));
}

// ---------- moving the view to an item ----------

// `covered`: px on the right that a panel covers; the item goes in the middle of the rest.
export function focusItem(id, covered = 0) {
  if (!state.items.has(id)) return false;
  select(id);
  // (drawn now, if it wasn't: its real height is known)
  const { x0, y0, x1 } = boxes.get(id), b = { x0, y0, x1, y1: y0 + Math.max(state.nodes.get(id).offsetHeight, 1) };
  const W = viewport.clientWidth - covered, H = viewport.clientHeight;
  // Show the whole image with room around it, never closer than 100%.
  const fitS = Math.min((W * 0.6) / (b.x1 - b.x0 || 1), (H * 0.6) / (b.y1 - b.y0 || 1));
  let s = Math.min(fitS, ZOOM_DEFAULT);
  // If the current zoom already shows it comfortably, keep it.
  if (state.view.s <= fitS && state.view.s >= s * 0.6) s = state.view.s;
  const to = viewFor(clamp(s, ZOOM_MIN, ZOOM_MAX), b);
  animateTo({ ...to, x: to.x - covered / 2 });
  return true;
}

// Keeping the viewport's place measured, and the zoom buttons.
export function install() {
  measureViewport();
  window.addEventListener('resize', measureViewport);
  zoomIn.onclick = () => zoomStep(1);
  zoomOut.onclick = () => zoomStep(-1);
  zoomLabel.onclick = fit;
  $('#nav-hint').textContent = `Scroll to move around · hold ${MOD} or Space and scroll to zoom`;
  new ResizeObserver(() => { measureViewport(); if (scene) draw(true); }).observe(viewport);
}
