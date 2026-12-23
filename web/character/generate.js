// Generating a character's reference sheet beside its card. Its prompt is written for one shape, so
// there's nothing to choose but the model.

import { animateTo } from '../board/view.js';
import { boxes } from '../core/space.js';
import { gen, state } from '../core/state.js';
import { generateImage } from '../generate/images.js';
import { openGen } from '../generate/panel.js';
import { inside } from '../lib/geometry.js';
import { ratio } from '../lib/models.js';
import { toast } from '../ui/dom.js';
import { signInModal } from '../ui/sign-in.js';
import { viewOf } from './edit.js';
import { SHAPE, current, load } from './model.js';
import { styleName } from './parts.js';

const WIDTH = 480, GAP = 40;   // board units: the picture's width, and what's kept free around it
const EDGE = 24;               // px between it and the window's edges
const TWICE = 700;             // ms in which a second press is a double click: it makes, and costs, one

// Beside the card, then down, then further right.
function freePlace(it, h) {
  const taken = [...boxes].filter(([id]) => id !== it.id).map(([, b]) => b);
  for (let x = it.x + it.w + GAP; ; x += WIDTH + GAP) {
    for (let y = it.y; y < it.y + 3 * (h + GAP);) {
      const spot = { x0: x, y0: y, x1: x + WIDTH, y1: y + h }, hit = taken.filter((b) => inside(b, spot));
      if (!hit.length) return spot;
      y = Math.max(...hit.map((b) => b.y1)) + GAP;
    }
  }
}

// Move the board just enough to see `b`.
function reveal(b) {
  const { x, y, s } = state.view, { width, height } = state.vpRect;
  const by = (from, to, room) => (from < EDGE ? EDGE - from : to > room - EDGE ? Math.max(room - EDGE - to, EDGE - from) : 0);
  const dx = by(x + b.x0 * s, x + b.x1 * s, width), dy = by(y + b.y0 * s, y + b.y1 * s, height);
  if (dx || dy) animateTo({ s, x: x + dx, y: y + dy });
}

// What generateImage and openGen take, and the place it goes to; null if the character is gone.
async function sheetOf(id) {
  const view = await viewOf(id), it = state.items.get(id);
  if (!it) return null;
  const { prompt, aspect_ratio: aspect } = view, h = Math.round(WIDTH / ratio(aspect)), spot = freePlace(it, h);
  const title = `${view.name || 'Character'} · ${styleName(view.character.style)}`;
  return { spot, job: { prompt, aspect, title, refs: [], model: current()?.id, at: { x: spot.x0 + WIDTH / 2, y: spot.y0 + h / 2 } } };
}

const starting = new Set();   // ids of characters

export async function generate(id) {
  if (starting.has(id)) return;
  starting.add(id);
  try {
    await load();
    if (!gen.settings.openrouter.connected) return signInModal(() => generate(id));
    if (!current()) return toast(`No model makes ${SHAPE} pictures. Open it in the generator to use another shape.`, 5000);
    const sheet = await sheetOf(id);
    if (!sheet) return;
    generateImage({ ...sheet.job, w: WIDTH, exact: true });
    reveal(sheet.spot);
  } catch (err) {
    toast('Couldn’t generate: ' + err.message);
  } finally {
    setTimeout(() => starting.delete(id), TWICE);
  }
}

export async function openInPanel(id) {
  try {
    const sheet = await sheetOf(id);
    if (sheet) await openGen({ ...sheet.job, mode: 'image', written: true });
  } catch (err) { toast(err.message); }
}
