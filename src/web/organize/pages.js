import { showPage } from '../board/pages.js';
import { api, onBoard } from '../core/api.js';
import { state } from '../core/state.js';
import { undoLog } from '../core/undo.js';

export const boardPages = () => state.board?.pages || [];
export const pageName = (id) => boardPages().find((p) => p.id === id)?.name || '';

export function pageCount(id) {
  let n = 0;
  for (const it of state.all.values()) if (it.page === id) n++;
  return n;
}

const pageUrl = (id) => onBoard('/pages/' + encodeURIComponent(id));

export async function addPage(name) {
  const p = await api('POST', onBoard('/pages'), { name });
  state.board.pages = [...boardPages(), p];
  await showPage(p.id);
}

export async function renamePage(id, name) {
  const p = await api('PATCH', pageUrl(id), { name });
  state.board.pages = boardPages().map((x) => (x.id === id ? p : x));
}

export async function deletePage(id) {
  await api('DELETE', pageUrl(id));
  state.board.pages = boardPages().filter((x) => x.id !== id);
  if (id === state.currentPage) await showPage(state.board.pages[0].id);
  undoLog.clear();   // undo entries may be about items that went with the page
}
