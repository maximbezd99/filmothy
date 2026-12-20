// Pages: a switcher next to the board name (switch, add, rename, delete pages)
// a "Move to page" button on items ("Show original" on references), and "Reference" in the dock (show things
// from other pages here too). Uses app.js (currentPage, showPage,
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

// ---------- moving an item to another page ----------
// A reference isn't moved: its button goes to the original instead.

ICONS.original = '<path d="M18 13.5v4a2 2 0 0 1-2 2H6.5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h4"/><path d="M14 4.5h5.5V10M19.500 4.500l-8.500 8.500"/>';

hooks.itemTools.push((inner, item) => {
  const original = () => items.get(item.id)?.original;
  const b = toolBtn('', '', () => (original() ? showOriginal(item.id) : moveMenu(b, item.id)));
  hoverMenu(b, () => { if (!original()) moveMenu(b, item.id); });
  b.classList.add('pg-move-btn');
  inner.append(b);
});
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
  const { page, id: original } = items.get(id).original;
  await showPage(page);
  focusItem(original);
}
hooks.itemRender.push(renderMoveBtn);
const refreshMoveBtns = () => {
  for (const [id, n] of nodes) renderMoveBtn(n, items.get(id));
  $('#add-ref').hidden = pages().length < 2;
};
hooks.boardShown.push(refreshMoveBtns);
hooks.pageShown.push(refreshMoveBtns);

function moveMenu(anchor, id) {
  lbOpen(anchor, id, 'pg-menu', (root, m) => {
    m.refresh = () => {
      const title = el('div', 'pg-title', 'Move to page');
      const list = el('div', 'pg-list');
      const refs = new Set((items.get(id)?.also_on || []).map((p) => p.page));
      for (const p of pages().filter((p) => p.id !== currentPage)) {
        const pick = el('button', 'pg-pick');
        pick.type = 'button';
        pick.append(el('span', 'pg-name', p.name));
        if (refs.has(p.id)) {   // (once per page is enough)
          pick.disabled = true;
          pick.append(el('span', 'pg-count', 'Has a reference'));
        }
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

// ---------- Reference: show things from other pages on this one ----------
// Nothing is copied: it's the same item, with its own place and size here.

let refTab = null;   // the page looked at last
$('#add-ref').insertAdjacentHTML('afterbegin', icon('pages', 18));

$('#add-ref').onclick = async () => {
  let b;
  try { b = await api('GET', '/api/board'); } catch (err) { return toast(err.message); }
  const here = currentPage, at = viewCenter();
  const onHere = (it) => it.page === here || (it.also_on || []).some((p) => p.page === here);
  const from = b.pages.filter((p) => p.id !== here)
    .map((p) => ({ ...p, items: b.items.filter((i) => i.page === p.id).sort((a, c) => a.y - c.y || a.x - c.x) }))
    .filter((p) => p.items.length);
  let tab = from.some((p) => p.id === refTab) ? refTab : from[0]?.id;
  const chosen = new Map();   // file -> item (something on several pages is one thing)

  modal((box, close) => {
    const head = el('div', 'ref-head'), tabs = el('div', 'ref-tabs');
    head.append(el('h2', 'ref-title', 'Add from another page'), tabs);
    const body = el('div', 'ref-pick'), foot = el('div', 'ref-foot');
    const ok = button('', 'dark', () => { close(); showHere([...chosen.values()], here, at); });
    foot.append(el('span', 'ref-info', 'Shown here too, not copied. Changes to it show on every page.'), el('span', 'grow'), button('Cancel', 'ghost', close), ok);
    const marks = [];
    const mark = () => {
      const order = [...chosen.keys()];
      for (const [it, c] of marks) {
        const n = order.indexOf(it.file);
        c.classList.toggle('on', n >= 0);
        c.querySelector('.ref-pick-check').textContent = n < 0 ? '' : n + 1;
      }
      ok.textContent = order.length ? `Add ${order.length} item${order.length === 1 ? '' : 's'}` : 'Add';
      ok.disabled = !order.length;
    };
    const cell = (it) => {
      const c = el('button', 'ref-pick-cell');
      c.type = 'button';
      c.style.setProperty('--r', it.kind === 'text' ? 1.2 : it.iw && it.ih ? it.iw / it.ih : 1);
      const still = it.kind === 'image' ? imageUrl(it, 480) : it.poster ? filesUrl(it.poster, 480) : '';
      if (still) {
        const img = el('img');
        img.loading = 'lazy';
        img.alt = '';
        img.draggable = false;
        img.src = still;
        c.append(img);
      } else c.append(el('span', 'ref-pick-text', it.kind === 'text' ? it.text : it.caption || 'Video'));
      if (it.kind === 'video') c.append(el('span', 'ref-pick-video', it.seconds ? clockTime(it.seconds) : 'Video'));
      if (it.caption) c.title = it.caption;
      if (onHere(it)) {
        c.disabled = true;
        c.append(el('span', 'ref-pick-here', 'On this page'));
        return c;
      }
      c.append(el('span', 'ref-pick-check'));
      c.onclick = () => { if (!chosen.delete(it.file)) chosen.set(it.file, it); mark(); };
      marks.push([it, c]);
      return c;
    };
    const show = () => {
      tabs.replaceChildren(...from.map((p) => {
        const t = el('button', 'ref-tab' + (p.id === tab ? ' on' : ''));
        t.type = 'button';
        t.append(el('span', '', p.name), el('small', '', String(p.items.length)));
        t.onclick = () => { refTab = tab = p.id; show(); body.scrollTop = 0; };
        return t;
      }));
      marks.length = 0;
      const grid = el('div', 'ref-pick-grid');
      grid.append(...from.find((p) => p.id === tab).items.map(cell), el('span', 'ref-pick-fill'));
      body.replaceChildren(grid);
    };
    if (from.length) show();
    else body.append(el('p', 'modal-sub', 'There’s nothing on the other pages yet.'));
    box.append(head, body, foot);
    mark();
  }, 'ref-modal');
};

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
