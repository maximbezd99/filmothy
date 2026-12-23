// The board, drawn by the graphics card: each item is a picture ("card") that's made once and then only moved.

import { hooks } from '../core/hooks.js';
import { placed } from '../core/screen.js';
import { boxes, byDepth } from '../core/space.js';
import { state, testing } from '../core/state.js';
import { inside, pictureHeight } from '../lib/geometry.js';
import { isDisabled } from '../lib/item.js';
import { cardFor, cardOf, deckStats, forgetDeck, nextFrame } from './deck.js';
import { signature } from './jobs.js';
import {
  anyArrived, cantBeDrawn, forgetMaking, heightOfCard, makingStats, markStale, plan, startMaking, takeArrived, zoneName,
} from './making.js';
import { CARD_PAD } from './paint.js';
import { fitSurface, startSurface, surface } from './surface.js';
import { followTheme, mix, rgb, theme } from './theme.js';

const GRID = 24;                // board units between dots
export const NARROW_ZONE = 60;  // screen px: a zone narrower than this shows no name
const CORNER = { image: 3, video: 3, timeline: 6, audio: 12, character: 14, making: 6 };   // board units, as in the page's stylesheets

// Set once the graphics card is ready (see startScene); null until then, and where there's none.
export let scene = null;

let due = false, unseen = false;           // a frame is asked for; there's something new to see
let inOrder = null;                        // the items, lowest first
let caught = new Set(), caughtInk = '';    // the items in a zone that's being drawn or moved
let zones = [];                            // see scene.setZones
const drawn = new Set();                   // ids of the items drawn as cards the last time
const decoded = new WeakMap();             // img -> the address whose picture it can show at once

// Gets the graphics card and the worker that makes cards. `redraw()` is called when which items
// need an element may have changed.
export async function startScene(redraw) {
  followTheme(changed);
  await startMaking({ tick, show: () => { unseen = true; }, redraw });
  for (const h of [hooks.itemRender, hooks.pageShown, hooks.boardShown]) h.push(changed);
  if (!await startSurface({ lost: () => { forgetDeck(); forgetMaking(); }, back: changed })) return;
  hooks.itemPlaced.push(dirty);
  scene = {
    render, dirty, drawn, heightOfCard,
    changed() { changed(); if (testing.allElements) redraw(); },
    needs: cantBeDrawn,   // (item): it's shown by its element, always
    has: (id) => !!cardOf(id),
    // Its card looks as the item does now, sharp: an element for it can go.
    fresh(it) {
      const t = cardOf(it.id)?.big;
      return !!t && t.want === state.view.s * surface.dpr && t.sig === signature(it);
    },
    // Outline the items a zone catches; `ink`: its color.
    caught(ids, ink) { caught = ids; caughtInk = /^#\w{6}$/.test(ink || '') ? ink : ''; dirty(); },
    // The page's zones, lowest first: { id, x, y, w, h, name, color, ink, skip, selected }.
    setZones(list) { zones = list; dirty(); },
    stats: () => ({ caught: caught.size, ...deckStats(), ...makingStats(), lost: surface.lost }),
    lose: () => surface.gpu.lose(),
  };
}

function changed() { inOrder = null; markStale(); dirty(); }

function dirty() { unseen = true; tick(); }

function tick() {
  if (due) return;
  due = true;
  requestAnimationFrame(() => {
    if (!due) return;
    due = false;
    if (surface.gpu && !surface.lost) takeArrived();
    if (state.moveDue) return;   // that draws it too
    if (unseen) return render();
    if (anyArrived()) tick();
    plan();
  });
}

function render() {
  due = unseen = false;
  if (!surface.gpu || surface.lost || !state.board || !state.vpRect.width || !state.vpRect.height) return;
  fitSurface();
  takeArrived();
  const at = placed(), { dpr } = surface;
  const v = { s: state.view.s, k: state.view.s * dpr, x: Math.round(at.x * dpr), y: Math.round(at.y * dpr), dpr };
  const list = [...zoneFrames(v), ...zoneNames(v)];
  const waiting = addItems(list, v);
  surface.gpu.draw({ bg: rgb(theme.bg), ink: rgb(theme.dot), dots: dots(v) }, list);
  nextFrame();
  if (waiting) setTimeout(dirty, 30);
  if (anyArrived()) tick();
  plan();
}

function dots({ s, dpr }) {
  let gap = GRID * s;
  while (gap < 16) gap *= 2;
  while (gap >= 32) gap /= 2;
  const start = (v) => (v % (2 * gap) + 2 * gap) % (2 * gap) - 2 * gap;
  return { x: start(state.view.x) * dpr, y: start(state.view.y) * dpr, gap: gap * dpr, r: 1.1 * dpr, fine: (gap - 16) / 16 };
}

function* zoneFrames({ k, x, y, dpr }) {
  const { width, height } = surface.canvas;
  for (const z of zones) {
    const q = { x: z.x * k + x, y: z.y * k + y, w: z.w * k, h: z.h * k };
    if (q.x > width || q.y > height || q.x + q.w < 0 || q.y + q.h < 0) continue;
    yield {
      ...q, ink: rgb(z.color || '#888888'), line: z.selected ? 1 : .55, fill: z.skip ? 0 : .05,
      width: 1.5 * dpr, dash: z.skip ? 5 * dpr : 0, radius: z.skip ? 0 : 6 * dpr,
    };
  }
}

function* zoneNames({ s, k, x, y, dpr }) {
  for (const z of zones) {
    const t = z.w * s >= NARROW_ZONE && zoneName(z, z.w * s);
    if (t) yield { tex: t.tex, x: Math.round(z.x * k + x), y: Math.round(z.y * k + y - 31 * dpr), w: t.w, h: t.h, alpha: 1, gray: 0 };
  }
}

// The items on screen, then the outlines around some. -> true if an element's picture isn't there yet
function addItems(list, v) {
  const seen = {
    x0: -state.view.x / v.s - CARD_PAD, y0: -state.view.y / v.s - CARD_PAD,
    x1: (surface.w - state.view.x) / v.s + CARD_PAD, y1: (surface.h - state.view.y) / v.s + CARD_PAD,
  };
  const outlines = [];
  let waiting = false;
  drawn.clear();
  inOrder ||= [...state.items.values()].sort(byDepth);
  for (const it of inOrder) {
    const b = boxes.get(it.id);
    if (!inside(b, seen)) continue;
    outlines.push(...outlinesOf(it, b.y1 - b.y0));
    const node = state.nodes.get(it.id);
    if (node?._real) {
      if (shows(node, it)) continue;
      waiting = true;
    }
    const q = itemPicture(it, v);
    if (q) list.push(q);
  }
  list.push(...outlines);
  return waiting;
}

function itemPicture(it, v) {
  const t = cardFor(it.id, v.k);
  if (!t) return it.kind === 'text' ? null : itemPlace(it, v);
  drawn.add(it.id);
  const off = isDisabled(it), x = it.x - CARD_PAD, y = it.y - CARD_PAD;
  const q = { tex: t.tex, alpha: off ? (it.id === state.selectedId ? .62 : .5) : 1, gray: off ? .85 : 0, small: t.k > v.k * 1.3 };
  // Made for just this size: pixel on pixel, so it's as sharp as the page's own.
  if (t.k === v.k) return { ...q, x: Math.floor(x * v.k) + v.x, y: Math.floor(y * v.k) + v.y, w: t.w, h: t.h };
  const z = v.k / t.k;
  return { ...q, x: x * v.k - t.px * z + v.x, y: y * v.k - t.py * z + v.y, w: t.w * z, h: t.h * z };
}

// Where one whose card isn't there yet will be.
const itemPlace = (it, v) => ({
  x: it.x * v.k + v.x, y: it.y * v.k + v.y, w: it.w * v.k, h: pictureHeight(it) * v.k,
  ink: mix(theme.ink, theme.bg, .07), line: 0, fill: 1, width: 0, dash: 0, radius: 3 * v.k,
});

function* outlinesOf(it, h) {
  // Rounded as the item's own corner is, gap and all: the two curves run side by side.
  const r = (CORNER[it.kind] ?? 0) * state.view.s;
  if (caught.has(it.id)) yield around(it, h, 4, 2, r ? r + 4 : 5, caughtInk || theme.accent, .75);
  if (it.id === state.selectedId) yield around(it, h, 5, 1.5, r ? r + 5 : 4, theme.accent, 1);
}

// `gap`, `width` and `radius` are the same on screen at any zoom.
function around(it, h, gap, width, radius, ink, line) {
  const { dpr } = surface, k = state.view.s * dpr, g = gap * dpr, at = placed();
  return {
    x: (it.x * state.view.s + at.x) * dpr - g, y: (it.y * state.view.s + at.y) * dpr - g, w: it.w * k + 2 * g, h: h * k + 2 * g,
    ink: rgb(ink), line, fill: 0, width: width * dpr, dash: 0, radius: radius * dpr,
  };
}

// Is an element's own picture on the screen? Until then its card is drawn behind it.
function shows(node, it) {
  if (it.kind === 'video') return !node.querySelector('.vid.waiting');
  if (it.kind !== 'image') return true;
  const img = node.querySelector('img'), src = img?.getAttribute('src');
  if (!src || !img.classList.contains('loaded')) return false;
  if (decoded.get(img) === src) return true;
  if (img.complete) img.decode().catch(() => {}).then(() => { decoded.set(img, src); });
  return false;
}
