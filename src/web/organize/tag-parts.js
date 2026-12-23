// What the tag menu and the zone menus are made of.

import { sentence } from '../lib/format.js';
import { el, toast } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { updateTag } from './tags.js';

const COLORS = ['gray', 'red', 'orange', 'yellow', 'green', 'blue', 'purple', 'pink'];

export function swatches(current, pick) {
  const row = el('div', 'lb-swatches');
  for (const c of COLORS) {
    const s = el('button', 'lb-swatch lb-c-' + c + (c === current ? ' on' : ''), { type: 'button', title: sentence(c), onclick: () => pick(c) });
    s.dataset.color = c;
    row.append(s);
  }
  return row;
}

export const tagMark = (t) => [el('span', 'lb-dot lb-c-' + t.color), el('span', 'lb-tag-name', t.name)];

export function searchField(root, ic, placeholder, maxLength) {
  const field = el('div', 'lb-field', { innerHTML: icon(ic, 16) });
  const input = el('input', '', { placeholder, autocomplete: 'off', spellcheck: false, maxLength });
  field.append(input);
  const list = el('div', 'lb-list'), create = el('div', 'lb-create');
  root.append(field, list, create);
  requestAnimationFrame(() => input.focus({ preventScroll: true }));
  return { field, input, list, create };
}

export function offerCreate(create, hidden, color, name, onclick) {
  create.replaceChildren();
  create.hidden = hidden;
  if (hidden) return;
  const b = el('button', 'lb-create-btn', { type: 'button', onclick }), label = el('span', 'lb-tag-name');
  label.append('Create ', el('b', '', name));
  b.append(el('span', 'lb-dot lb-c-' + color), label, el('span', 'lb-enter', '↵'));
  create.append(b);
}

export function switchRow(text, hint, on, set) {
  const b = el('button', 'lb-switch', { type: 'button', onclick: () => set(!on) });
  b.setAttribute('role', 'switch');
  b.setAttribute('aria-checked', String(on));
  const s = el('span', '', text);
  if (hint) s.append(el('small', '', hint));
  b.append(s, el('i'));
  return b;
}

// A tag's settings; `after()` once one was changed.
export async function patchTag(t, patch, after) {
  try { await updateTag(t.id, patch); } catch (err) { toast(err.message); }
  after();
}
export const tagColors = (t, after) => swatches(t.color, (color) => patchTag(t, { color }, after));
export const skipSwitch = (t, after) => (
  switchRow('Assistants skip it', 'Left out unless they ask for it', !!t.skip, (skip) => patchTag(t, { skip }, after))
);
