// Priority and tags for items: toolbar buttons, their menus, and how
// prioritized / disabled / tagged items look on the board.

ICONS.star = '<path d="M12 4.2l2.4 4.9 5.4.8-3.9 3.8.9 5.3-4.8-2.5-4.8 2.5.9-5.3-3.9-3.8 5.4-.8Z"/>';
ICONS.eyeOff = '<path d="M4 4l16 16"/><path d="M10.3 6.2A9 9 0 0 1 12 6c4.8 0 8 4.2 8.6 6-.3.9-1.2 2.4-2.6 3.7M6.8 7.8C5 9 3.8 10.8 3.4 12c.6 1.8 3.8 6 8.6 6 1.5 0 2.9-.4 4-1"/><path d="M10 10a3 3 0 0 0 4 4"/>';
ICONS.tag = '<path d="M4 12.2V5.5A1.5 1.5 0 0 1 5.5 4h6.7a1.5 1.5 0 0 1 1 .4l6.9 6.9a1.5 1.5 0 0 1 0 2.1l-6.7 6.7a1.5 1.5 0 0 1-2.1 0l-6.9-6.9a1.5 1.5 0 0 1-.4-1Z"/><circle cx="8.6" cy="8.6" r="1.2"/>';
ICONS.dots = '<circle cx="6" cy="12" r=".6"/><circle cx="12" cy="12" r=".6"/><circle cx="18" cy="12" r=".6"/>';

const TAG_COLORS = ['gray', 'red', 'orange', 'yellow', 'green', 'blue', 'purple', 'pink'];

const PRIORITIES = [
  { id: 'prioritized', name: 'Prioritized', hint: 'A key reference. Assistants look here first.', label: 'Prioritize' },
  { id: 'default', name: 'Default', hint: 'A regular part of the board.', label: 'Reset priority' },
  { id: 'disabled', name: 'Disabled', hint: 'Stays on the board, but assistants skip it.', label: 'Disable' },
];

const filledIcon = (name, size) => icon(name, size).replace('fill="none"', 'fill="currentColor"');
const prioOf = (it) => it?.priority || 'default';
const tagsOf = (it) => it?.tags || [];
const boardTags = () => board?.tags || [];

function prioIcon(p, size = 17) {
  if (p === 'prioritized') return filledIcon('star', size);
  if (p === 'disabled') return icon('eyeOff', size);
  return icon('star', size);
}

// ---------- popover menus (screen space, one at a time) ----------

let lbMenu = null;   // { root, anchor, itemId, refresh }

// Redraw an open menu after an outside change, unless a tag name is being edited.
function lbSoftRefresh() {
  if (!lbMenu) return;
  const a = document.activeElement;
  if (a?.classList.contains('lb-name') && lbMenu.root.contains(a)) return;
  lbMenu.refresh();
}

function lbClose() {
  if (!lbMenu) return;
  lbMenu.root.remove();
  lbMenu = null;
}

function lbPlace() {
  if (!lbMenu) return;
  const { root, anchor } = lbMenu;
  const r = anchor.getBoundingClientRect();
  const pad = 12, gap = 8;
  const w = root.offsetWidth, h = root.offsetHeight;
  const vw = window.innerWidth, vh = window.innerHeight;
  let left = r.right - w;                          // line up with the button's right edge
  left = clamp(left, pad, Math.max(pad, vw - w - pad));
  let top = r.bottom + gap;                        // prefer below the button
  if (top + h > vh - pad && r.top - gap - h >= pad) top = r.top - gap - h;
  top = clamp(top, pad, Math.max(pad, vh - h - pad));
  root.style.left = left + 'px';
  root.style.top = top + 'px';
}

// Open a menu under `anchor` (a toolbar button). Clicking the same button again closes it.
function lbOpen(anchor, itemId, cls, build) {
  const same = lbMenu && lbMenu.anchor === anchor;
  // Opened by hovering, then clicked: keep it open (it stays until a click elsewhere).
  if (same && lbMenu.hover) { lbMenu.hover = false; return; }
  lbClose();
  if (same) return;
  const root = el('div', 'lb-pop ' + cls);
  root.onpointerdown = (e) => { e.stopPropagation(); if (lbMenu) lbMenu.hover = false; };
  root.addEventListener('keydown', () => { if (lbMenu) lbMenu.hover = false; });
  root.addEventListener('pointerenter', () => clearTimeout(lbHover.close));
  root.addEventListener('pointerleave', (e) => { if (e.pointerType === 'mouse') lbHoverClose(); });
  root.ondblclick = (e) => e.stopPropagation();
  root.onwheel = (e) => e.stopPropagation();
  lbMenu = { root, anchor, itemId, refresh() {} };
  document.body.append(root);
  build(root, lbMenu);
  lbPlace();
}

// Toolbar buttons with a menu open it when the mouse rests on them, and it
// closes again when the mouse leaves both (unless it was clicked or typed in).
const lbHover = { open: 0, close: 0 };
function lbHoverClose() {
  clearTimeout(lbHover.close);
  lbHover.close = setTimeout(() => { if (lbMenu?.hover) lbClose(); }, 280);
}
function hoverMenu(btn, open) {
  btn.addEventListener('pointerenter', (e) => {
    if (e.pointerType !== 'mouse' || e.buttons) return;
    clearTimeout(lbHover.close);
    clearTimeout(lbHover.open);
    if (lbMenu?.anchor === btn) return;
    // Quick when moving between menu buttons; a short pause otherwise, so
    // passing over the toolbar doesn't pop menus open.
    const fromMenu = !!lbMenu?.hover;
    lbHover.open = setTimeout(() => {
      if (!btn.isConnected || lbMenu?.anchor === btn) return;
      if (lbMenu && !lbMenu.hover) return;   // a pinned menu stays until clicked away
      open();
      if (lbMenu?.anchor === btn) lbMenu.hover = true;
    }, fromMenu ? 60 : 180);
  });
  // A click decides by itself (open / pin / close): drop a pending hover-open.
  btn.addEventListener('pointerdown', () => clearTimeout(lbHover.open));
  btn.addEventListener('pointerleave', (e) => {
    if (e.pointerType !== 'mouse') return;
    clearTimeout(lbHover.open);
    if (lbMenu?.anchor === btn) lbHoverClose();
  });
}

document.addEventListener('pointerdown', (e) => {
  if (!lbMenu) return;
  if (lbMenu.root.contains(e.target) || lbMenu.anchor.contains(e.target)) return;
  lbClose();
}, true);
document.addEventListener('keydown', (e) => {
  if (lbMenu && e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); lbClose(); }
}, true);
document.addEventListener('wheel', (e) => {
  if (lbMenu && !lbMenu.root.contains(e.target)) lbClose();
}, { capture: true, passive: true });
window.addEventListener('resize', lbClose);
window.addEventListener('blur', () => { if (!lbMenu?.root.contains(document.activeElement)) lbClose(); });
// Panning or zooming moves the button away from the menu: close it.
new MutationObserver(lbClose).observe(world, { attributes: true, attributeFilter: ['style'] });

// ---------- priority ----------

function priorityMenu(anchor, id) {
  lbOpen(anchor, id, 'lb-prio', (root, m) => {
    m.refresh = () => {
      const cur = prioOf(items.get(id));
      root.replaceChildren(...PRIORITIES.map((p) => {
        const b = el('button', 'lb-opt' + (p.id === cur ? ' on' : ''));
        b.type = 'button';
        b.dataset.priority = p.id;
        const ic = el('span', 'lb-opt-ic ' + p.id);
        ic.innerHTML = prioIcon(p.id, 18);
        const txt = el('span', 'lb-opt-txt');
        txt.append(el('span', 'lb-opt-name', p.name), el('span', 'lb-opt-hint', p.hint));
        const chk = el('span', 'lb-check');
        if (p.id === cur) chk.innerHTML = icon('check', 16);
        b.append(ic, txt, chk);
        b.onclick = () => {
          lbClose();
          const it = items.get(id);
          if (it && prioOf(it) !== p.id) changeItem(id, p.label, { priority: p.id });
        };
        return b;
      }));
    };
    m.refresh();
  });
}

// ---------- tags ----------

function nextTagColor() {
  const used = new Set(boardTags().map((t) => t.color));
  const order = ['blue', 'green', 'orange', 'purple', 'pink', 'yellow', 'red', 'gray'];
  return order.find((c) => !used.has(c)) || order[boardTags().length % order.length];
}

function swatches(current, onPick) {
  const row = el('div', 'lb-swatches');
  for (const c of TAG_COLORS) {
    const s = el('button', 'lb-swatch lb-c-' + c + (c === current ? ' on' : ''));
    s.type = 'button';
    s.title = c[0].toUpperCase() + c.slice(1);
    s.dataset.color = c;
    s.onclick = () => onPick(c);
    row.append(s);
  }
  return row;
}

function setItemTags(id, tags, label) {
  changeItem(id, label, { tags });
}

function toggleTag(id, tagId) {
  const it = items.get(id);
  if (!it) return;
  const tags = tagsOf(it);
  if (tags.includes(tagId)) setItemTags(id, tags.filter((t) => t !== tagId), 'Remove tag');
  else setItemTags(id, [...tags, tagId], 'Add tag');
}

function refreshAllChips() {
  for (const [id, node] of nodes) {
    const it = items.get(id);
    if (it) renderChips(node, it);
  }
}

async function createTag(name, color) {
  const t = await api('POST', '/api/tags', { name, color });
  if (!board) return t;
  board.tags = board.tags || [];
  if (!board.tags.some((x) => x.id === t.id)) board.tags.push(t);
  return t;
}

async function updateTag(tagId, patch) {
  const t = await api('PATCH', '/api/tags/' + encodeURIComponent(tagId), patch);
  const cur = boardTags().find((x) => x.id === tagId);
  if (cur) Object.assign(cur, t && t.id ? t : patch);
  refreshAllChips();
}

async function deleteTag(tagId) {
  await api('DELETE', '/api/tags/' + encodeURIComponent(tagId));
  if (board) board.tags = boardTags().filter((x) => x.id !== tagId);
  for (const it of items.values()) {
    if (tagsOf(it).includes(tagId)) { it.tags = it.tags.filter((t) => t !== tagId); upsert(it); }
  }
}

function tagMenu(anchor, id) {
  lbOpen(anchor, id, 'lb-tags', (root, m) => {
    let editingId = null;     // tag whose settings are open
    let confirmDel = null;    // tag waiting for a second click to delete
    let newColor = nextTagColor();
    let colorPicked = false;
    let busy = false;

    const field = el('div', 'lb-field');
    field.innerHTML = icon('tag', 16);
    const input = el('input');
    input.placeholder = 'Add or find a tag';
    input.autocomplete = 'off';
    input.spellcheck = false;
    input.maxLength = 60;
    field.append(input);
    const list = el('div', 'lb-list');
    const create = el('div', 'lb-create');
    root.append(field, list, create);

    const query = () => input.value.trim();
    const exact = () => boardTags().find((t) => t.name.toLowerCase() === query().toLowerCase());

    async function doCreate() {
      const name = query();
      if (!name || busy) return;
      const found = exact();
      if (found) {
        if (!tagsOf(items.get(id)).includes(found.id)) toggleTag(id, found.id);
        input.value = '';
        return m.refresh();
      }
      busy = true;
      try {
        const t = await createTag(name, newColor);
        const it = items.get(id);
        if (it && !tagsOf(it).includes(t.id)) setItemTags(id, [...tagsOf(it), t.id], 'Add tag');
        input.value = '';
        colorPicked = false;
        newColor = nextTagColor();
      } catch (err) {
        toast(err.message);
      } finally {
        busy = false;
        if (lbMenu === m) { m.refresh(); input.focus(); }
      }
    }

    function editor(t) {
      const box = el('div', 'lb-edit');
      const name = el('input', 'lb-name');
      name.value = t.name;
      name.maxLength = 60;
      name.spellcheck = false;
      const commit = async () => {
        const v = name.value.trim();
        if (!v || v === t.name) { name.value = t.name; return; }
        try { await updateTag(t.id, { name: v }); } catch (err) { toast(err.message); name.value = t.name; }
        if (lbMenu === m) m.refresh();
      };
      name.onkeydown = (e) => {
        if (e.key === 'Enter') { e.preventDefault(); commit(); input.focus(); }
      };
      name.onblur = commit;
      const sw = swatches(t.color, async (c) => {
        try { await updateTag(t.id, { color: c }); } catch (err) { toast(err.message); }
        if (lbMenu === m) m.refresh();
      });
      const uses = [...items.values()].filter((it) => tagsOf(it).includes(t.id)).length;
      const del = el('button', 'lb-del' + (confirmDel === t.id ? ' confirm' : ''));
      del.type = 'button';
      if (confirmDel === t.id) {
        del.innerHTML = icon('trash', 15) + `<span>Delete from ${uses === 1 ? '1 item' : uses + ' items'}?</span><small>Confirm</small>`;
      } else {
        del.innerHTML = icon('trash', 15) + '<span>Delete tag</span>' +
          (uses ? `<small>on ${uses === 1 ? '1 item' : uses + ' items'}</small>` : '');
      }
      del.onclick = async () => {
        if (!uses || confirmDel === t.id) {
          try { await deleteTag(t.id); } catch (err) { toast(err.message); }
          editingId = confirmDel = null;
        } else {
          confirmDel = t.id;
        }
        if (lbMenu === m) m.refresh();
      };
      box.append(name, sw, del);
      return box;
    }

    m.refresh = () => {
      const it = items.get(id);
      if (!it) return lbClose();
      const on = new Set(tagsOf(it));
      const q = query().toLowerCase();
      const shown = boardTags().filter((t) => !q || t.name.toLowerCase().includes(q));
      list.replaceChildren();
      for (const t of shown) {
        const row = el('div', 'lb-row' + (on.has(t.id) ? ' on' : '') + (editingId === t.id ? ' open' : ''));
        row.dataset.tag = t.id;
        const tog = el('button', 'lb-toggle');
        tog.type = 'button';
        const dot = el('span', 'lb-dot lb-c-' + t.color);
        const chk = el('span', 'lb-check');
        if (on.has(t.id)) chk.innerHTML = icon('check', 16);
        tog.append(dot, el('span', 'lb-tag-name', t.name), chk);
        tog.onclick = () => { toggleTag(id, t.id); input.focus({ preventScroll: true }); };
        const more = el('button', 'lb-more');
        more.type = 'button';
        more.title = 'Color, name, delete';
        more.innerHTML = icon('dots', 16);
        more.onclick = () => {
          editingId = editingId === t.id ? null : t.id;
          confirmDel = null;
          m.refresh();
        };
        row.append(tog, more);
        list.append(row);
        if (editingId === t.id) list.append(editor(t));
      }
      if (!boardTags().length && !q) list.append(el('div', 'lb-empty', 'No tags yet. Type a name to make one.'));
      else if (!shown.length && !q) list.append(el('div', 'lb-empty', 'No tags yet.'));
      list.hidden = !list.children.length;

      create.replaceChildren();
      create.hidden = !q || !!exact();
      if (!create.hidden) {
        if (!colorPicked) newColor = nextTagColor();
        const b = el('button', 'lb-create-btn');
        b.type = 'button';
        b.append(el('span', 'lb-dot lb-c-' + newColor), el('span', 'lb-tag-name'));
        b.lastChild.append('Create ', el('b', '', query()));
        const kbd = el('span', 'lb-enter', '↵');
        b.append(kbd);
        b.onclick = doCreate;
        create.append(b, swatches(newColor, (c) => { newColor = c; colorPicked = true; m.refresh(); input.focus(); }));
      }
      lbPlace();
    };

    input.oninput = () => { editingId = confirmDel = null; m.refresh(); };
    input.onkeydown = (e) => {
      if (e.key === 'Enter') { e.preventDefault(); doCreate(); }
    };
    m.refresh();
    requestAnimationFrame(() => input.focus({ preventScroll: true }));
  });
}

// ---------- on the board ----------

function renderChips(node, it) {
  const byId = new Map(boardTags().map((t) => [t.id, t]));
  const tags = tagsOf(it).map((t) => byId.get(t)).filter(Boolean);
  // An invisible frame the size of the image (or the whole text item) holds the chips.
  let frame = node.querySelector(':scope > .lb-chips-frame');
  if (!tags.length) { frame?.remove(); return; }
  if (!frame) {
    frame = el('div', 'lb-chips-frame');
    frame.append(el('div', 'lb-chips'));
    node.insertBefore(frame, node.querySelector(':scope > .tools'));
  }
  if (it.kind === 'image') frame.style.aspectRatio = it.iw && it.ih ? `${it.iw} / ${it.ih}` : '1';
  const box = frame.firstChild;
  const key = tags.map((t) => t.id + ':' + t.color + ':' + t.name).join('|');
  if (box.dataset.key === key) return;
  box.dataset.key = key;
  box.replaceChildren(...tags.map((t) => el('span', 'lb-chip lb-c-' + t.color, t.name)));
}

hooks.itemTools.push((inner, item, node) => {
  const prio = toolBtn(prioIcon(prioOf(item)), 'Priority', () => priorityMenu(prio, item.id));
  prio.classList.add('lb-prio-btn');
  hoverMenu(prio, () => priorityMenu(prio, item.id));
  const tag = toolBtn(icon('tag', 17), 'Tags', () => tagMenu(tag, item.id));
  tag.classList.add('lb-tag-btn');
  hoverMenu(tag, () => tagMenu(tag, item.id));
  inner.append(prio, tag);
});

hooks.itemRender.push((node, it) => {
  const p = prioOf(it);
  node.classList.toggle('lb-prioritized', p === 'prioritized');
  node.classList.toggle('lb-disabled', p === 'disabled');
  let badge = node.querySelector(':scope > .lb-badge');
  if (p === 'prioritized' && !badge) {
    badge = el('div', 'lb-badge');
    badge.title = 'Prioritized';
    badge.innerHTML = filledIcon('star', 12);
    node.append(badge);
  } else if (p !== 'prioritized') badge?.remove();

  const btn = node.querySelector('.lb-prio-btn');
  if (btn && btn.dataset.p !== p) {
    btn.dataset.p = p;
    btn.innerHTML = prioIcon(p);
    btn.title = 'Priority: ' + PRIORITIES.find((x) => x.id === p).name;
  }
  const tb = node.querySelector('.lb-tag-btn');
  if (tb) tb.classList.toggle('has', tagsOf(it).length > 0);

  renderChips(node, it);
  if (lbMenu && lbMenu.itemId === it.id) lbSoftRefresh();
});

hooks.boardShown.push(() => {
  if (lbMenu && lbMenu.itemId != null && !items.has(lbMenu.itemId)) lbClose();
  refreshAllChips();
  lbSoftRefresh();
});
