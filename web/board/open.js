// Opening a board, and showing one of its pages: a board has pages, and the
// browser shows one at a time (remembered per board).

import { hooks } from '../core/hooks.js';
import { state } from '../core/state.js';
import { undoLog } from '../core/undo.js';
import { closeGen } from '../generate/panel.js';
import { renderJobs } from '../generate/video.js';
import { scene } from '../gpu/scene.js';
import { pretty } from '../home/home.js';
import { $, toast, world } from '../ui/dom.js';
import { showLinkInput } from './add.js';
import { place, resetDrawn, updateEmpty } from './draw.js';
import { catchUp } from './sync.js';
import { ZOOM_DEFAULT, centerContent, measureViewport, restoreView, saveViewNow } from './view.js';

const pageKey = () => 'page:' + state.board.path;
export const onPage = (it) => !state.board?.pages?.length || (it.page || state.board.pages[0].id) === state.currentPage;

export function pickPage(b) {
  const ids = (b.pages || []).map((p) => p.id);
  if (state.currentPage && ids.includes(state.currentPage)) return state.currentPage;
  let saved = null;
  try { saved = localStorage.getItem('page:' + b.path); } catch {}
  return ids.includes(saved) ? saved : ids[0] || null;
}

// Show another page of the open board.
export async function showPage(id) {
  if (!state.board || id === state.currentPage) return;
  try {
    // (every page's items are here already, and kept up to date)
    const known = () => state.board.pages.some((p) => p.id === id);
    if (!known() && (!await catchUp() || !known())) return;
    saveViewNow();
    state.currentPage = id;
    try { localStorage.setItem(pageKey(), id); } catch {}
    renderPage();
    for (const f of hooks.pageShown) f(state.board);
  } catch (err) { toast(err.message); }
}

export function showBoard(b) {
  state.all.clear();
  for (const it of b.items) state.all.set(it.id, it);
  state.boardRev = b.rev;
  delete b.items;   // (from here on, they're in `all`)
  state.board = b;
  state.currentPage = null;
  state.currentPage = pickPage(b);
  $('#home').hidden = true;
  $('#board').hidden = false;
  measureViewport();   // it had no size while hidden, and centring needs it
  $('#board-name').textContent = b.name;
  $('#board-name').title = pretty(b.path);
  document.title = b.name;
  renderPage();
  for (const f of hooks.boardShown) f(b);
}

// Every item of the board, for lists that go beyond the current page.
export async function wholeBoard() {
  await catchUp();
  return { pages: state.board.pages, items: [...state.all.values()] };
}

// Show the current page's items.
export function renderPage() {
  state.items.clear();
  resetDrawn();
  world.replaceChildren();
  state.selectedId = null;
  state.lastPointer = null;
  showLinkInput(false);
  closeGen();
  for (const it of state.all.values()) if (onPage(it)) { state.items.set(it.id, it); place(it); }
  renderJobs();
  updateEmpty();
  undoLog.clear();
  if (!restoreView()) requestAnimationFrame(() => centerContent(ZOOM_DEFAULT));
  else scene.dirty();
}
