// Pages: a switcher next to the board name (switch, add, rename, delete pages), a
// "Move to page" button on items ("Show original" on references), and "Reference" in
// the dock (show things from other pages here too).

import { updateEmpty, upsert } from '../board/draw.js';
import { changeItem, removeItem, restoreItem } from '../board/edit.js';
import { showPage, wholeBoard } from '../board/open.js';
import { select, toolBtn } from '../board/select.js';
import { focusItem, viewCenter } from '../board/view.js';
import { api, filesUrl, imageUrl } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { state } from '../core/state.js';
import { undoLog } from '../core/undo.js';
import { pickCell, picker } from '../generate/refs.js';
import { clockTime } from '../lib/format.js';
import { clamp } from '../lib/geometry.js';
import { $, button, el, toast } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { modal } from '../ui/modal.js';
import { hoverMenu, lbClose, lbMenu, lbOpen, lbSoftRefresh } from '../ui/popover.js';

const pages = () => state.board?.pages || [];
export const pageName = (id) => pages().find((p) => p.id === id)?.name || '';

// ---------- switcher in the top bar ----------

const pageBtn = el('button', 'page-btn', { type: 'button', title: 'Pages', onclick: () => pageMenu(pageBtn) });

function renderPageBtn() {
  pageBtn.querySelector('.page-label').textContent = pageName(state.currentPage);
  pageBtn.classList.toggle('single', pages().length < 2);
}

async function addPage(name) {
  const p = await api('POST', '/api/pages', { name });
  state.board.pages = [...pages(), p];
  return p;
}

function pageMenu(anchor) {
  lbOpen(anchor, null, 'pg-menu', (root, m) => {
    let renaming = null;     // page id whose name is being edited
    let confirmDel = null;   // page id waiting for a second click to delete
    let adding = false;

    async function rename(p, value) {
      const name = value.trim();
      renaming = null;
      if (name && name !== p.name) {
        try {
          const np = await api('PATCH', '/api/pages/' + encodeURIComponent(p.id), { name });
          state.board.pages = pages().map((x) => (x.id === np.id ? np : x));
          renderPageBtn();
        } catch (err) { toast(err.message); }
      }
      if (lbMenu === m) m.refresh();
    }

    async function remove(p) {
      try {
        await api('DELETE', '/api/pages/' + encodeURIComponent(p.id));
        state.board.pages = pages().filter((x) => x.id !== p.id);
        confirmDel = null;
        if (p.id === state.currentPage) { lbClose(); await showPage(state.board.pages[0].id); }
        else { renderPageBtn(); m.refresh(); }
        undoLog.clear();   // undo entries may point at items that went with the page
      } catch (err) { toast(err.message); }
    }

    m.refresh = () => {
      let focus = null;   // field to focus once it's in the page
      const list = el('div', 'pg-list');
      for (const p of pages()) {
        const row = el('div', 'pg-row' + (p.id === state.currentPage ? ' on' : ''));
        if (renaming === p.id) {
          const input = el('input', 'pg-input', { value: p.name, maxLength: 60, spellcheck: false });
          input.onkeydown = (e) => {
            if (e.key === 'Enter') { e.preventDefault(); rename(p, input.value); }
            if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); renaming = null; m.refresh(); }
          };
          input.onblur = () => { if (renaming === p.id) rename(p, input.value); };
          row.append(input);
          focus = () => { input.focus(); input.select(); };
        } else if (confirmDel === p.id) {
          const n = pageCount(p.id);
          const msg = el('span', 'pg-confirm', n ? `Delete “${p.name}” and its ${n} item${n === 1 ? '' : 's'}?` : `Delete “${p.name}”?`);
          const yes = el('button', 'pg-yes', { textContent: 'Delete', type: 'button', onclick: () => remove(p) });
          const no = el('button', 'pg-no', { textContent: 'Cancel', type: 'button', onclick: () => { confirmDel = null; m.refresh(); } });
          row.classList.add('confirm');
          row.append(msg, no, yes);
        } else {
          const pick = el('button', 'pg-pick', { type: 'button', onclick: () => { lbClose(); showPage(p.id); }, ondblclick: () => { if (!state.locked) { renaming = p.id; m.refresh(); } } });
          pick.append(el('span', 'lb-check', { innerHTML: p.id === state.currentPage ? icon('check', 16) : '' }), el('span', 'pg-name', p.name), el('span', 'pg-count', String(pageCount(p.id) ?? '')));
          row.append(pick, el('button', 'pg-act', { type: 'button', title: 'Rename', innerHTML: icon('pencil', 15), onclick: () => { renaming = p.id; confirmDel = null; m.refresh(); } }));
          if (pages().length > 1) row.append(el('button', 'pg-act del', { type: 'button', title: 'Delete page', innerHTML: icon('trash', 15), onclick: () => { confirmDel = p.id; renaming = null; m.refresh(); } }));
        }
        list.append(row);
      }

      const foot = el('div', 'pg-foot');
      if (adding) {
        const input = el('input', 'pg-input', { placeholder: 'Page name', maxLength: 60, spellcheck: false });
        const done = async () => {
          const name = input.value.trim();
          adding = false;
          if (!name) return m.refresh();
          try {
            const p = await addPage(name);
            lbClose();
            await showPage(p.id);
          } catch (err) { toast(err.message); if (lbMenu === m) m.refresh(); }
        };
        input.onkeydown = (e) => {
          if (e.key === 'Enter') { e.preventDefault(); done(); }
          if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); adding = false; m.refresh(); }
        };
        input.onblur = () => { if (adding) { adding = false; if (input.value.trim()) done(); else m.refresh(); } };
        foot.append(input);
        focus = () => input.focus();
      } else {
        foot.append(el('button', 'pg-add', { type: 'button', innerHTML: icon('plus', 16) + '<span>New page</span>', onclick: () => { adding = true; renaming = null; confirmDel = null; m.refresh(); } }));
      }
      root.replaceChildren(list, foot);
      focus?.();
      lbPlaceLeft();
    };
    m.refresh();
  });
  lbPlaceLeft();
}

// The menu hangs from the top bar's left side (lbPlace lines menus up on the right).
function lbPlaceLeft() {
  if (!lbMenu || lbMenu.anchor !== pageBtn) return;
  const r = pageBtn.getBoundingClientRect();
  const w = lbMenu.root.offsetWidth;
  lbMenu.root.style.left = clamp(r.left - 8, 12, Math.max(12, window.innerWidth - w - 12)) + 'px';
  lbMenu.root.style.top = r.bottom + 10 + 'px';
}

const pageCount = (id) => { let n = 0; for (const it of state.all.values()) if (it.page === id) n++; return n; };

// ---------- moving an item to another page ----------
// A reference isn't moved: its button goes to the original instead.

function renderMoveBtn(node, it) {
  const b = node.querySelector('.pg-move-btn');
  if (!b || !it) return;
  b.hidden = pages().length < 2;
  const kind = it.original ? 'original' : 'moveTo';
  if (b.dataset.kind !== kind) {
    b.dataset.kind = kind;
    b.innerHTML = icon(kind, 17);
  }
  b.title = it.original ? `Show original (on “${pageName(it.original.page)}”)` : 'Move to page';
}

async function showOriginal(id) {
  lbClose();
  const { page, id: original } = state.items.get(id).original;
  await showPage(page);
  focusItem(original);
}
const refreshMoveBtns = () => {
  for (const [id, n] of state.nodes) renderMoveBtn(n, state.items.get(id));
  $('#add-ref').hidden = pages().length < 2;
};

function moveMenu(anchor, id) {
  lbOpen(anchor, id, 'pg-menu', (root, m) => {
    m.refresh = () => {
      const title = el('div', 'pg-title', 'Move to page');
      const list = el('div', 'pg-list');
      const refs = new Set((state.items.get(id)?.also_on || []).map((p) => p.page));
      for (const p of pages().filter((p) => p.id !== state.currentPage)) {
        const pick = el('button', 'pg-pick', { type: 'button', onclick: () => {
          lbClose();
          select(null);
          changeItem(id, 'Move to ' + p.name, { page: p.id });
          toast(`Moved to “${p.name}”`);
        } });
        pick.append(el('span', 'pg-name', p.name));
        if (refs.has(p.id)) {   // (once per page is enough)
          pick.disabled = true;
          pick.append(el('span', 'pg-count', 'Has a reference'));
        }
        const row = el('div', 'pg-row');
        row.append(pick);
        list.append(row);
      }
      root.replaceChildren(title, list);
    };
    m.refresh();
  });
}

// ---------- Reference: show things from other pages on this one ----------
// Nothing is copied: it's the same item, with its own place and size here.

let refTab = null;   // the page looked at last

// Put them in rows around `at`, at the size they have on their own page.
async function showHere(list, page, at) {
  const gap = 40, perRow = Math.min(4, Math.ceil(Math.sqrt(list.length)));
  const height = (it) => (it.iw && it.ih ? it.w * it.ih / it.iw : 120);
  const rows = [];
  for (let i = 0; i < list.length; i += perRow) rows.push(list.slice(i, i + perRow));
  const tall = rows.map((r) => Math.max(...r.map(height)));
  let y = at.y - (tall.reduce((a, h) => a + h + gap, -gap)) / 2;
  const added = [];
  try {
    for (const [n, row] of rows.entries()) {
      let x = at.x - row.reduce((a, it) => a + it.w + gap, -gap) / 2;
      for (const it of row) {
        added.push(await api('POST', `/api/items/${encodeURIComponent(it.id)}/show`, { page, x: Math.round(x), y: Math.round(y) }));
        upsert(added.at(-1));
        x += it.w + gap;
      }
      y += tall[n] + gap;
    }
  } catch (err) { toast(err.message); }
  if (!added.length) return;
  updateEmpty();
  if (added.length === 1) select(added[0].id);
  let gone = [];
  undoLog.record({
    label: 'Add reference',
    undo: async () => { gone = []; for (const it of added) gone.push(await removeItem(it.id)); },
    redo: async () => { for (const g of gone) await restoreItem(g); },
  });
}

// The page switcher, the move button, and Reference in the dock.
export function install() {
  pageBtn.append(el('span', 'page-sep'), el('span', 'page-label'));
  $('.float.topbar').append(pageBtn);
  hooks.boardShown.push(() => { renderPageBtn(); lbSoftRefresh(); });
  hooks.pageShown.push(() => { renderPageBtn(); lbClose(); });
  hooks.itemTools.push((inner, item) => {
    const original = () => state.items.get(item.id)?.original;
    const b = toolBtn('', '', () => (original() ? showOriginal(item.id) : moveMenu(b, item.id)), 'pg-move-btn');
    hoverMenu(b, () => { if (!original()) moveMenu(b, item.id); });
    inner.append(b);
  });
  hooks.itemRender.push(renderMoveBtn);
  hooks.boardShown.push(refreshMoveBtns);
  hooks.pageShown.push(refreshMoveBtns);
  $('#add-ref').insertAdjacentHTML('afterbegin', icon('pages', 18));
  $('#add-ref').onclick = async () => {
    let b;
    try { b = await wholeBoard(); } catch (err) { return toast(err.message); }
    const here = state.currentPage, at = viewCenter();
    const onHere = (it) => it.page === here || (it.also_on || []).some((p) => p.page === here);
    const from = b.pages.filter((p) => p.id !== here)
      .map((p) => ({ ...p, items: b.items.filter((i) => i.page === p.id).sort((a, c) => a.y - c.y || a.x - c.x) }))
      .filter((p) => p.items.length);
    const tab = from.some((p) => p.id === refTab) ? refTab : from[0]?.id;
    const chosen = new Map();   // file -> item (something on several pages is one thing)

    modal((box, close) => {
      const ok = button('', 'dark', () => { close(); showHere([...chosen.values()], here, at); });
      const cell = (it) => {
        const still = it.kind === 'image' ? imageUrl(it, 480) : it.poster ? filesUrl(it.poster, 480) : '';
        const c = pickCell(it, still, it.kind === 'text' ? 1.2 : it.iw && it.ih ? it.iw / it.ih : 1);
        if (!still) c.append(el('span', 'ref-pick-text', it.kind === 'text' ? it.text : it.caption || 'Video'));
        if (it.kind === 'video') c.append(el('span', 'ref-pick-video', it.seconds ? clockTime(it.seconds) : 'Video'));
        if (onHere(it)) {
          c.disabled = true;
          c.append(el('span', 'ref-pick-here', 'On this page'));
          return c;
        }
        c.append(el('span', 'ref-pick-check'));
        c.onclick = () => { if (!chosen.delete(it.file)) chosen.set(it.file, it); pk.mark(); };
        return c;
      };
      const pk = picker(box, {
        title: 'Add from another page', pages: from, tab, cell, onTab: (t) => { refTab = t; },
        empty: 'There’s nothing on the other pages yet.',
        mark: (cells) => {
          const order = [...chosen.keys()];
          for (const c of cells) {
            const n = order.indexOf(c._it.file);
            c.classList.toggle('on', n >= 0);
            c.querySelector('.ref-pick-check').textContent = n < 0 ? '' : n + 1;
          }
          ok.textContent = order.length ? `Add ${order.length} item${order.length === 1 ? '' : 's'}` : 'Add';
          ok.disabled = !order.length;
        },
      });
      pk.foot.append(el('span', 'ref-info', 'Shown here too, not copied. Changes to it show on every page.'), el('span', 'grow'), button('Cancel', 'ghost', close), ok);
    }, 'ref-modal');
  };
}
