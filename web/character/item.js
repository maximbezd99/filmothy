// A character on the board: a card with its style and what was chosen for it.

import { updateEmpty, upsert } from '../board/draw.js';
import { recordAdded } from '../board/edit.js';
import { select, toolBtn } from '../board/select.js';
import { api } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { viewCenter } from '../core/screen.js';
import { state } from '../core/state.js';
import { $, el, toast } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { openConstructor } from './constructor.js';
import { change, chosen, packOf, thumbUrl } from './edit.js';
import { goButton } from './go-button.js';
import { copyPrompt, styleSwitch, unlocked } from './parts.js';

const SHOWN = 18;                    // pictures on the card
const SIZE = { w: 420, h: 336 };     // of a new one: the server's CHARACTER_WIDTH, and its shape
const BESIDE = 40;                   // board units between one and its variation

function build(node, it) {
  const box = el('div', 'chr');
  // Its buttons are for pressing; anywhere else on it, it's dragged.
  box.addEventListener('pointerdown', (e) => { if (e.target.closest('button')) { select(it.id); e.stopPropagation(); } });
  return box;
}

function update(node, { id, character: c, character_error: error }) {
  const box = node.querySelector('.chr');
  if (!c) return box.replaceChildren(el('div', 'chr-note', error || 'This character can’t be read.'));
  const head = el('div', 'chr-head'), grid = el('div', 'chr-grid'), foot = el('div', 'chr-foot');
  head.append(el('span', 'chr-kind', 'Character'), styleSwitch(id, c.style));
  foot.append(
    footButton('pencil', 'Edit', 'Choose features', () => { if (unlocked()) openConstructor(id); }),
    footButton('shuffle', '', 'Choose everything at random', () => { if (unlocked()) change(id, { random: true }, 'Randomize character'); }),
    footButton('copy', '', 'Copy the prompt', () => copyPrompt(id)),
    goButton(id, unlocked),
  );
  box.replaceChildren(head, grid, foot);
  packOf(c.pack).then((pack) => showChosen(grid, id, pack, c))
    .catch(() => grid.replaceChildren(el('div', 'chr-note', 'Couldn’t load the catalogue.')));
}

function footButton(name, label, title, onclick) {
  return el('button', 'chr-btn', { type: 'button', title, innerHTML: icon(name, 16) + (label && `<span>${label}</span>`), onclick });
}

function showChosen(grid, id, pack, c) {
  const all = chosen(pack, c), few = all.length > SHOWN ? all.slice(0, SHOWN - 1) : all;
  grid.replaceChildren(...few.map(({ category, item, trait }) => {
    const color = trait.color && trait.color !== 'auto' ? ', ' + trait.color : '';
    const pic = el('div', 'chr-pic', { title: `${category.label}: ${item.label}${color} (double-click to change)` });
    pic.dataset.category = category.id;
    pic.append(el('img', '', { src: thumbUrl(pack, item.id), alt: item.label, draggable: false }));
    return pic;
  }));
  if (all.length > few.length) {
    grid.append(el('button', 'chr-pic more', {
      type: 'button', textContent: '+' + (all.length - few.length), title: 'See all',
      onclick: () => { if (unlocked()) openConstructor(id); },
    }));
  }
  if (!all.length) grid.append(el('div', 'chr-note', 'Nothing chosen yet.'));
}

// A double click opens it, at what was pointed at. On a button it did what the button does.
function doubled(it, target) {
  if (!it.character || target.closest('.caption')) return false;
  if (!target.closest('button')) openConstructor(it.id, target.closest('.chr-pic')?.dataset.category);
  return true;
}

export const character = { build, update, doubled };

async function add(body, label) {
  try {
    const it = await api('POST', '/api/characters', { page: state.currentPage, ...body });
    upsert(it);
    select(it.id);
    updateEmpty();
    recordAdded(it, label);
    return it;
  } catch (err) {
    toast('Couldn’t add a character: ' + err.message);
    return null;
  }
}

async function addNew() {
  const c = viewCenter();
  const it = await add({ name: 'Character', x: Math.round(c.x - SIZE.w / 2), y: Math.round(c.y - SIZE.h / 2) }, 'Add character');
  if (it) openConstructor(it.id);
}

function duplicate(id) {
  const { caption, character: c, x, y, w } = state.items.get(id);
  const same = { style: c.style, note: c.note, traits: c.traits };
  add({ name: `${caption || 'Character'} (variation)`, bare: true, ...same, x: Math.round(x + w + BESIDE), y, w }, 'Duplicate character');
}

export function install() {
  $('#add-character').onclick = addNew;
  hooks.itemTools.push((inner, it) => {
    if (it.kind !== 'character' || !it.character) return;
    inner.append(toolBtn(icon('plus', 16), 'Duplicate, to make a variation', () => duplicate(it.id)));
  });
}
