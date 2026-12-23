// A window's parts for picking things on the board, a page at a time.

import { clockTime } from '../lib/format.js';
import { el } from './dom.js';

// `pages`: [{ id, name, items }]; `tab`: the page shown first; `cell(it)`: an item's button (see
// pickCell); `mark([{ it, cell }])`: show which are picked. -> { tabs, foot, mark() }
export function picker(box, { title, pages, tab, cell, mark, empty, onTab }) {
  const head = el('div', 'ref-head'), tabs = el('div', 'ref-tabs'), body = el('div', 'ref-pick'), foot = el('div', 'ref-foot');
  head.append(el('h2', 'ref-title', title), tabs);
  let shown = [];
  const markAll = () => mark(shown.filter((c) => !c.cell.disabled));
  const show = () => {
    tabs.replaceChildren(...pages.map((p) => {
      const t = el('button', 'ref-tab' + (p.id === tab ? ' on' : ''), {
        type: 'button', onclick: () => { tab = p.id; onTab?.(tab); show(); body.scrollTop = 0; },
      });
      t.append(el('span', '', p.name), el('small', '', String(p.items.length)));
      return t;
    }));
    shown = pages.find((p) => p.id === tab).items.map((it) => ({ it, cell: cell(it) }));
    const grid = el('div', 'ref-pick-grid');
    grid.append(...shown.map((c) => c.cell), el('span', 'ref-pick-fill'));
    body.replaceChildren(grid);
    markAll();
  };
  if (pages.length) show(); else body.append(el('p', 'modal-sub', empty));
  box.append(head, body, foot);
  markAll();
  return { tabs, foot, mark: markAll };
}

// An item's button there: its picture (if `src`), at its shape (`ratio`: width / height).
export function pickCell(it, src, ratio) {
  const c = el('button', 'ref-pick-cell', { type: 'button' });
  c.style.setProperty('--r', ratio);
  if (src) c.append(el('img', '', { loading: 'lazy', alt: '', draggable: false, src }));
  else c.append(el('span', 'ref-pick-text', it.kind === 'text' ? it.text : it.caption || 'Video'));
  if (it.kind === 'video') c.append(el('span', 'ref-pick-video', it.seconds ? clockTime(it.seconds) : 'Video'));
  if (it.caption) c.title = it.caption;
  return c;
}

export function markCell(cell, text) {
  cell.classList.toggle('on', !!text);
  cell.querySelector('.ref-pick-check').textContent = text;
}
