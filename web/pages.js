// Pages: a switcher next to the board name (switch, add, rename, delete pages)
// and a "Move to page" button on items. Uses app.js (currentPage, showPage,
// changeItem, hooks) and the popover from labels.js (lbOpen / lbClose).

ICONS.pages = '<rect x="4.5" y="6.5" width="12" height="14" rx="2"/><path d="M8 3.5h9.5a2 2 0 0 1 2 2V17"/>';
ICONS.moveTo = '<rect x="3.5" y="5.5" width="12" height="14" rx="2"/><path d="M13 12.5h8m-3-3 3 3-3 3"/>';
ICONS.plus = ICONS.plus || '<path d="M12 5v14M5 12h14"/>';
ICONS.pencil = ICONS.pencil || '<path d="m14.5 5.5 4 4L8 20H4v-4z"/>';

const pages = () => board?.pages || [];
const pageName = (id) => pages().find((p) => p.id === id)?.name || '';

// ---------- switcher in the top bar ----------

const pageBtn = el('button', 'page-btn');
pageBtn.type = 'button';
pageBtn.title = 'Pages';
pageBtn.append(el('span', 'page-sep'), el('span', 'page-label'));
$('.float.topbar').append(pageBtn);
pageBtn.onclick = () => pageMenu(pageBtn);

function renderPageBtn() {
  pageBtn.querySelector('.page-label').textContent = pageName(currentPage);
  pageBtn.classList.toggle('single', pages().length < 2);
}
hooks.boardShown.push(() => { renderPageBtn(); lbSoftRefresh(); });
hooks.pageShown.push(() => { renderPageBtn(); lbClose(); });

async function addPage(name) {
  const p = await api('POST', '/api/pages', { name });
  board.pages = [...pages(), p];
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
          board.pages = pages().map((x) => (x.id === np.id ? np : x));
          renderPageBtn();
        } catch (err) { toast(err.message); }
      }
      if (lbMenu === m) m.refresh();
    }

    async function remove(p) {
      try {
        await api('DELETE', '/api/pages/' + encodeURIComponent(p.id));
        board.pages = pages().filter((x) => x.id !== p.id);
        confirmDel = null;
        if (p.id === currentPage) { lbClose(); await showPage(board.pages[0].id); }
        else { renderPageBtn(); m.refresh(); }
        undoLog.clear();   // undo entries may point at items that went with the page
      } catch (err) { toast(err.message); }
    }

    m.refresh = () => {
      let focus = null;   // field to focus once it's in the page
      const list = el('div', 'pg-list');
      for (const p of pages()) {
        const row = el('div', 'pg-row' + (p.id === currentPage ? ' on' : ''));
        if (renaming === p.id) {
          const input = el('input', 'pg-input');
          input.value = p.name;
          input.maxLength = 60;
          input.spellcheck = false;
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
          const yes = el('button', 'pg-yes', 'Delete');
          yes.type = 'button';
          yes.onclick = () => remove(p);
          const no = el('button', 'pg-no', 'Cancel');
          no.type = 'button';
          no.onclick = () => { confirmDel = null; m.refresh(); };
          row.classList.add('confirm');
          row.append(msg, no, yes);
        } else {
          const pick = el('button', 'pg-pick');
          pick.type = 'button';
          const chk = el('span', 'lb-check');
          if (p.id === currentPage) chk.innerHTML = icon('check', 16);
          pick.append(chk, el('span', 'pg-name', p.name), el('span', 'pg-count', String(pageCount(p.id) ?? '')));
          pick.onclick = () => { lbClose(); showPage(p.id); };
          pick.ondblclick = () => { if (!locked) { renaming = p.id; m.refresh(); } };
          const ren = el('button', 'pg-act');
          ren.type = 'button';
          ren.title = 'Rename';
          ren.innerHTML = icon('pencil', 15);
          ren.onclick = () => { renaming = p.id; confirmDel = null; m.refresh(); };
          row.append(pick, ren);
          if (pages().length > 1) {
            const del = el('button', 'pg-act del');
            del.type = 'button';
            del.title = 'Delete page';
            del.innerHTML = icon('trash', 15);
            del.onclick = () => { confirmDel = p.id; renaming = null; m.refresh(); };
            row.append(del);
          }
        }
        list.append(row);
      }

      const foot = el('div', 'pg-foot');
      if (adding) {
        const input = el('input', 'pg-input');
        input.placeholder = 'Page name';
        input.maxLength = 60;
        input.spellcheck = false;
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
        const add = el('button', 'pg-add');
        add.type = 'button';
        add.innerHTML = icon('plus', 16) + '<span>New page</span>';
        add.onclick = () => { adding = true; renaming = null; confirmDel = null; m.refresh(); };
        foot.append(add);
      }
      root.replaceChildren(list, foot);
      focus?.();
      lbPlaceLeft();
    };
    loadCounts().then(() => { if (lbMenu === m && !renaming && !adding) m.refresh(); });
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

// Item counts per page (the browser only holds the current page's items).
let counts = {};
const pageCount = (id) => (id === currentPage ? items.size : counts[id]);
async function loadCounts() {
  try {
    const b = await api('GET', '/api/board');
    counts = {};
    for (const it of b.items) counts[it.page] = (counts[it.page] || 0) + 1;
  } catch {}
}

// ---------- "Move to page" on items ----------

hooks.itemTools.push((inner, item) => {
  const b = toolBtn(icon('moveTo', 17), 'Move to page', () => moveMenu(b, item.id));
  hoverMenu(b, () => moveMenu(b, item.id));
  b.classList.add('pg-move-btn');
  inner.append(b);
});
// Only useful with more than one page.
hooks.itemRender.push((node) => {
  const b = node.querySelector('.pg-move-btn');
  if (b) b.hidden = pages().length < 2;
});
const refreshMoveBtns = () => { for (const n of nodes.values()) { const b = n.querySelector('.pg-move-btn'); if (b) b.hidden = pages().length < 2; } };
hooks.boardShown.push(refreshMoveBtns);
hooks.pageShown.push(refreshMoveBtns);

function moveMenu(anchor, id) {
  lbOpen(anchor, id, 'pg-menu', (root, m) => {
    m.refresh = () => {
      const title = el('div', 'pg-title', 'Move to page');
      const list = el('div', 'pg-list');
      for (const p of pages().filter((p) => p.id !== currentPage)) {
        const pick = el('button', 'pg-pick');
        pick.type = 'button';
        pick.append(el('span', 'pg-name', p.name));
        pick.onclick = () => {
          lbClose();
          select(null);
          changeItem(id, 'Move to ' + p.name, { page: p.id });
          toast(`Moved to “${p.name}”`);
        };
        const row = el('div', 'pg-row');
        row.append(pick);
        list.append(row);
      }
      root.replaceChildren(title, list);
    };
    m.refresh();
  });
}
