import { hooks } from '../core/hooks.js';
import { state } from '../core/state.js';
import { toast } from '../ui/dom.js';
import { rememberPage, renderPage } from './open.js';
import { catchUp } from './sync.js';
import { saveViewNow } from './view.js';

export async function showPage(id) {
  if (!state.board || id === state.currentPage) return;
  try {
    const known = () => state.board.pages.some((p) => p.id === id);
    if (!known() && (!await catchUp() || !known())) return;
    saveViewNow();
    state.currentPage = id;
    rememberPage(state.board, id);
    renderPage();
    for (const f of hooks.pageShown) f(state.board);
  } catch (err) { toast(err.message); }
}

export async function wholeBoard() {
  await catchUp();
  return { pages: state.board.pages, items: [...state.all.values()] };
}

// The pages that have items `wanted`, with those as `items`, in reading order.
export const itemsByPage = ({ pages, items }, wanted) => pages
  .map((p) => ({ ...p, items: items.filter((it) => it.page === p.id && wanted(it)).sort((a, b) => a.y - b.y || a.x - b.x) }))
  .filter((p) => p.items.length);
