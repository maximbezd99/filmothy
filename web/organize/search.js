// Search: find things on the board by what they show or say, in words. Images
// by what's in them, videos by any moment in them, texts by what they're about
// (the server keeps a vector of each, see search.rs). Opened with the search
// button, ⌘F, ⌘K or `/`; a result shows that item (on its page), and for a video
// the moment that matched.

import { showPage } from '../board/open.js';
import { focusItem } from '../board/view.js';
import { api, fileUrl, sleep } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { state } from '../core/state.js';
import { signInModal } from '../home/openrouter.js';
import { clockTenths } from '../lib/format.js';
import { clamp } from '../lib/geometry.js';
import { $, el, isTyping } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { pageName } from './pages.js';

export const search = {
  box: $('#search'),
  input: $('#search-input'),
  list: $('#search-list'),
  note: $('#search-note'),
  results: [],
  at: 0,          // the result picked with the arrow keys
  asked: '',      // the words the results are for
  timer: 0,
  seq: 0,         // (answers to older searches are dropped)
};

function openSearch() {
  if (!state.board) return;
  search.box.hidden = false;
  $('#search-btn').classList.add('on');
  search.input.focus();
  search.input.select();
  if (!search.input.value.trim()) searchStatus();
}

function closeSearch() {
  search.box.hidden = true;
  $('#search-btn').classList.remove('on');
  if (document.activeElement === search.input) search.input.blur();
}

// How much of the board can be searched, and what's in the way (no key…).
function showProgress(d) {
  search.note.replaceChildren();
  search.note.hidden = false;
  if (d.problem) {
    search.note.append(el('span', '', d.searchable ? `Only ${d.searchable} of ${d.items} items can be found: ${d.problem}.` : `Nothing can be found yet: ${d.problem}.`));
    if (/key/i.test(d.problem)) {
      search.note.append(' ', el('button', 'link-btn', { textContent: 'Sign in', type: 'button', onclick: () => { closeSearch(); signInModal(() => openSearch()); } }));
    }
  } else if (d.searchable < d.items && d.to_go) {
    search.note.textContent = `Getting the board ready to search: ${d.searchable} of ${d.items} items so far.`;
  } else if (!search.asked) {
    search.note.textContent = 'Find images, videos and texts by what they show or say: “a rider falling in the snow”, “red and gold”, “the ballroom”.';
  } else {
    search.note.hidden = true;
  }
}

async function searchStatus() {
  try {
    const d = await api('GET', '/api/search');
    if (!search.input.value.trim()) showProgress(d);
    // (while it's getting ready, say how far it got)
    if (d.to_go && !search.box.hidden) setTimeout(() => state.board && !search.box.hidden && !search.input.value.trim() && searchStatus(), 3000);
  } catch (err) {
    search.note.hidden = false;
    search.note.textContent = err.message;
  }
}

async function runSearch(q) {
  const n = ++search.seq;
  search.box.classList.add('busy');
  try {
    const d = await api('GET', '/api/search?' + new URLSearchParams({ q, limit: 30 }));
    if (n !== search.seq) return;
    search.asked = q;
    showProgress(d);
    showResults(d.pictures, d.texts);
    if (!search.results.length && !d.problem) {
      search.note.hidden = false;
      search.note.textContent = d.searchable ? 'Nothing found.' : 'Nothing can be found yet: the board is still getting ready to search.';
    }
  } catch (err) {
    if (n !== search.seq) return;
    search.note.hidden = false;
    search.note.textContent = err.message;
  } finally {
    if (n === search.seq) search.box.classList.remove('busy');
  }
}

// Pictures and texts apart: their scores can't be compared (see search.rs).

// The same thing shown on several pages: one row, with all of its pages.
function once(hits) {
  const byFile = new Map();
  for (const r of hits) {
    const it = state.all.get(r.id);
    if (!it) continue;
    const first = byFile.get(it.file);
    if (first) { if (!first.pages.includes(it.page)) first.pages.push(it.page); }
    else byFile.set(it.file, { ...r, pages: [it.page] });
  }
  return [...byFile.values()];
}

function showResults(pictures = [], texts = []) {
  pictures = once(pictures);
  texts = once(texts);
  search.results = [...pictures, ...texts];
  search.at = 0;
  search.list.replaceChildren();
  search.list.hidden = !search.results.length;
  // Two columns side by side (one under the other on a narrow screen), each scrolling on its own.
  const column = (title, list, from) => {
    const col = el('div', 'search-col');
    col.append(el('div', 'search-head', title));
    if (!list.length) col.append(el('div', 'search-none', 'Nothing found'));
    list.forEach((r, k) => col.append(resultRow(r, from + k)));
    search.list.append(col);
  };
  if (search.results.length) {
    column('Images and videos', pictures, 0);
    column('Texts', texts, pictures.length);
  }
  if (search.results.length) pickResult(0);
}

function resultRow(r, i) {
  const it = state.all.get(r.id);
  const row = el('button', 'search-row' + (it.kind === 'text' ? ' words' : ''), { type: 'button', onpointerenter: () => pickResult(i), onclick: () => goToResult(i) });
  const pic = el('div', 'search-pic');
  const file = r.still || (it.kind === 'image' ? it.file : it.poster);
  if (it.kind !== 'text' && file) pic.append(el('img', '', { alt: '', loading: 'lazy', src: fileUrl(file) + '?w=480' }));
  else {
    pic.classList.add('text');
    pic.innerHTML = icon('type', 18);
  }
  if (r.at != null) pic.append(el('span', 'search-at', clockTenths(r.at)));
  const words = el('div', 'search-words');
  const what = it.kind === 'text' ? (it.text || '').trim() : it.caption || it.file.split('/').pop().replace(/\.[^.]+$/, '');
  words.append(el('div', 'search-what', what));
  const where = [it.kind === 'video' ? (r.at != null ? `Video, at ${clockTenths(r.at)}` : 'Video') : it.kind === 'image' ? 'Image' : 'Text'];
  if (state.board.pages.length > 1) where.push(r.pages.map(pageName).join(', '));
  words.append(el('div', 'search-where', where.join(' · ')));
  row.append(pic, words);
  row.dataset.at = i;
  return row;
}

function pickResult(i, scroll) {
  search.at = i;
  for (const row of search.list.querySelectorAll('.search-row')) row.classList.toggle('picked', +row.dataset.at === i);
  if (scroll) search.list.querySelector(`.search-row[data-at="${i}"]`)?.scrollIntoView({ block: 'nearest' });
}

// Show a result on the board: its page, the item, and for a video the moment.
async function goToResult(i) {
  pickResult(i);
  let r = search.results[i];
  let it = r && state.all.get(r.id);
  if (!it) return;
  // (shown on this page too: that one, no need to leave it)
  const here = [...state.all.values()].find((o) => o.file === it.file && o.page === state.currentPage);
  if (here) { it = here; r = { ...r, id: here.id }; }
  else await showPage(it.page);
  // (once the page is laid out)
  requestAnimationFrame(() => {
    // (in the middle of what the panel leaves free, not under it)
    const covered = !search.box.hidden && innerWidth > 640 ? search.box.offsetWidth + 18 : 0;
    if (!focusItem(r.id, covered)) return;
    if (r.at == null) return;
    const box = state.nodes.get(r.id)?.querySelector('.vid');
    if (!box) return;
    box._equip?.(true);
    box._seekTo?.(r.at);
  });
}

// ---------- getting the board ready to search ----------
// A ring around the search button fills while pictures and texts are being
// made searchable (asked about once a second, only while that goes on).

const ring = (() => {
  const btn = $('#search-btn');
  btn.insertAdjacentHTML('beforeend', '<svg class="search-ring" viewBox="0 0 36 36" aria-hidden="true"><circle class="track" cx="18" cy="18" r="16.5"/><circle class="arc" cx="18" cy="18" r="16.5" pathLength="100"/></svg>');
  return { btn, arc: btn.querySelector('.search-ring .arc'), timer: 0 };
})();

function showIndexing(d) {
  const on = d.to_go > 0;
  ring.btn.classList.toggle('indexing', on);
  const done = on ? d.sent / (d.sent + d.to_go) : 1;
  ring.arc.style.strokeDasharray = `${Math.max(2, done * 100)} 100`;
  ring.btn.title = on ? `Getting the board ready to search: ${d.sent} of ${d.sent + d.to_go} pictures and texts (⌘F)` : 'Search (⌘F)';
  return on;
}

// (`grace`: after a change, how long to look for it to start: the board says it
// changed a moment before what's new is counted)
async function followIndexing(grace = 0) {
  if (ring.timer) return;
  ring.timer = 1;
  const until = Date.now() + grace;
  try {
    // (until the board is closed: then there's nothing to ask about)
    while (state.board) {
      const d = await api('GET', '/api/search');
      if (!showIndexing(d) && Date.now() >= until) break;
      if (!search.box.hidden && !search.input.value.trim()) showProgress(d);
      await sleep(1000);
    }
  } catch {}
  ring.timer = 0;
}

let seenRev = null;

// The search button and keys, and keeping the ring up to date.
export function install() {
  $('#search-btn').onclick = () => (search.box.hidden ? openSearch() : closeSearch());
  $('#search-close').onclick = closeSearch;
  // ⌘F / Ctrl+F and ⌘K / Ctrl+K: this search, not the browser's (also from the
  // search field, or while writing on the board); `/` when not typing.
  document.addEventListener('keydown', (e) => {
    if (!state.board || $('#board').hidden || !$('#modal-root').hidden) return;
    const key = e.key.toLowerCase(), mod = (e.metaKey || e.ctrlKey) && !e.altKey && !e.shiftKey;
    if ((mod && (key === 'f' || key === 'k')) || (e.key === '/' && !isTyping(e) && !state.editing)) {
      e.preventDefault();
      e.stopPropagation();
      openSearch();
    }
  }, true);
  search.input.addEventListener('input', () => {
    clearTimeout(search.timer);
    const q = search.input.value.trim();
    if (!q) { search.asked = ''; showResults([]); return searchStatus(); }
    search.timer = setTimeout(() => runSearch(q), 300);
  });
  search.input.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') { e.preventDefault(); return closeSearch(); }
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      if (!search.results.length) return;
      pickResult(clamp(search.at + (e.key === 'ArrowDown' ? 1 : -1), 0, search.results.length - 1), true);
    } else if (e.key === 'Enter') {
      e.preventDefault();
      const q = search.input.value.trim();
      // (words not searched for yet: search now, then show the first)
      if (q && q !== search.asked) { clearTimeout(search.timer); runSearch(q).then(() => search.results.length && goToResult(0)); }
      else if (search.results.length) goToResult(search.at);
    }
  });
  hooks.synced.push((r) => {
    if (!state.board) return;
    const changed = seenRev !== null && r.rev !== seenRev;
    seenRev = r.rev;
    if (r.indexing || changed) followIndexing(changed ? 2000 : 0);
  });
  // Another board: start afresh.
  hooks.boardShown.push(() => {
    closeSearch();
    search.input.value = '';
    search.asked = '';
    showResults([]);
  });
}
