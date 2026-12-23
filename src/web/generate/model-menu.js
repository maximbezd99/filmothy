import { gen } from '../core/state.js';
import { plural } from '../lib/format.js';
import { clamp } from '../lib/geometry.js';
import { nameParts, priceHint, priceLabel, splitName, videoModelHint, videoRateHint, videoRateLabel } from '../lib/models.js';
import { $, el } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { signInModal } from '../ui/sign-in.js';
import { promptBox, renderGenControls } from './controls.js';
import { modeModels } from './models.js';
import { openGen } from './panel.js';

const GROUP_HEAD = 34;   // px: a provider's name stays on top of the list

const menu = $('#gen-menu'), search = $('#gen-search'), list = $('#gen-list');
let at = 0;        // the row picked with the arrow keys
let models = [];   // those shown, in order

function open() {
  if (!modeModels()) return;
  menu.hidden = false;
  search.value = '';
  render();
  pick(Math.max(0, models.findIndex((m) => m.id === gen.model)));
  scrollTo('middle');
  search.focus();
}

function close() {
  menu.hidden = true;
  promptBox.focus();
}

function matching() {
  const words = search.value.trim().toLowerCase().split(/\s+/).filter(Boolean), by = (m) => splitName(m)[1];
  return modeModels()
    .filter((m) => words.every((w) => (m.name + ' ' + m.id).toLowerCase().includes(w)))
    .sort((a, b) => by(a).localeCompare(by(b)) || b.created - a.created);
}

function render() {
  models = matching();
  list.replaceChildren();
  list.scrollTop = 0;
  if (!models.length) list.append(el('div', 'menu-empty', 'No models match'));
  let group = null;
  models.forEach((m, i) => {
    const by = splitName(m)[1];
    if (by !== group) list.append(el('div', 'menu-group', by));
    group = by;
    list.append(row(m, i));
  });
}

function row(m, i) {
  const [name, detail] = nameParts(splitName(m)[0]), label = el('span', 'mi-name', name);
  if (detail) label.append(el('small', '', detail));
  const b = el('button', 'menu-item' + (m.id === gen.model ? ' selected' : ''), {
    type: 'button', title: m.video ? videoModelHint(m) : m.description || m.id,
    onclick: () => choose(m.id), onpointermove: () => { if (at !== i) pick(i); },
  });
  b.dataset.i = i;
  b.append(label);
  if (m.max_references) b.append(el('span', 'mi-refs', { innerHTML: icon('image', 13), title: refsHint(m) }));
  b.append(el('span', 'mi-price', m.video ? { textContent: videoRateLabel(m), title: videoRateHint(m) }
    : { textContent: priceLabel(m.price), title: priceHint(m.price) }));
  if (m.id === gen.model) b.insertAdjacentHTML('beforeend', icon('check', 16));
  return b;
}

function refsHint({ min_references: min, max_references: max }) {
  if (!min) return `Takes up to ${plural(max, 'reference image')}`;
  return `Edits images: needs ${max > min ? `${min}–` : ''}${plural(max, 'reference image')}`;
}

const rowAt = (i) => list.querySelector(`.menu-item[data-i="${i}"]`);

function pick(i) {
  list.querySelector('.menu-item.active')?.classList.remove('active');
  at = i;
  rowAt(at)?.classList.add('active');
  scrollTo('nearest');
}

function scrollTo(where) {
  const b = rowAt(at);
  if (!b) return;
  const top = b.offsetTop, bottom = top + b.offsetHeight;
  if (where === 'middle') list.scrollTop = (top + bottom - list.clientHeight) / 2;
  else if (top - GROUP_HEAD < list.scrollTop) list.scrollTop = top - GROUP_HEAD;
  else if (bottom > list.scrollTop + list.clientHeight) list.scrollTop = bottom - list.clientHeight + 8;
}

function choose(id) {
  gen.model = id;
  renderGenControls();
  close();
}

function onKey(e) {
  const act = {
    ArrowDown: () => pick(clamp(at + 1, 0, models.length - 1)),
    ArrowUp: () => pick(clamp(at - 1, 0, models.length - 1)),
    Enter: () => { if (models[at]) choose(models[at].id); },
    Escape: () => { e.stopPropagation(); close(); },
  }[e.key];
  if (!act) return;
  e.preventDefault();
  act();
}

export function install() {
  $('#gen-model').onclick = () => (menu.hidden ? open() : close());
  search.oninput = () => { render(); pick(0); };
  search.addEventListener('keydown', onKey);
  document.addEventListener('pointerdown', (e) => {
    if (!menu.hidden && !e.target.closest('#gen-menu, #gen-model')) menu.hidden = true;
  });
  $('#gen-key').onclick = () => { menu.hidden = true; signInModal(() => openGen()); };
}
