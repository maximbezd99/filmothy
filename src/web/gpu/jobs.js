// What the card maker is asked for: all it needs to draw an item, or a zone's name, without the page.

import { fileUrl, filesUrl, imageUrl } from '../core/api.js';
import { state } from '../core/state.js';
import { clockTime } from '../lib/format.js';
import { pictureHeight } from '../lib/geometry.js';
import { coarse, el } from '../ui/dom.js';
import { iconPaths } from '../ui/icons.js';
import { mix, theme } from './theme.js';

// Which pixels a browser puts lines of text on: see `snap` in paint.js.
const GRAIN = /Chrome\//.test(navigator.userAgent) ? 1 : Math.max(1, Math.round(window.devicePixelRatio || 1));

// Two cards with the same signature look the same.
export const signature = (it) => [
  it.w, it.font, it.text, it.caption, it.file, it.url, it.poster, it.iw, it.ih, it.seconds, theme.dark,
].join('\u0001');

// Item `it` at `k` pixels per board unit; `sharp`: to be shown at exactly that size.
export function itemJob(it, k, sharp) {
  const text = it.kind === 'text', font = it.font || 28, words = (text ? it.text : it.caption) || '';
  return {
    kind: it.kind, x: it.x, y: it.y, w: it.w, h: text ? 0 : pictureHeight(it), k, big: sharp,
    text: words, font, down: text ? baselines(450, font, font * 1.2) : words ? baselines(400, 13, 18.85) : null,
    grain: GRAIN, theme, flat: coarse,
    ...(it.kind === 'video' && { inv: 1 / state.view.s, time: it.seconds ? clockTime(it.seconds) : '' }),
    ...pictureOf(it, it.w * k),
  };
}

// The address of its picture, as large as `need` pixels wide, and one to try if that fails.
function pictureOf(it, need) {
  const file = it.kind === 'video' ? it.poster : it.kind !== 'text' && it.file;
  if (!file) return {};
  const w = need <= 480 ? 480 : need <= 960 || it.kind === 'video' ? 960 : 1920;
  if (it.kind === 'video') return { url: filesUrl(file, w), fallback: fileUrl(file) };
  // With the file's version: a deleted one's name can be used again, for another picture.
  if (!it.iw || w >= it.iw) return { url: imageUrl(it) };
  return { url: imageUrl(it, w), fallback: imageUrl(it) };
}

export const nameFont = () => `600 12.5px ${theme.font}`;

export const nameFill = (color) => `rgb(${mix(color, theme.surface, .2).map((v) => Math.round(v * 255))})`;

export function nameJob(zone, max, k) {
  return {
    label: true, text: zone.name, max, k, fill: nameFill(zone.color), ink: zone.ink, theme,
    eye: zone.skip ? [...iconPaths('eyeOff').matchAll(/ d="([^"]+)"/g)].map((m) => m[1]) : null,
    down: baselines(600, 12.5, 16.25)[0] + 4.875,
  };
}

// How far down each line of text stands: asked of the page, once for each size, as browsers
// round this in their own ways.
const known = new Map();   // "weight|size|lead|font" -> [first line, second, ...]
function baselines(weight, size, lead) {
  const key = [weight, size, lead, theme.font].join('|');
  if (!known.has(key)) known.set(key, measureBaselines(weight, size, lead));
  return known.get(key);
}

function measureBaselines(weight, size, lead) {
  const box = el('div');
  box.style.cssText = 'position:absolute;left:0;top:0;visibility:hidden;white-space:pre;'
    + `font:${weight} ${size}px/${lead / size} ${theme.font}`;
  const marks = Array.from({ length: 40 }, (_, i) => {
    const mark = el('span');
    mark.style.cssText = 'display:inline-block;width:0;height:0';
    box.append((i ? '\n' : '') + 'x', mark);
    return mark;
  });
  document.body.append(box);
  const top = box.getBoundingClientRect().top;
  const down = marks.map((m) => m.getBoundingClientRect().bottom - top);
  box.remove();
  return down;
}
