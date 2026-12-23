// Where things are and how much room they take, in board units.

export const clamp = (v, lo, hi) => Math.min(hi, Math.max(lo, v));

// A guess: an average letter is half as wide as the font is high.
export const linesOf = (text, font, w) => text.replace(/\n$/, '').split('\n')
  .reduce((n, l) => n + Math.max(1, Math.ceil(l.length * font * 0.5 / w)), 0);

// The server has these too (AUDIO_HEIGHT, TIMELINE_PANEL, CHARACTER_SHAPE).
const AUDIO_HEIGHT = 88;
const TIMELINE_PANEL = 190;
const CHARACTER_SHAPE = 0.8;

const shapeOf = (it) => {
  const t = it.timeline;
  return t && t.width >= 1 && t.height >= 1 ? [t.width, t.height] : [16, 9];
};

// Without the caption.
export const pictureHeight = (it) => {
  if (it.kind === 'audio') return AUDIO_HEIGHT;
  if (it.kind === 'character') return it.w * CHARACTER_SHAPE;
  if (it.kind === 'timeline') { const [w, h] = shapeOf(it); return it.w * h / w + TIMELINE_PANEL; }
  return it.iw && it.ih ? (it.w * it.ih) / it.iw : it.w;
};

// Exactly the server's guess (Item::rough_height), so that both agree on what's in a zone.
export const roughHeight = (it) => {
  if (it.kind !== 'text') return pictureHeight(it);
  const font = it.font || 28;
  return linesOf(it.text || '', font, it.w) * font * 1.2 + 4;
};

export function itemsIn(z, items) {
  const out = [];
  for (const it of items) {
    if (it.kind === 'making') continue;   // no item to the server
    const x = it.x + it.w / 2, y = it.y + roughHeight(it) / 2;
    if (x >= z.x && x <= z.x + z.w && y >= z.y && y <= z.y + z.h) out.push(it.id);
  }
  return out;
}

export const inside = (b, area) => !!b && !!area && b.x1 > area.x0 && b.x0 < area.x1 && b.y1 > area.y0 && b.y0 < area.y1;
