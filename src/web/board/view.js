// Panning and zooming the board, and remembering where it was.

import { hooks } from '../core/hooks.js';
import { placed } from '../core/screen.js';
import { contentBounds } from '../core/space.js';
import { state } from '../core/state.js';
import { scene } from '../gpu/scene.js';
import { clamp } from '../lib/geometry.js';
import { $, MOD, viewport, world } from '../ui/dom.js';
import { draw } from './draw.js';
import { sharpenSoon } from './images.js';

export const ZOOM_DEFAULT = 1;
export const ZOOM_MIN = 0.02;   // a page 30,000 px tall fits a screen at 3%
export const ZOOM_MAX = 3;
const STEPS = [0.02, 0.05, 0.1, 0.15, 0.25, 0.33, 0.5, 0.67, 0.8, 1, 1.25, 1.5, 2, 2.5, 3];
const PAN_MARGIN = 2000;        // board units of empty canvas between the content and the window's edge, at most
const FIT_PAD = 120;            // px around everything when it's shown at once
const SETTLED = 120;            // ms without a move that end a movement

const zoomLabel = $('#zoom-label'), zoomIn = $('#zoom-in'), zoomOut = $('#zoom-out');

export const measureViewport = () => { state.vpRect = viewport.getBoundingClientRect(); };

// Content smaller than the window stays fully in view.
function clampView(v) {
  const b = contentBounds();
  if (!b) return v;
  const m = PAN_MARGIN * v.s;
  const axis = (pos, b0, b1, size) => {
    const lo = size - m - b1 * v.s, hi = m - b0 * v.s;
    return clamp(pos, Math.min(lo, hi), Math.max(lo, hi));
  };
  return { s: v.s, x: axis(v.x, b.x0, b.x1, state.vpRect.width), y: axis(v.y, b.y0, b.y1, state.vpRect.height) };
}

// Runs on every step of a movement: only what each frame needs, the rest in hooks.viewSettled.
export function applyView() {
  Object.assign(state.view, clampView(state.view));
  const at = placed();
  world.style.transform = `translate(${at.x}px, ${at.y}px) scale(${state.view.s})`;
  state.moveDue = false;
  const starts = !state.moving;
  state.moving = true;
  settleSoon();
  if (starts && state.hovered) {
    state.hovered = null;
    for (const f of hooks.hovered) f(null);
  }
  showZoom();
  scaleOverlays();
  for (const f of hooks.viewMoved) f(starts);
  if (!draw(starts)) scene.render();
  saveViewSoon();
  sharpenSoon();
}

let settleTimer = 0;
function settleSoon() {
  clearTimeout(settleTimer);
  settleTimer = setTimeout(() => {
    if (state.moveDue) return;   // a slow frame: it still moves
    state.moving = false;
    for (const f of hooks.viewSettled) f();
  }, SETTLED);
}

let shownPercent = null;
function showZoom() {
  const percent = Math.round(state.view.s * 100);
  if (percent === shownPercent) return;
  shownPercent = percent;
  zoomLabel.textContent = percent + '%';
  zoomIn.disabled = state.view.s >= ZOOM_MAX - 1e-6;
  zoomOut.disabled = state.view.s <= ZOOM_MIN + 1e-6;
}

// --inv keeps toolbars, outlines and tags the same size on screen. Changing it restyles all
// that's below, so during a zoom only the selected item follows; the rest does once it stops.
let shownInv = null, invTimer = 0;
function scaleOverlays() {
  const inv = 1 / state.view.s;
  if (inv === shownInv) return;
  if (state.selectedId) state.nodes.get(state.selectedId)?.style.setProperty('--inv', inv);
  clearTimeout(invTimer);
  invTimer = setTimeout(() => {
    shownInv = 1 / state.view.s;
    world.style.setProperty('--inv', shownInv);
  }, shownInv === null ? 0 : 160);
}

// Wheel, pinch and finger events can arrive faster than the screen refreshes: once per frame.
export function queueView() {
  if (state.moveDue) return;
  state.moveDue = true;
  requestAnimationFrame(() => { if (state.moveDue) applyView(); });
}

let saveTimer;
function saveViewSoon() {
  clearTimeout(saveTimer);
  saveTimer = setTimeout(saveViewNow, 300);
}

function viewKey() {
  const { board, currentPage: page } = state;
  return 'view:' + board.path + (page && page !== board.pages?.[0]?.id ? '#' + page : '');
}

export function saveViewNow() {
  try { if (state.board) localStorage.setItem(viewKey(), JSON.stringify(state.view)); } catch {}
}

function savedView() {
  try {
    const v = JSON.parse(localStorage.getItem(viewKey()));
    return v && isFinite(v.x) && isFinite(v.y) && v.s > 0 ? v : null;
  } catch { return null; }
}

export function restoreView() {
  const v = savedView();
  if (!v) return false;
  Object.assign(state.view, { x: v.x, y: v.y, s: clamp(v.s, ZOOM_MIN, ZOOM_MAX) });
  applyView();
  return true;
}

function zoomTarget(cx, cy, s) {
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
  stopAnimation();
  target = clampView(target);
  const from = { ...state.view }, t0 = performance.now();
  const step = (now) => {
    const p = Math.min(1, (now - t0) / 240), e = 1 - Math.pow(1 - p, 3);
    state.view.s = from.s * Math.pow(target.s / from.s, e);
    state.view.x = from.x + (target.x - from.x) * e;
    state.view.y = from.y + (target.y - from.y) * e;
    applyView();
    if (p < 1) anim = requestAnimationFrame(step);
  };
  anim = requestAnimationFrame(step);
}

export function zoomStep(dir) {
  const cur = state.view.s;
  const next = dir > 0 ? STEPS.find((s) => s > cur + 0.01) ?? ZOOM_MAX : STEPS.findLast((s) => s < cur - 0.01) ?? ZOOM_MIN;
  zoomTo(next);
}

export const zoomTo = (s) => animateTo(zoomTarget(state.vpRect.width / 2, state.vpRect.height / 2, s));

function viewOf(s, b) {
  const w = state.vpRect.width, h = state.vpRect.height;
  if (!b) return { x: w / 2, y: h / 2, s };
  return { s, x: w / 2 - ((b.x0 + b.x1) / 2) * s, y: h / 2 - ((b.y0 + b.y1) / 2) * s };
}

export function centerContent(s) {
  Object.assign(state.view, viewOf(s, contentBounds()));
  applyView();
}

export function fit() {
  const b = contentBounds();
  if (!b) return animateTo(viewOf(ZOOM_DEFAULT, null));
  const s = Math.min(
    (state.vpRect.width - FIT_PAD * 2) / (b.x1 - b.x0 || 1),
    (state.vpRect.height - FIT_PAD * 2) / (b.y1 - b.y0 || 1),
    ZOOM_DEFAULT,
  );
  animateTo(viewOf(clamp(s, ZOOM_MIN, ZOOM_MAX), b));
}

// Bring a box into view with room around it, keeping the zoom if that shows it comfortably.
export function showBox(b, covered) {
  const w = viewport.clientWidth - covered, h = viewport.clientHeight;
  const roomy = Math.min((w * 0.6) / (b.x1 - b.x0 || 1), (h * 0.6) / (b.y1 - b.y0 || 1));
  let s = Math.min(roomy, ZOOM_DEFAULT);
  if (state.view.s <= roomy && state.view.s >= s * 0.6) s = state.view.s;
  const to = viewOf(clamp(s, ZOOM_MIN, ZOOM_MAX), b);
  animateTo({ ...to, x: to.x - covered / 2 });
}

export function install() {
  measureViewport();
  window.addEventListener('resize', measureViewport);
  zoomIn.onclick = () => zoomStep(1);
  zoomOut.onclick = () => zoomStep(-1);
  zoomLabel.onclick = fit;
  $('#nav-hint').textContent = `Scroll to move around · hold ${MOD} or Space and scroll to zoom`;
  hooks.viewSettled.push(() => draw(true));
  new ResizeObserver(() => { measureViewport(); if (scene) draw(true); }).observe(viewport);
}
