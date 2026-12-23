// A character on the board: a card with its style, its format and what was chosen for it.

import { updateEmpty, upsert } from '../board/draw.js';
import { recordAdded } from '../board/edit.js';
import { select, toolBtn } from '../board/select.js';
import { api, onBoard } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { viewCenter } from '../core/screen.js';
import { state } from '../core/state.js';
import { $, el, toast } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { openConstructor } from './constructor.js';
import { change, chosen, formatOf, packOf, thumbUrl } from './edit.js';
import { goButton } from './go-button.js';
import { copyPrompt, unlocked } from './parts.js';
import { styleOf } from './styles.js';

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
  packOf(c.pack).then((pack) => fill(box, id, pack, c))
    .catch(() => box.replaceChildren(el('div', 'chr-note', 'Couldn’t load the catalogue.')));
}

function fill(box, id, pack, c) {
  const head = el('div', 'chr-head'), grid = el('div', 'chr-grid'), foot = el('div', 'chr-foot'), format = formatOf(pack, c);
  head.append(
    el('span', 'chr-kind', 'Character'),
    chip(id, 'style', styleOf(pack, c.style)?.name || 'Choose a style'), chip(id, 'format', format?.label || 'Choose a format'),
  );
  foot.append(
    footButton('pencil', 'Edit', 'Choose features', () => { if (unlocked()) openConstructor(id); }),
    footButton('shuffle', '', 'Choose everything at random', () => { if (unlocked()) change(id, { random: true }, 'Randomize character'); }),
    footButton('copy', '', 'Copy the prompt', () => copyPrompt(id)),
    goButton(id, format?.aspect_ratio, unlocked),
  );
  showChosen(grid, id, pack, c);
  box.replaceChildren(head, grid, foot);
}

function chip(id, at, text) {
  return el('button', 'chr-chip', {
    type: 'button', textContent: text, title: `${text} (click to choose another ${at})`, onclick: () => { if (unlocked()) openConstructor(id, at); },
  });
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
    const it = await api('POST', onBoard('/characters'), { page: state.currentPage, ...body });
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
  const same = { style: c.style, format: c.format, note: c.note, traits: c.traits };
  add({ name: `${caption || 'Character'} (variation)`, bare: true, ...same, x: Math.round(x + w + BESIDE), y, w }, 'Duplicate character');
}

// A style of the user's own was renamed, perhaps: that changes no item.
function renameStyles() {
  for (const [id, node] of state.nodes) {
    const c = state.items.get(id)?.character;
    if (c) packOf(c.pack).then((pack) => sayStyle(node.querySelector('.chr-chip'), styleOf(pack, c.style)?.name), () => {});
  }
}

function sayStyle(chip, name) {
  if (chip && name && chip.textContent !== name) chip.textContent = name;
}

export function install() {
  $('#add-character').onclick = addNew;
  hooks.boardShown.push(renameStyles);
  hooks.itemTools.push((inner, it) => {
    if (it.kind !== 'character' || !it.character) return;
    inner.append(toolBtn(icon('plus', 16), 'Duplicate, to make a variation', () => duplicate(it.id)));
  });
}
