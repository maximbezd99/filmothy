// Where things are and how much room they take, on the board (in board units). Pure:
// nothing here touches the page, so node can load it too (tests/api/zones-agree.test.js).

export const clamp = (v, lo, hi) => Math.min(hi, Math.max(lo, v));

// How many lines text takes, roughly.
export const linesOf = (text, font, w) => text.replace(/\n$/, '').split('\n').reduce((n, l) => n + Math.max(1, Math.ceil(l.length * font * 0.5 / w)), 0);

// The words an item shows: a text's text, or a picture's caption.
export const words = (it) => (it.kind === 'text' ? it.text : it.caption) || '';

// The height of an image or video, without its caption.
export const pictureHeight = (it) => (it.iw && it.ih ? (it.w * it.ih) / it.iw : it.w);

// The way the server guesses it (Item::rough_height): for what's in a zone, both agree.
export const roughHeight = (it) => (it.kind === 'text' ? linesOf(it.text || '', it.font || 28, it.w) * (it.font || 28) * 1.2 + 4 : pictureHeight(it));

// The ids of the items (of those given) whose middle is in zone `z`.
export function itemsIn(z, items) {
  const out = [];
  for (const it of items) {
    const x = it.x + it.w / 2, y = it.y + roughHeight(it) / 2;
    if (x >= z.x && x <= z.x + z.w && y >= z.y && y <= z.y + z.h) out.push(it.id);
  }
  return out;
}

// Do two boxes { x0, y0, x1, y1 } overlap?
export const inside = (b, area) => !!b && !!area && b.x1 > area.x0 && b.x0 < area.x1 && b.y1 > area.y0 && b.y0 < area.y1;
