// Typing @ in the prompt shows pictures to point at; picking one attaches it and writes its name (@Image2).

import { wholeBoard } from '../board/pages.js';
import { gen, state } from '../core/state.js';
import { plural } from '../lib/format.js';
import { clamp } from '../lib/geometry.js';
import { $, el, toast } from '../ui/dom.js';
import { growPrompt, promptBox } from './controls.js';
import { modelInfo, modelLabel } from './models.js';
import { renderProblem } from './ref-row.js';
import { MAX_REFS, addRefs, hasFrames, refFromItem, sameImage, withRole } from './refs.js';

const FRAMES_ONLY = '@ is for references. Start and end frames are used as they are, so just describe what happens between them.';

let menu = null;   // { root, board (a promise), cells, at: the picked one }

function query() {
  const { selectionStart: caret, selectionEnd, value } = promptBox;
  if (caret !== selectionEnd) return null;
  const m = /(?:^|[^\p{L}\p{N}_])@([\p{L}\p{N}_]{0,30})$/u.exec(value.slice(0, caret));
  return m && { text: m[1].toLowerCase(), from: caret - m[1].length - 1 };
}

function close() {
  menu?.root.remove();
  menu = null;
}

async function render() {
  if (!query() || $('#gen').hidden) return close();
  if (!menu) {
    const root = el('div', 'menu at-menu', { onpointerdown: (e) => e.preventDefault() });   // the caret stays in the prompt
    menu = { root, board: wholeBoard().catch(() => null), cells: [], at: 0 };
    $('#gen').append(root);
    $('#gen-menu').hidden = true;
  }
  const mine = menu, board = await mine.board;
  if (menu !== mine) return;
  const q = query();   // more may have been typed meanwhile
  if (!q) return close();
  menu.cells = [];
  menu.at = 0;
  const say = (text) => menu.root.replaceChildren(el('p', 'at-none', text));
  if (whyNot()) return say(whyNot());
  const groups = [['Attached', attached(q.text)], ['On this board', others(board, q.text)]].filter(([, entries]) => entries.length);
  if (!groups.length) return q.text ? close() : say('There are no images on this board yet — add some first');
  const list = el('div', 'at-list');
  for (const [title, entries] of groups) list.append(el('div', 'at-title', title), grid(entries));
  menu.root.replaceChildren(list);
  pickOut(0);
}

function whyNot() {
  const m = modelInfo(gen.model);
  if (m && !m.max_references) return `${modelLabel(m.id)} doesn't take reference images`;
  return gen.mode === 'video' && hasFrames() ? FRAMES_ONLY : '';
}

const matches = (text, ...words) => words.some((w) => (w || '').toLowerCase().includes(text));

const attached = (text) => withRole('ref')
  .map((r, i) => ({ r, name: `Image ${i + 1}` }))
  .filter(({ r, name }) => matches(text, name.replace(' ', ''), r.label));

// The images that aren't attached, those on this page first; one that's on several pages once.
function others(board, text) {
  const { pages = [], items = [] } = board || {}, page = new Map(pages.map((p) => [p.id, p.name]));
  const taken = new Set(withRole('ref').map((r) => r.item)), files = new Set(), here = (it) => it.page === state.currentPage;
  return items
    .filter((it) => it.kind === 'image' && !/\.svg$/i.test(it.file) && !sameImage(it).some((id) => taken.has(id)))
    .filter((it) => matches(text, it.caption, page.get(it.page)))
    .sort((a, b) => here(b) - here(a) || a.page.localeCompare(b.page) || a.y - b.y || a.x - b.x)
    .filter((it) => !files.has(it.file) && files.add(it.file))
    .map((it) => ({ r: refFromItem(it), name: it.caption || '' }));
}

function grid(entries) {
  const g = el('div', 'at-grid');
  for (const { r, name } of entries) {
    const c = el('button', 'at-cell', { type: 'button', tabIndex: -1, title: name, onclick: () => use(r) });
    c.append(el('img', '', { loading: 'lazy', alt: name, draggable: false, src: r.thumb }));
    if (name) c.append(el('span', '', name));
    menu.cells.push(c);
    g.append(c);
  }
  return g;
}

function use(r) {
  const q = query(), indexOf = () => withRole('ref').findIndex((x) => x.item === r.item);
  close();
  if (!q) return;
  if (indexOf() < 0) {
    const max = modelInfo(gen.model)?.max_references ?? MAX_REFS;
    if (withRole('ref').length >= max) return toast(`${modelLabel(gen.model)} takes at most ${plural(max, 'reference image')}`);
    addRefs([r]);
  }
  promptBox.focus();
  promptBox.setRangeText(`@Image${indexOf() + 1} `, q.from, promptBox.selectionStart, 'end');
  growPrompt();
  renderProblem();
}

function pickOut(i) {
  menu.cells[menu.at].classList.remove('on');
  menu.at = clamp(i, 0, menu.cells.length - 1);
  menu.cells[menu.at].classList.add('on');
}

// The nearest one in the row below (`down`: 1) or above (-1).
function inNextRow(down) {
  const from = menu.cells[menu.at].getBoundingClientRect();
  let best = Infinity, to = menu.at;
  menu.cells.forEach((c, i) => {
    const r = c.getBoundingClientRect(), dy = (r.top - from.top) * down, d = dy * 1000 + Math.abs(r.left - from.left);
    if (dy > 4 && d < best) { best = d; to = i; }
  });
  return to;
}

export function mentionKey(e) {
  if (!menu || e.isComposing) return false;
  const to = { ArrowRight: () => menu.at + 1, ArrowLeft: () => menu.at - 1, ArrowDown: () => inNextRow(1), ArrowUp: () => inNextRow(-1) }[e.key];
  if (e.key === 'Escape') close();
  else if (!menu.cells.length) return false;
  else if (e.key === 'Enter' || e.key === 'Tab') menu.cells[menu.at].click();
  else if (to) {
    pickOut(to());
    menu.cells[menu.at].scrollIntoView({ block: 'nearest' });
  } else return false;
  e.preventDefault();
  e.stopPropagation();
  return true;
}

export function install() {
  promptBox.addEventListener('input', render);
  promptBox.addEventListener('click', () => { if (menu) render(); });
  promptBox.addEventListener('blur', close);
}
