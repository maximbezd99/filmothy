// What a sheet format looks like: its views, as figures where they go.

import { ratio } from '../lib/models.js';

const SIDE = 100;   // the longer side of the drawing
const HEAD = '<circle cx="50" cy="38" r="17"/><path d="M14 100c2-27 17-38 36-38s34 11 36 38Z"/>';
// In a box of 40 × 100, from head to toe.
const LEGS = '<path d="M13 52h14l-1 44h-5l-1-34-1 34h-5Z"/>';
const BODY = `<circle cx="20" cy="12" r="8"/><path d="M12 23h16q5 0 5.500 5l2 25h-5l-2.500-20v21H12V33L9.500 53h-5l2-25q.5-5 5.500-5Z"/>${LEGS}`;
const FIGURES = {
  front: BODY,
  back: `<g class="back">${BODY}</g>`,
  side: '<circle cx="20" cy="12" r="8"/><path d="m27 10 3.500 4-4 1Z"/><path d="M15 23h8q4 2 4 9l-1 22 1 38 5 4H18l-1-40-3-2q-3-22 1-31Z"/>',
};
const MOUTHS = [0, 7, -2, -7, 'o', 3];   // how much each smiles

function mouth(n) {
  const curve = MOUTHS[n % MOUTHS.length];
  if (curve === 'o') return '<circle cx="50" cy="64" r="6"/>';
  return `<path d="M36 ${62 - curve / 2}Q50 ${62 + curve * 1.500} 64 ${62 - curve / 2}"/>`;
}

const face = (n) => `<circle cx="50" cy="50" r="33"/><g class="features"><path d="M39 42v5M61 42v5"/>${mouth(n)}</g>`;

function figure({ figure: kind, at: [x, y, w, h] }, n, width, height) {
  const portrait = kind === 'portrait', inner = portrait ? HEAD : kind === 'face' ? face(n) : FIGURES[kind];
  const [iw, room] = [portrait || kind === 'face' ? 100 : 40, portrait ? 1 : 0.85];   // (a portrait goes down to the edge)
  const s = Math.min(w * width / iw, h * height / 100) * room;
  const left = x * width + (w * width - iw * s) / 2, top = y * height + (h * height - 100 * s) / (portrait ? 1 : 2);
  return `<g transform="translate(${left.toFixed(2)} ${top.toFixed(2)}) scale(${s.toFixed(4)})">${inner}</g>`;
}

export function diagram(format) {
  const r = ratio(format.aspect_ratio), width = r >= 1 ? SIDE : SIDE * r, height = r >= 1 ? SIDE / r : SIDE;
  return `<svg class="chr-diagram" viewBox="0 0 ${width.toFixed(2)} ${height.toFixed(2)}" aria-hidden="true">`
    + `<rect width="100%" height="100%" rx="4"/>${format.views.map((v, n) => figure(v, n, width, height)).join('')}</svg>`;
}
