// The generate panel's model picker: searched by name, grouped by provider, and
// worked with the arrow keys.

import { gen } from '../core/state.js';
import { signInModal } from '../home/openrouter.js';
import { clamp } from '../lib/geometry.js';
import { nameParts, priceHint, priceLabel, splitName, videoModelHint, videoRateHint, videoRateLabel } from '../lib/models.js';
import { $, el } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { modeModels, openGen, renderGenControls } from './panel.js';

// model picker
let menuIndex = 0;
let menuRows = [];   // the models shown, in order

function openMenu() {
  if (!modeModels()) return;
  $('#gen-menu').hidden = false;
  $('#gen-search').value = '';
  renderMenu();
  menuIndex = Math.max(0, menuRows.findIndex((m) => m.id === gen.model));
  markActive(true);
  $('#gen-search').focus();
}
function closeMenu() {
  $('#gen-menu').hidden = true;
  $('#gen-prompt').focus();
}
// Models matching the search, grouped by provider (A–Z), newest first in each.
function menuMatches() {
  const q = $('#gen-search').value.trim().toLowerCase().split(/\s+/).filter(Boolean);
  const found = modeModels().filter((m) => {
    const hay = (m.name + ' ' + m.id).toLowerCase();
    return q.every((w) => hay.includes(w));
  });
  return found
    .map((m) => ({ m, by: splitName(m)[1] }))
    .sort((a, b) => a.by.localeCompare(b.by) || b.m.created - a.m.created)
    .map(({ m }) => m);
}
function renderMenu() {
  const list = $('#gen-list');
  list.replaceChildren();
  list.scrollTop = 0;
  menuRows = menuMatches();
  if (!menuRows.length) list.append(el('div', 'menu-empty', 'No models match'));
  let group = null;
  menuRows.forEach((m, i) => {
    const [full, by] = splitName(m);
    if (by !== group) {
      group = by;
      list.append(el('div', 'menu-group', by));
    }
    const [name, detail] = nameParts(full);
    const row = el('button', 'menu-item' + (m.id === gen.model ? ' selected' : ''), {
      type: 'button', title: m.video ? videoModelHint(m) : m.description || m.id, onclick: () => pickModel(m.id),
      onpointermove: () => { if (menuIndex !== i) { menuIndex = i; markActive(false); } },
    });
    row.dataset.i = i;
    const label = el('span', 'mi-name', name);
    if (detail) label.append(el('small', '', detail));
    row.append(label);
    // Models that can work from reference images
    if (m.max_references) {
      row.append(el('span', 'mi-refs', { innerHTML: icon('image', 13), title: m.min_references
        ? `Edits images: needs ${m.min_references}${m.max_references > m.min_references ? `–${m.max_references}` : ''} reference image${m.max_references === 1 ? '' : 's'}`
        : `Takes up to ${m.max_references} reference image${m.max_references === 1 ? '' : 's'}` }));
    }
    row.append(el('span', 'mi-price', { textContent: m.video ? videoRateLabel(m) : priceLabel(m.price), title: m.video ? videoRateHint(m) : priceHint(m.price) }));
    if (m.id === gen.model) row.insertAdjacentHTML('beforeend', icon('check', 16));
    list.append(row);
  });
}
// Highlight the keyboard row, and scroll the list (only the list) to show it.
function markActive(center) {
  const list = $('#gen-list');
  for (const r of list.querySelectorAll('.menu-item.active')) r.classList.remove('active');
  const row = list.querySelector(`.menu-item[data-i="${menuIndex}"]`);
  if (!row) return;
  row.classList.add('active');
  const top = row.offsetTop, bottom = top + row.offsetHeight;
  const header = 34;   // room for the sticky provider heading
  if (center) list.scrollTop = top - list.clientHeight / 2 + row.offsetHeight / 2;
  else if (top - header < list.scrollTop) list.scrollTop = top - header;
  else if (bottom > list.scrollTop + list.clientHeight) list.scrollTop = bottom - list.clientHeight + 8;
}
function pickModel(id) {
  gen.model = id;
  renderGenControls();
  closeMenu();
}

// The model picker's button, search field and keys.
export function install() {
  $('#gen-model').onclick = () => ($('#gen-menu').hidden ? openMenu() : closeMenu());
  $('#gen-search').oninput = () => { menuIndex = 0; renderMenu(); markActive(false); };
  $('#gen-search').addEventListener('keydown', (e) => {
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      menuIndex = clamp(menuIndex + (e.key === 'ArrowDown' ? 1 : -1), 0, menuRows.length - 1);
      markActive(false);
    } else if (e.key === 'Enter') {
      e.preventDefault();
      const m = menuRows[menuIndex];
      if (m) pickModel(m.id);
    } else if (e.key === 'Escape') {
      e.preventDefault(); e.stopPropagation();
      closeMenu();
    }
  });
  document.addEventListener('pointerdown', (e) => {
    if (!$('#gen-menu').hidden && !e.target.closest('#gen-menu, #gen-model')) $('#gen-menu').hidden = true;
  });
  $('#gen-key').onclick = () => { $('#gen-menu').hidden = true; signInModal(() => openGen()); };
}
