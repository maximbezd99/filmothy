// Generate, and beneath it the model that's used and its price: pressed, the other models.

import { nameParts, priceHint, priceLabel, splitName } from '../lib/models.js';
import { el } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import * as popover from '../ui/popover.js';
import { generate, openInPanel } from './generate.js';
import { able, choose, current, isLoaded, load } from './model.js';

const shownName = (m) => nameParts(splitName(m)[0]);

// `shape`: of the sheet it makes ('16:9'). `allowed()`: whether it may be used now. `before()`: done
// first (closing the character's window).
export function goButton(id, shape, allowed, before) {
  const box = el('div', 'chr-go');
  const go = el('button', 'chr-go-main', {
    type: 'button', title: 'Generate the character sheet', innerHTML: icon('sparkle', 16) + '<span>Generate</span>',
    onclick: () => { if (allowed()) { before?.(); generate(id); } },
  });
  const more = el('button', 'chr-go-more', { type: 'button', onclick: () => { if (allowed()) openMenu(more, id, box.dataset.shape, before); } });
  more.append(el('span', 'chr-model'), el('span', 'chr-price'));
  more.insertAdjacentHTML('beforeend', icon('chevron', 14));
  box.onmousedown = (e) => { if (e.detail > 1) e.preventDefault(); };   // a double click selects no text
  box.append(go, more);
  setShape(box, shape);
  if (!isLoaded()) load().then(() => sayModel(box), () => {});
  return box;
}

export function setShape(box, shape) {
  box.dataset.shape = shape;
  sayModel(box);
}

function sayModel(box) {
  const m = current(box.dataset.shape), more = box.querySelector('.chr-go-more');
  box.querySelector('.chr-model').textContent = m ? shownName(m)[0] : 'Choose a model';
  box.querySelector('.chr-price').textContent = m?.price ? priceLabel(m.price) : '';
  const about = m && [m.name, m.price && priceHint(m.price)].filter(Boolean).join('. ');
  more.title = m ? `${about}. Click to choose another model, or to edit the prompt` : 'Choose a model, or edit the prompt';
}

function openMenu(anchor, id, shape, before) {
  popover.open(anchor, { cls: 'lb-pop chr-menu', itemId: id }, async (root) => {
    const list = el('div', 'menu-list');
    const inPanel = () => { popover.close(); before?.(); openInPanel(id); };
    list.append(el('div', 'menu-empty', 'Loading models…'));
    root.append(list, el('button', 'chr-open', {
      type: 'button', textContent: 'Open in generator…', title: 'To change the prompt or the shape', onclick: inPanel,
    }));
    let failed = '';
    try { await load(); } catch (err) { failed = err.message; }
    if (!root.isConnected) return;
    list.replaceChildren(...rows(shape));
    if (!list.children.length) list.append(el('div', 'menu-empty', failed || `No model makes ${shape} pictures.`));
    popover.place();
    const on = list.querySelector('.selected');
    if (on) list.scrollTop = on.offsetTop - list.clientHeight / 2;
  });
}

function rows(shape) {
  const by = (m) => splitName(m)[1], used = current(shape)?.id;
  const models = able(shape).sort((a, b) => by(a).localeCompare(by(b)) || b.created - a.created);
  return models.flatMap((m, i) => {
    const first = i === 0 || by(m) !== by(models[i - 1]);
    return first ? [el('div', 'menu-group', by(m)), row(m, m.id === used)] : [row(m, m.id === used)];
  });
}

function row(m, on) {
  const [name, detail] = shownName(m), label = el('span', 'mi-name', name);
  if (detail) label.append(el('small', '', detail));
  const b = el('button', 'menu-item' + (on ? ' selected' : ''), {
    type: 'button', title: m.description || m.id, ariaPressed: String(on), onclick: () => pick(m.id),
  });
  b.append(label, el('span', 'mi-price', { textContent: priceLabel(m.price), title: priceHint(m.price) }));
  if (on) b.insertAdjacentHTML('beforeend', icon('check', 16));
  return b;
}

function pick(model) {
  choose(model);
  for (const box of document.querySelectorAll('.chr-go')) sayModel(box);
  popover.close();
}
