// How sharp the preview is made, this browser's choice for every preview: Auto (as large as it's
// shown, as the connection keeps up with: feed.js) or Full (as exported: the timeline's own size,
// as sharp, its sound as clear, whatever the connection). And, in the bar, which it is and why.

import { el } from '../ui/dom.js';
import { menu } from './menu.js';

const KEY = 'moodboard:preview-quality';
export const prefs = { full: read() };

function read() {
  try { return localStorage.getItem(KEY) === 'full'; } catch { return false; }
}

// Choose Full (or Auto): every preview's made so from now (what's playing, from just ahead).
export function setFull(on) {
  if (prefs.full === on) return;
  prefs.full = on;
  try { localStorage.setItem(KEY, on ? 'full' : 'auto'); } catch { /* (for now, then) */ }
  for (const n of document.querySelectorAll('.tl')) n._ctl?.player.requality();
}

// Why the preview's the size it is (Player.look).
const WHY = {
  shown: 'as large as the preview is on screen (zoom in on it for sharper)',
  link: 'made smaller for your connection (larger is tried again while it keeps up)',
  own: 'the timeline\u2019s own size',
  most: 'the most Auto makes (Full quality for the timeline\u2019s own size)',
  full: 'as exported: the timeline\u2019s own size, as sharp, its sound as clear',
};

// The bar's label (as "Auto · 360p"), choosing when clicked.
export function label(ctl) {
  const b = ctl.qual = el('button', 'tl-qual', { type: 'button', onclick: () => choose(ctl) });
  show(ctl, ctl.player?.look());
  return b;
}

// The label for what's shown now: `look` ({ w, h, why }), or null (nothing shown yet).
export function show(ctl, look) {
  const b = ctl.qual;
  if (!b) return;
  const text = (prefs.full ? 'Full' : 'Auto') + (look ? ` \u00b7 ${Math.min(look.w, look.h)}p` : '');
  if (b.textContent !== text) b.textContent = text;
  const title = (look ? `Preview at ${look.w}\u00d7${look.h}: ${WHY[look.why]}.` : 'Preview quality.') + ' Click to choose.';
  if (b.title !== title) b.title = title;
  b.classList.toggle('low', look?.why === 'link');
}

function choose(ctl) {
  const tl = ctl.it.timeline;
  menu(ctl.qual, [
    ['heading', 'Preview quality'],
    ['Auto', () => setFull(false), false, false, !prefs.full, 'Fits the view and your connection'],
    ['Full quality', () => setFull(true), false, false, prefs.full, `${tl.width}\u00d7${tl.height}, as exported; may pause to load`],
  ]);
}
