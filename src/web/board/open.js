// Opening a board on one of its pages (the one shown last, per board).

import { sayInAddress } from '../core/address.js';
import { api, boardUrl } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { place } from '../core/space.js';
import { onPage, state } from '../core/state.js';
import { undoLog } from '../core/undo.js';
import { scene } from '../gpu/scene.js';
import { $, world } from '../ui/dom.js';
import { resetDrawn, updateEmpty } from './draw.js';
import { ZOOM_DEFAULT, centerContent, measureViewport, restoreView } from './view.js';

const pageKey = (b) => 'page:' + b.id;

export function rememberPage(b, id) {
  try { localStorage.setItem(pageKey(b), id); } catch {}
}

export function pickPage(b) {
  const ids = (b.pages || []).map((p) => p.id);
  if (state.currentPage && ids.includes(state.currentPage)) return state.currentPage;
  let saved = null;
  try { saved = localStorage.getItem(pageKey(b)); } catch {}
  return ids.includes(saved) ? saved : ids[0] || null;
}

let going = 0;
export const stayHere = () => { going++; };

// Whoever goes to one board and then another ends up on the latter, whichever comes first.
export async function openBoard(id) {
  const mine = ++going, b = await api('GET', boardUrl(id));
  if (mine === going) showBoard(b);
}

export function showBoard(b) {
  stayHere();
  state.all.clear();
  for (const it of b.items) state.all.set(it.id, it);
  state.boardRev = b.rev;
  delete b.items;   // from here on they're in `all`
  state.board = b;
  state.boardId = b.id;
  state.currentPage = null;
  state.currentPage = pickPage(b);
  $('#home').hidden = true;
  $('#board').hidden = false;
  measureViewport();   // it had no size while hidden, and centring needs it
  sayInAddress(b.id);
  nameBoard(b);
  renderPage();
  for (const f of hooks.boardOpened) f();
  for (const f of hooks.boardShown) f(b);
}

export function nameBoard({ name, path }) {
  Object.assign(state.board, { name, path });
  $('#board-name').textContent = name;
  $('#board-name').title = path;
  document.title = name;
}

export function renderPage() {
  state.items.clear();
  resetDrawn();
  world.replaceChildren();
  state.selectedId = null;
  state.lastPointer = null;
  for (const f of hooks.pageCleared) f();
  for (const it of state.all.values()) if (onPage(it)) { state.items.set(it.id, it); place(it); }
  updateEmpty();
  undoLog.clear();
  if (!restoreView()) requestAnimationFrame(() => centerContent(ZOOM_DEFAULT));
  else scene.dirty();
}
