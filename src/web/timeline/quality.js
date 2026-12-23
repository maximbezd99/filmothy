// How sharp the preview is made: Full (as exported) or Auto, as large as it's shown if the connection
// keeps up. The server sends only a little faster than playback, so spare bandwidth can't be measured:
// Auto shrinks when it falls behind, and now and then tries a larger size.

import { el } from '../ui/dom.js';
import { menu } from './menu.js';

const KEY = 'moodboard:preview-quality';
const STREAM_WIDTHS = [320, 480, 640, 960, 1280];
const STREAM_MOST = 1280;
const FRAME_WIDTHS = [320, 480, 640, 960, 1280, 1920, 2560, 3840];   // few, so that frames are reused
const PROBE = 20000;   // ms of keeping up before a larger size is tried; doubles, up to 8 times this, when that fails

let full = read();
// The widest picture the connection has kept up with.
let linkWidth = Infinity;
const chosen = [];

function read() {
  try { return localStorage.getItem(KEY) === 'full'; } catch { return false; }
}

export const isFull = () => full;

export const onChosen = (f) => chosen.push(f);

function setFull(on) {
  if (full === on) return;
  full = on;
  try { localStorage.setItem(KEY, on ? 'full' : 'auto'); } catch {}
  for (const f of chosen) f();
}

const mostFor = (tl, shown) => Math.max(320, Math.min(tl.width, STREAM_MOST, Math.ceil(shown / 16) * 16)) & ~1;

const steps = (most) => [...STREAM_WIDTHS.filter((w) => w < most), most];
const fit = (most) => {
  const s = steps(most);
  return s.filter((w) => w <= linkWidth).at(-1) || s[0];
};

export function frameWidth(tl, shown) {
  if (full) return tl.width & ~1;
  return Math.min(FRAME_WIDTHS.find((w) => w >= shown) || FRAME_WIDTHS.at(-1), tl.width) & ~1;
}

export class Sizing {
  constructor() {
    Object.assign(this, { tuned: performance.now(), probe: PROBE, upAt: -Infinity });
  }

  pick(tl, shown) { return full ? tl.width : fit(mostFor(tl, shown)); }

  // -> the width to change to, or null.
  tune(now, width, tl, shown, { ahead, rate, dry }) {
    if (full || now - this.tuned < 3000) return null;
    const s = steps(mostFor(tl, shown));
    // Less than 15% larger isn't worth a new stream.
    const smaller = s.filter((x) => x < width).at(-1), larger = s.find((x) => x > width * 1.15);
    if ((dry || (rate !== null && rate < 0.95 && ahead < 2.5)) && smaller) {
      this.probe = now - this.upAt < 30000 ? Math.min(this.probe * 2, 8 * PROBE) : PROBE;
      linkWidth = smaller;
      return smaller;
    }
    if (rate !== null && rate >= 1 && ahead > 2 && now - this.tuned > this.probe && larger) {
      this.upAt = now;
      linkWidth = larger === s.at(-1) ? Infinity : larger;
      return larger;
    }
    return width * 0.7 > s.at(-1) ? fit(s.at(-1)) : null;
  }

  refit(width, tl, shown) {
    if (full) return null;
    const w = fit(mostFor(tl, shown));
    return w > width * 1.15 || w < width * 0.7 ? w : null;
  }

  changed(now) { this.tuned = now; }
}

const WHY = {
  shown: 'as large as the preview is on screen (zoom in on it for sharper)',
  link: 'made smaller for your connection (larger is tried again while it keeps up)',
  own: 'the timeline\u2019s own size',
  most: 'the most Auto makes (Full quality for the timeline\u2019s own size)',
  full: 'as exported: the timeline\u2019s own size, as sharp, its sound as clear',
};

export function sizeReport(tl, shown, stream, frameW) {
  const w = stream ? stream.size?.[0] || stream.width : frameW;
  if (!tl || !w) return null;
  const h = stream?.size ? stream.size[1] : Math.round((w * tl.height) / tl.width / 2) * 2;
  const most = mostFor(tl, shown);
  const why = full ? 'full' : w >= tl.width ? 'own' : stream && linkWidth < most ? 'link'
    : stream && most >= STREAM_MOST ? 'most' : 'shown';
  return { w: Math.min(w, tl.width), h: Math.min(h, tl.height), why, most };
}

export function qualityButton(ctl) {
  return el('button', 'tl-qual', { type: 'button', onclick: () => choose(ctl) });
}

export function showSize(button, size) {
  const text = (full ? 'Full' : 'Auto') + (size ? ` \u00b7 ${Math.min(size.w, size.h)}p` : '');
  if (button.textContent !== text) button.textContent = text;
  const title = (size ? `Preview at ${size.w}\u00d7${size.h}: ${WHY[size.why]}.` : 'Preview quality.') + ' Click to choose.';
  if (button.title !== title) button.title = title;
  button.classList.toggle('low', size?.why === 'link');
}

function choose(ctl) {
  const { width, height } = ctl.it.timeline;
  menu(ctl.qual, [
    { heading: 'Preview quality' },
    { label: 'Auto', run: () => setFull(false), checked: !full, note: 'Fits the view and your connection' },
    { label: 'Full quality', run: () => setFull(true), checked: full, note: `${width}\u00d7${height}, as exported; may pause to load` },
  ]);
}
