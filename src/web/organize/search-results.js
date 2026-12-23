import { showPage } from '../board/pages.js';
import { focusItem } from '../board/select.js';
import { showMoment } from '../board/video.js';
import { fileUrl } from '../core/api.js';
import { state } from '../core/state.js';
import { clockTenths } from '../lib/format.js';
import { clamp } from '../lib/geometry.js';
import { fileStem } from '../lib/item.js';
import { $, el } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { pageName } from './pages.js';

const list = $('#search-list');

export const found = { results: [], at: 0 };   // `at`: the one picked with the arrow keys

// The same thing shown on several pages is one row, with all of its pages.
function once(hits) {
  const byFile = new Map();
  for (const hit of hits) {
    const it = state.all.get(hit.id), first = it && byFile.get(it.file);
    if (!it) continue;
    if (!first) byFile.set(it.file, { ...hit, pages: [it.page] });
    else if (!first.pages.includes(it.page)) first.pages.push(it.page);
  }
  return [...byFile.values()];
}

// Pictures and texts apart: their scores can't be compared (src/server/app/search).
export function showResults(pictures = [], texts = []) {
  pictures = once(pictures);
  texts = once(texts);
  found.results = [...pictures, ...texts];
  list.hidden = !found.results.length;
  list.replaceChildren();
  if (list.hidden) { found.at = 0; return; }
  list.append(column('Images and videos', pictures, 0), column('Texts', texts, pictures.length));
  pick(0);
}

function column(title, hits, from) {
  const col = el('div', 'search-col');
  col.append(el('div', 'search-head', title), ...hits.map((r, k) => row(r, from + k)));
  if (!hits.length) col.append(el('div', 'search-none', 'Nothing found'));
  return col;
}

function row(r, i) {
  const it = state.all.get(r.id), words = el('div', 'search-words');
  const b = el('button', 'search-row' + (it.kind === 'text' ? ' words' : ''), {
    type: 'button', onpointerenter: () => pick(i), onclick: () => showOnBoard(i),
  });
  const kind = it.kind === 'video' ? (r.at != null ? `Video, at ${clockTenths(r.at)}` : 'Video') : it.kind === 'image' ? 'Image' : 'Text';
  const where = state.board.pages.length > 1 ? `${kind} · ${r.pages.map(pageName).join(', ')}` : kind;
  const what = it.kind === 'text' ? (it.text || '').trim() : it.caption || fileStem(it.file);
  words.append(el('div', 'search-what', what), el('div', 'search-where', where));
  b.append(picture(r, it), words);
  b.dataset.at = i;
  return b;
}

function picture(r, it) {
  const pic = el('div', 'search-pic'), file = r.still || (it.kind === 'image' ? it.file : it.poster);
  if (it.kind !== 'text' && file) pic.append(el('img', '', { alt: '', loading: 'lazy', src: fileUrl(file) + '?w=480' }));
  else {
    pic.classList.add('text');
    pic.innerHTML = icon('type', 18);
  }
  if (r.at != null) pic.append(el('span', 'search-at', clockTenths(r.at)));
  return pic;
}

function pick(i) {
  found.at = i;
  for (const b of list.querySelectorAll('.search-row')) b.classList.toggle('picked', +b.dataset.at === i);
}

export function pickNext(step) {
  if (!found.results.length) return;
  pick(clamp(found.at + step, 0, found.results.length - 1));
  list.querySelector('.search-row.picked')?.scrollIntoView({ block: 'nearest' });
}

export async function showOnBoard(i) {
  pick(i);
  const r = found.results[i], it = r && state.all.get(r.id);
  if (!it) return;
  const here = [...state.all.values()].find((o) => o.file === it.file && o.page === state.currentPage);
  if (!here) await showPage(it.page);
  const { id } = here || it;
  // Once the page is laid out.
  requestAnimationFrame(() => {
    const box = $('#search'), covered = !box.hidden && innerWidth > 640 ? box.offsetWidth + 18 : 0;
    if (focusItem(id, covered) && r.at != null) showMoment(state.nodes.get(id), r.at);
  });
}
