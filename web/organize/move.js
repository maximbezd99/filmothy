// "Move to page" on items. A reference isn't moved: its button goes to the original instead.

import { changeItem } from '../board/edit.js';
import { showPage } from '../board/pages.js';
import { focusItem, select, toolBtn } from '../board/select.js';
import { hooks } from '../core/hooks.js';
import { state } from '../core/state.js';
import { el, toast } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import * as popover from '../ui/popover.js';
import { boardPages, pageName } from './pages.js';

function renderButton(node, it) {
  const b = node.querySelector('.pg-move-btn');
  if (!b || !it) return;
  const kind = it.original ? 'original' : 'moveTo';
  b.hidden = boardPages().length < 2;
  b.title = it.original ? `Show original (on “${pageName(it.original.page)}”)` : 'Move to page';
  if (b.dataset.kind === kind) return;
  b.dataset.kind = kind;
  b.innerHTML = icon(kind, 17);
}

async function showOriginal({ page, id }) {
  popover.close();
  await showPage(page);
  focusItem(id);
}

function openMenu(button, id) {
  popover.open(button, { cls: 'lb-pop pg-menu', itemId: id }, (root, panel) => {
    panel.refresh = () => {
      const list = el('div', 'pg-list');
      list.append(...boardPages().filter((p) => p.id !== state.currentPage).map((p) => pageRow(p, id)));
      root.replaceChildren(el('div', 'pg-title', 'Move to page'), list);
    };
    panel.refresh();
  });
}

function pageRow(p, id) {
  const row = el('div', 'pg-row'), pick = el('button', 'pg-pick', { type: 'button', onclick: () => move(id, p) });
  pick.append(el('span', 'pg-name', p.name));
  if (state.items.get(id)?.also_on?.some((o) => o.page === p.id)) {   // once per page is enough
    pick.disabled = true;
    pick.append(el('span', 'pg-count', 'Has a reference'));
  }
  row.append(pick);
  return row;
}

function move(id, page) {
  popover.close();
  select(null);
  changeItem(id, 'Move to ' + page.name, { page: page.id });
  toast(`Moved to “${page.name}”`);
}

export function install() {
  hooks.itemTools.push((inner, { id }) => {
    const original = () => state.items.get(id)?.original;
    const b = toolBtn('', '', () => (original() ? showOriginal(original()) : openMenu(b, id)), 'pg-move-btn');
    popover.onHover(b, () => { if (!original()) openMenu(b, id); });
    inner.append(b);
  });
  hooks.itemRender.push(renderButton);
  const all = () => { for (const [id, node] of state.nodes) renderButton(node, state.items.get(id)); };
  hooks.boardShown.push(all);
  hooks.pageShown.push(all);
}
