import { state } from '../core/state.js';
import { clamp } from '../lib/geometry.js';
import { el } from '../ui/dom.js';
import * as popover from '../ui/popover.js';

const SMALLEST = 0.6;   // the zoom at which a menu is still readable

// `at`: an element, or a point { x, y } in the window. `entries`, each one of:
//   { label, run, note?, disabled?, danger?, checked? }   { volume, set }   { heading, note? }   LINE
export const LINE = {};
export function menu(at, entries) {
  const looks = { cls: 'tl-menu float', align: 'left', gap: 4, margin: 8, scale: clamp(state.view.s, SMALLEST, 1) };
  popover.open(at, looks, (root) => root.append(...entries.flatMap(entry)));
}

function entry(e) {
  if (e === LINE) return el('div', 'tl-menu-sep');
  if (e.heading) return [el('div', 'tl-menu-head', e.heading), ...(e.note ? [el('div', 'tl-menu-note', e.note)] : [])];
  return 'volume' in e ? volume(e) : choice(e);
}

function volume({ volume: now, set }) {
  const row = el('label', 'tl-vol'), out = el('span', '', Math.round(now * 100) + '%');
  const range = el('input', '', { type: 'range', min: 0, max: 400, step: 5, value: Math.round(now * 100) });
  range.oninput = () => { out.textContent = range.value + '%'; };
  range.onchange = () => set(range.value / 100);
  row.append(el('span', '', 'Volume'), range, out);
  return row;
}

function choice({ label, run, note, disabled = false, danger, checked }) {
  const b = el('button', 'tl-menu-item', { type: 'button', disabled, onclick: () => { popover.close(); run(); } });
  b.classList.toggle('danger', !!danger);
  if (checked !== undefined) {
    b.classList.add('choice');
    b.setAttribute('aria-checked', String(checked));
  }
  b.append(el('span', 'tl-menu-label', label));
  if (note) b.append(el('span', 'tl-menu-note', note));
  return b;
}
