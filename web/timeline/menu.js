// A small menu for tracks and clips: [label, do, disabled, danger, checked, note] entries,
// ['volume', value, set] for a volume slider (0–400%), ['heading', text, note], or ['-'] for a line.

import { el } from '../ui/dom.js';

let open = null;

export function closeMenu() {
  open?.remove();
  open = null;
}

// `at`: the element it belongs to, or a point { x, y } on the screen (and `of`, what's there). It's
// shown as large as that is (the board zoomed out, smaller: as the timeline's own buttons are), but
// never too small to read.
const SMALLEST = 0.6;
export function menu(at, entries) {
  closeMenu();
  const m = open = el('div', 'tl-menu float');
  for (const [label, a, b, danger, checked, note] of entries) {
    if (label === 'volume') {
      const row = el('label', 'tl-vol');
      const out = el('span', '', Math.round(a * 100) + '%');
      const r = el('input', '', { type: 'range', min: 0, max: 400, step: 5, value: Math.round(a * 100) });
      r.oninput = () => { out.textContent = r.value + '%'; };
      r.onchange = () => b(r.value / 100);
      row.append(el('span', '', 'Volume'), r, out);
      m.append(row);
      continue;
    }
    if (label === '-') { m.append(el('div', 'tl-menu-sep')); continue; }
    if (label === 'heading') {
      m.append(el('div', 'tl-menu-head', a));
      if (b) m.append(el('div', 'tl-menu-note', b));
      continue;
    }
    const item = el('button', 'tl-menu-item' + (danger ? ' danger' : '') + (checked !== undefined ? ' choice' : ''), { type: 'button', disabled: !!b });
    if (checked !== undefined) item.setAttribute('aria-checked', String(!!checked));
    item.append(el('span', 'tl-menu-label', label));
    if (note) item.append(el('span', 'tl-menu-note', note));
    item.onclick = () => { closeMenu(); a(); };
    m.append(item);
  }
  document.body.append(m);
  const of = at instanceof Element ? at : at.of, p = at instanceof Element ? at.getBoundingClientRect() : { left: at.x, bottom: at.y, top: at.y };
  const s = of?.offsetWidth ? Math.min(1, Math.max(SMALLEST, of.getBoundingClientRect().width / of.offsetWidth)) : 1;
  if (s !== 1) { m.style.transformOrigin = '0 0'; m.style.transform = `scale(${s})`; }
  const w = m.offsetWidth * s, h = m.offsetHeight * s;
  m.style.left = Math.max(8, Math.min(innerWidth - w - 8, p.left)) + 'px';
  m.style.top = (p.bottom + h + 8 > innerHeight ? Math.max(8, p.top - h - 4) : p.bottom + 4) + 'px';
  m.addEventListener('pointerdown', (e) => e.stopPropagation());
  setTimeout(() => addEventListener('pointerdown', closeMenu, { once: true }), 0);
}
