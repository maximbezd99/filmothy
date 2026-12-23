// The cards there are, kept on the graphics card.

import { state } from '../core/state.js';
import { coarse } from '../ui/dom.js';
import { signature } from './jobs.js';
import { surface } from './surface.js';

// Bytes of sharp cards. Phones have little memory, and the browser closes a page that takes too
// much of it, also if only for a moment.
const ROOM = coarse ? 50e6 : 220e6;

const cards = new Map();    // item id -> { small, big }, each { tex, w, h, k, want, px, py, x, y, sig, used }
const names = new Map();    // zone id -> { tex, w, h, look }
const failed = new Map();   // signature -> how often
let bytes = 0;              // of the sharp ones
let frame = 0;

export const nextFrame = () => { frame++; };
export const cardOf = (id) => cards.get(id);
export const nameOf = (zone) => names.get(zone);
export const nearlyFull = () => bytes > ROOM * .85;

// The one to show an item with at `k` pixels per board unit, or undefined.
export function cardFor(id, k) {
  const c = cards.get(id);
  const t = c && (c.big && (c.big.k < k * 2.5 || !c.small) ? c.big : c.small || c.big);
  if (t) t.used = frame;
  return t;
}

export function putCard(id, sharp, card) {
  const c = cards.get(id) || { small: null, big: null };
  cards.set(id, c);
  drop(c, sharp ? 'big' : 'small');
  c[sharp ? 'big' : 'small'] = Object.assign(card, { used: frame });
  if (sharp) bytes += sizeOf(card);
}

export function putName(zone, name) {
  if (names.has(zone)) surface.gpu.free(names.get(zone).tex);
  names.set(zone, name);
}

function drop(c, which) {
  if (!c[which]) return;
  surface.gpu.free(c[which].tex);
  if (which === 'big') bytes -= sizeOf(c.big);
  c[which] = null;
}
const sizeOf = (t) => t.w * t.h * 4;

export function dropGone() {
  for (const [id, c] of cards) if (!state.items.has(id)) { drop(c, 'small'); drop(c, 'big'); cards.delete(id); }
  const zones = new Set((state.board.zones || []).map((z) => z.id)).add('new');   // 'new': the one being drawn
  for (const [id, n] of names) if (!zones.has(id)) { surface.gpu.free(n.tex); names.delete(id); }
}

// Too much: the sharp ones that weren't seen for longest go.
export function makeRoom() {
  if (bytes <= ROOM) return;
  const old = [...cards.values()].filter((c) => c.big && c.small && c.big.used < frame - 1).sort((a, b) => a.big.used - b.big.used);
  for (const c of old) {
    if (bytes < ROOM * .8) break;
    drop(c, 'big');
  }
}

export function forgetDeck() {
  cards.clear();
  names.clear();
  bytes = 0;
}

export const noteFailure = (sig) => failed.set(sig, (failed.get(sig) || 0) + 1);

// It can't be a card (an SVG, say, can't be unpacked).
export const cantBeCard = (it) => failed.size > 0 && (failed.get(signature(it)) || 0) >= 3;

export const deckStats = () => ({
  names: names.size, cards: cards.size, big: [...cards.values()].filter((c) => c.big).length, mb: Math.round(bytes / 1e6),
});
