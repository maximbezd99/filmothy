// How the evals tell what an assistant did to a board: `w.was` is the board before, `w.now` after.

const lines = (it) => (it.text || '').replace(/\n$/, '').split('\n');
/// As the server guesses it (text_height).
const height = (it) => it.h ?? lines(it).reduce((n, l) => n + Math.max(1, Math.ceil((l.length * (it.font || 28) * 0.5) / it.w)), 0) * (it.font || 28) * 1.2 + 4;
const over = (a, b) => a.x < b.x + b.w - 2 && b.x < a.x + a.w - 2 && a.y < b.y + height(b) - 2 && b.y < a.y + height(a) - 2;
const overlaps = (list, others = list) => list.flatMap((a) => others.filter((b) => a.id !== b.id && over(a, b)));
const near = (a, b, by = 3) => Math.abs(a - b) <= by;
const inOrder = (list) => [...list].sort((a, b) => (near(a.y, b.y, 20) ? a.x - b.x : a.y - b.y));
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
/// Said by id or by number (#412, or 412), in the last line: what's said about them before that may have other numbers in it.
const idsIn = (w, answer) => {
  const line = answer.trim().split('\n').at(-1), numbers = new Set((line.match(/(?<![\w-])\d+(?!\w)/g) || []).map(Number));
  return w.was.items.filter((i) => line.includes(i.id) || numbers.has(i.n)).map((i) => i.id).sort();
};

/// Nothing but `ids` changed.
const restSame = (w, ids) => {
  const of = (b) => b.items.filter((i) => !ids.includes(i.id)).map(({ id, x, y, w: wide, text, caption, page, tags, priority }) => [id, x, y, wide, text,
    caption, page, tags, priority]);
  const now = new Map(of(w.now).map((r) => [r[0], JSON.stringify(r)]));
  return of(w.was).every((r) => now.get(r[0]) === JSON.stringify(r));
};

module.exports = { height, overlaps, near, inOrder, same, idsIn, restSame };
