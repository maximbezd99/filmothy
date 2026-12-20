// Zones: rectangles on a page that give their tag to everything in them. The
// server works out which items those are (`zone_tags`); here they're drawn,
// made (Zone in the dock, then drag), moved, resized, named and removed.
// Uses the tags and the popover from labels.js.

ICONS.zone = '<path d="M4 8V5.5A1.5 1.5 0 0 1 5.5 4H8M16 4h2.5A1.5 1.5 0 0 1 20 5.5V8M20 16v2.5a1.5 1.5 0 0 1-1.5 1.5H16M8 20H5.5A1.5 1.5 0 0 1 4 18.5V16"/><path d="M9 12h6M12 9v6"/>';

const zoneLayer = $('#zones');
const zoneNodes = new Map();   // zone id -> element
let selectedZone = null;       // zone id
let zoneDrag = null;           // { zone, ... } while one is moved or resized
let draftZone = null;          // a new one that has no name yet
let zoneCarries = false;       // moving a zone moves what's in it (Shift: the other way round)
const zoneSaving = new Map();  // ids of zones and items being saved -> how many saves

const boardZones = () => board?.zones || [];
const pageZones = () => boardZones().filter((z) => z.page === currentPage);
const zoneTag = (z) => boardTags().find((t) => t.id === z.tag);

// ---------- what's in a zone ----------

// An item's height the way the server guesses it (Item::rough_height), so both
// agree on what's in a zone.
const roughHeight = (it) => (it.kind === 'text'
  ? linesOf(it.text || '', it.font || 28, it.w) * (it.font || 28) * 1.2 + 4
  : pictureHeight(it));

function itemsIn(z) {
  const out = [];
  for (const it of items.values()) {
    const x = it.x + it.w / 2, y = it.y + roughHeight(it) / 2;
    if (x >= z.x && x <= z.x + z.w && y >= z.y && y <= z.y + z.h) out.push(it.id);
  }
  return out;
}

// Outline what a zone catches, while it's being drawn, moved or resized.
function showCaught(z, color) {
  const ids = z ? new Set(itemsIn(z)) : new Set();
  if (!z) for (const node of spare.values()) node.classList.remove('in-zone');
  for (const [id, node] of nodes) {
    node.classList.toggle('in-zone', ids.has(id));
    if (ids.has(id) && color) node.style.setProperty('--zone-c', color);
  }
  return ids.size;
}

// ---------- drawing them ----------

function placeZone(node, z) {
  node._box = { x: z.x, y: z.y, w: z.w, h: z.h };
  Object.assign(node.style, { left: z.x + 'px', top: z.y + 'px', width: z.w + 'px', height: z.h + 'px' });
  queueGrid();
}

function renderZones() {
  const shown = pageZones().concat(draftZone?.page === currentPage ? [draftZone] : []);
  const keep = new Set(shown.map((z) => z.id));
  for (const [id, n] of zoneNodes) if (!keep.has(id)) { n.remove(); zoneNodes.delete(id); }
  if (selectedZone && !keep.has(selectedZone)) selectedZone = null;
  // Larger ones first, so that the name of one inside another is on top.
  shown.sort((a, b) => b.w * b.h - a.w * a.h);
  let before = null;
  for (const z of shown) {
    let n = zoneNodes.get(z.id);
    if (!n) { n = zoneNode(z.id); zoneNodes.set(z.id, n); }
    if ((before ? before.nextSibling : zoneLayer.firstChild) !== n) zoneLayer.insertBefore(n, before ? before.nextSibling : zoneLayer.firstChild);
    before = n;
    const t = zoneTag(z);
    n.className = 'zone lb-c-' + (t?.color || 'blue') + (t?.skip ? ' skip' : '') + (z.id === selectedZone ? ' selected' : '') + (zoneDrag?.zone.id === z.id ? ' dragging' : '');
    const look = n.className + matchMedia('(prefers-color-scheme: dark)').matches;
    if (n._look !== look) { n._look = look; n._color = getComputedStyle(n).getPropertyValue('--c').trim(); }
    if (zoneDrag?.zone.id !== z.id) placeZone(n, z);
    const label = n.querySelector('.zone-label');
    const key = [t?.name, t?.skip, z === draftZone].join('|');
    if (label.dataset.key !== key) {
      label.dataset.key = key;
      label.innerHTML = t?.skip ? icon('eyeOff', 14) : '';
      label.append(el('span', '', t?.name || 'New zone'));
      label.title = (t?.skip ? 'Assistants skip it. ' : '') + 'Click for options, drag to move';
    }
  }
  boundsChanged();
  queueGrid();
}

// The frames, on the canvas behind the items: only the part that's on screen.
function drawZones(g, w, h) {
  const pad = 20, dash = [5, 4], step = dash[0] + dash[1];
  g.lineWidth = 1.5;
  for (const n of zoneLayer.children) {
    const b = n._box;
    if (!b) continue;
    const x0 = b.x * view.s + view.x + .75, y0 = b.y * view.s + view.y + .75;
    const x1 = x0 + b.w * view.s - 1.5, y1 = y0 + b.h * view.s - 1.5;
    if (x1 < -pad || y1 < -pad || x0 > w + pad || y0 > h + pad) continue;
    g.fillStyle = g.strokeStyle = n._color || '#888';
    const line = n.classList.contains('selected') ? 1 : .55;
    if (n.classList.contains('skip')) {
      // Dashed: each side by itself, cut off by whole dashes so that they stay put while it moves.
      const cut = (a) => (a < -pad ? a + Math.floor((-pad - a) / step) * step : a);
      const xa = cut(x0), ya = cut(y0), xb = Math.min(x1, w + pad), yb = Math.min(y1, h + pad);
      g.globalAlpha = line;
      g.setLineDash(dash);
      g.beginPath();
      for (const y of [y0, y1]) { g.moveTo(xa, y); g.lineTo(xb, y); }
      for (const x of [x0, x1]) { g.moveTo(x, ya); g.lineTo(x, yb); }
      g.stroke();
      g.setLineDash([]);
    } else {
      // Plain rectangles and four small corners: far quicker than one rounded shape of this size.
      const xa = Math.max(x0, -pad), ya = Math.max(y0, -pad), xb = Math.min(x1, w + pad), yb = Math.min(y1, h + pad);
      g.globalAlpha = .05;
      g.fillRect(xa, ya, xb - xa, yb - ya);
      g.globalAlpha = line;
      const c = Math.max(0, Math.min(6, (x1 - x0) / 2, (y1 - y0) / 2)), t = g.lineWidth / 2;
      const ha = Math.max(x0 + c, -pad), hb = Math.min(x1 - c, w + pad), va = Math.max(y0 + c, -pad), vb = Math.min(y1 - c, h + pad);
      for (const y of [y0, y1]) if (y > -pad && y < h + pad && hb > ha) g.fillRect(ha, y - t, hb - ha, 2 * t);
      for (const x of [x0, x1]) if (x > -pad && x < w + pad && vb > va) g.fillRect(x - t, va, 2 * t, vb - va);
      for (const [x, y, a] of [[x0 + c, y0 + c, 2], [x1 - c, y0 + c, 3], [x1 - c, y1 - c, 0], [x0 + c, y1 - c, 1]]) {
        if (x < -pad || y < -pad || x > w + pad || y > h + pad) continue;
        g.beginPath();
        g.arc(x, y, c, a * Math.PI / 2, (a + 1) * Math.PI / 2);
        g.stroke();
      }
    }
  }
  g.globalAlpha = 1;
}
hooks.behind.push(drawZones);
matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => renderZones());

// The zones count as content: one that has nothing in it yet can be gone to.
const zoneBoxes = () => pageZones().map((z) => ({ x0: z.x, y0: z.y, x1: z.x + z.w, y1: z.y + z.h }));

function zoneNode(id) {
  const n = el('div', 'zone');
  n.dataset.zone = id;
  const label = el('button', 'zone-label');
  label.type = 'button';
  label.onpointerdown = (e) => startZoneDrag(e, id, 'move');
  label.onkeydown = (e) => { if (e.key === 'Enter') { e.preventDefault(); selectZone(id); zoneMenu(id); } };
  n.append(label);
  for (const edge of ['n', 's', 'w', 'e', 'nw', 'ne', 'sw', 'se']) {
    const g = el('div', 'zone-grip' + (edge.length > 1 ? ' knob' : ''));
    g.dataset.e = edge;
    g.onpointerdown = (e) => startZoneDrag(e, id, edge);
    n.append(g);
  }
  return n;
}

function selectZone(id) {
  if (id) select(null);
  selectedZone = id;
  renderZones();
}

// ---------- moving and resizing ----------

const zoneById = (id) => (draftZone?.id === id ? draftZone : boardZones().find((z) => z.id === id));

function startZoneDrag(e, id, how) {
  if (locked || spaceHeld || e.button !== 0 || zoneDrag) return;   // (the board pans)
  if (how !== 'move' && selectedZone !== id) {
    // Not selected yet: a click on its edge does that, and dragging there pans as anywhere.
    document.addEventListener('pointerup', (u) => {
      if (Math.hypot(u.clientX - e.clientX, u.clientY - e.clientY) < 4 && zoneNodes.has(id)) { selectZone(id); zoneMenu(id); }
    }, { once: true });
    return;
  }
  e.stopPropagation();
  e.preventDefault();
  if (editing) editing.blur();
  const z = zoneById(id);
  if (!z) return;
  const wasSelected = selectedZone === id;
  selectZone(id);
  const grip = e.currentTarget;
  const from = { x: z.x, y: z.y, w: z.w, h: z.h };
  const carried = how === 'move' && z !== draftZone && zoneCarries !== e.shiftKey
    ? itemsIn(z).map((i) => ({ it: items.get(i), x: items.get(i).x, y: items.get(i).y })) : [];
  const d = zoneDrag = { zone: z, ids: carried.map((c) => c.it.id), moved: false };
  grip.setPointerCapture(e.pointerId);
  let last = e, queued = false;

  const follow = () => {
    queued = false;
    if (zoneDrag !== d) return;
    const dx = Math.round((last.clientX - e.clientX) / view.s), dy = Math.round((last.clientY - e.clientY) / view.s);
    if (how === 'move') Object.assign(z, { x: from.x + dx, y: from.y + dy });
    else {
      const min = 40;
      if (how.includes('e')) z.w = Math.max(min, from.w + dx);
      if (how.includes('s')) z.h = Math.max(min, from.h + dy);
      if (how.includes('w')) { z.w = Math.max(min, from.w - dx); z.x = from.x + from.w - z.w; }
      if (how.includes('n')) { z.h = Math.max(min, from.h - dy); z.y = from.y + from.h - z.h; }
    }
    const n = zoneNodes.get(id);
    if (n) placeZone(n, z);
    for (const c of carried) {
      c.it.x = c.x + dx;
      c.it.y = c.y + dy;
      const node = nodes.get(c.it.id);
      if (node) { node.style.left = c.it.x + 'px'; node.style.top = c.it.y + 'px'; }
    }
    if (!carried.length) showCaught(z, getComputedStyle(n || grip).getPropertyValue('--c'));
  };
  const onMove = (m) => {
    last = m;
    if (!d.moved && Math.hypot(m.clientX - e.clientX, m.clientY - e.clientY) < 4) return;
    if (!d.moved) { d.moved = true; lbClose(); zoneNodes.get(id)?.classList.add('dragging'); }
    if (!queued) { queued = true; requestAnimationFrame(follow); }
  };
  const onEnd = (u) => {
    if (d.moved && u.type === 'pointerup') { last = u; follow(); }
    grip.removeEventListener('pointermove', onMove);
    for (const t of ['pointerup', 'pointercancel']) grip.removeEventListener(t, onEnd);
    const to = { x: z.x, y: z.y, w: z.w, h: z.h };
    const cancelled = u.type === 'pointercancel';
    if (cancelled) {
      Object.assign(z, from);
      for (const c of carried) Object.assign(c.it, { x: c.x, y: c.y });
    }
    const keys = Object.keys(to).filter((k) => to[k] !== from[k]);
    zoneDrag = null;
    showCaught(null);
    for (const c of carried) { place(c.it); if (nodes.has(c.it.id)) paint(nodes.get(c.it.id), c.it); }
    if (carried.length) draw(true);
    renderZones();
    if (cancelled) return;
    if (!d.moved) {
      if (how === 'move' && z !== draftZone) {
        if (wasSelected && lbMenu?.zone === id) lbClose(); else zoneMenu(id);
      }
      return;
    }
    if (!keys.length) return;
    const only = (o) => Object.fromEntries(keys.map((k) => [k, o[k]]));
    const along = carried.length ? { items: d.ids } : {};
    saveZone(id, { ...only(to), ...along }).catch((err) => toast('Couldn’t save that change: ' + err.message));
    undoLog.record({
      label: how === 'move' ? 'Move zone' : 'Resize zone',
      undo: () => saveZone(id, { ...only(from), ...along }),
      redo: () => saveZone(id, { ...only(to), ...along }),
    });
  };
  grip.addEventListener('pointermove', onMove);
  for (const t of ['pointerup', 'pointercancel']) grip.addEventListener(t, onEnd);
}

// ---------- saving ----------

// Run a save; updates from outside leave what it's about alone meanwhile.
async function zoneSave(ids, fn) {
  const at = board;
  for (const id of ids) zoneSaving.set(id, (zoneSaving.get(id) || 0) + 1);
  try { return await fn(); }
  finally {
    for (const id of ids) {
      const n = zoneSaving.get(id) - 1;
      if (n > 0) zoneSaving.set(id, n); else zoneSaving.delete(id);
    }
    if (board && board === at) await catchUp().catch(() => {});   // (which items have which tags now)
  }
}

const saveZone = (id, patch) => zoneSave([id, ...(patch.items || [])], () => api('PATCH', '/api/zones/' + encodeURIComponent(id), patch));
const postZone = (z) => zoneSave([], () => api('POST', '/api/zones', z));
const dropZone = (id) => zoneSave([], () => api('DELETE', '/api/zones/' + encodeURIComponent(id)));

// Dragged or just changed here: newer than what comes from the server.
function keepBusyZones(zones) {
  const mine = new Map(boardZones().map((z) => [z.id, z]));
  return (zones || []).map((z) => ((zoneDrag?.zone.id === z.id || zoneSaving.has(z.id)) && mine.get(z.id)) || z);
}
hooks.busy.push(() => [...zoneSaving.keys(), ...(zoneDrag?.ids || [])]);

async function deleteZone(id) {
  const z = boardZones().find((x) => x.id === id);
  if (!z) return;
  lbClose();
  try {
    await dropZone(id);
    undoLog.record({ label: 'Remove zone', undo: () => postZone(z), redo: () => dropZone(id) });
  } catch (err) { toast(err.message); }
}

// ---------- making one ----------

let sheet = null;
function drawZone(on) {
  sheet?.remove();
  sheet = null;
  $('#add-zone').classList.toggle('on', on);
  if (!on) return;
  select(null);
  selectZone(null);
  lbClose();
  toast('Drag a rectangle around what belongs together', 2600);
  sheet = el('div');
  sheet.id = 'zone-sheet';
  viewport.append(sheet);
  sheet.ondblclick = (e) => e.stopPropagation();
  sheet.onpointerdown = (e) => {
    e.stopPropagation();
    if (e.button !== 0 || draftZone) return;
    e.preventDefault();
    sheet.setPointerCapture(e.pointerId);
    const a = toWorld(e.clientX, e.clientY);
    const color = nextTagColor();
    const z = draftZone = { id: 'new', page: currentPage, tag: null, x: a.x, y: a.y, w: 0, h: 0 };
    renderZones();
    sheet.onpointermove = (m) => {
      const b = toWorld(m.clientX, m.clientY);
      Object.assign(z, {
        x: Math.round(Math.min(a.x, b.x)), y: Math.round(Math.min(a.y, b.y)),
        w: Math.round(Math.abs(a.x - b.x)), h: Math.round(Math.abs(a.y - b.y)),
      });
      const n = zoneNodes.get('new');
      n.className = 'zone selected lb-c-' + color;
      placeZone(n, z);
      showCaught(z, getComputedStyle(n).getPropertyValue('--c'));
    };
    sheet.onpointerup = sheet.onpointercancel = (u) => {
      drawZone(false);
      showCaught(null);
      if (u.type === 'pointercancel' || Math.min(z.w, z.h) * view.s < 24) { draftZone = null; renderZones(); return; }
      zoneNodes.get('new').classList.remove('selected');
      nameZone(z, color);
    };
  };
}

// Choose the tag of a new zone: type a name, or pick one there is.
function nameZone(z, color) {
  const label = zoneNodes.get('new').querySelector('.zone-label');
  lbOpen(label, null, 'lb-tags zone-new', (root, m) => {
    m.zone = 'new';
    const count = itemsIn(z).length;
    const field = el('div', 'lb-field');
    field.innerHTML = icon('zone', 16);
    const input = el('input');
    input.placeholder = 'Name this zone';
    input.autocomplete = 'off';
    input.spellcheck = false;
    input.maxLength = 40;
    field.append(input, el('small', 'lb-from', count === 1 ? '1 item' : count + ' items'));
    const list = el('div', 'lb-list');
    const create = el('div', 'lb-create');
    root.append(field, list, create);
    let done = false;

    async function make(name, tag) {
      if (done) return;
      done = true;
      lbClose();
      try {
        const t = tag || await createTag(name, color);
        const at = { tag: t.id, page: z.page, x: z.x, y: z.y, w: z.w, h: z.h };
        const made = await postZone(at);
        undoLog.record({ label: 'Add zone', undo: () => dropZone(made.id), redo: () => postZone({ ...at, id: made.id }) });
        draftZone = null;
        selectZone(made.id);
      } catch (err) {
        toast(err.message);
        draftZone = null;
        renderZones();
      }
    }
    const typed = () => {
      const name = input.value.trim();
      if (name) make(name, boardTags().find((t) => t.name.toLowerCase() === name.toLowerCase()));
      return !!name;
    };
    m.refresh = () => {
      const q = input.value.trim();
      const tags = boardTags().filter((t) => t.name.toLowerCase().includes(q.toLowerCase()));
      list.replaceChildren(...tags.map((t) => {
        const row = el('div', 'lb-row');
        const b = el('button', 'lb-toggle');
        b.type = 'button';
        b.append(el('span', 'lb-dot lb-c-' + t.color), el('span', 'lb-tag-name', t.name));
        b.onclick = () => make(t.name, t);
        row.append(b);
        return row;
      }));
      list.hidden = !tags.length;
      create.replaceChildren();
      create.hidden = !q || boardTags().some((t) => t.name.toLowerCase() === q.toLowerCase());
      if (!create.hidden) {
        const b = el('button', 'lb-create-btn');
        b.type = 'button';
        b.append(el('span', 'lb-dot lb-c-' + color), el('span', 'lb-tag-name'), el('span', 'lb-enter', '↵'));
        b.children[1].append('Create ', el('b', '', q));
        b.onclick = typed;
        create.append(b);
      }
      lbPlace();
    };
    input.oninput = m.refresh;
    input.onkeydown = (e) => {
      if (e.key === 'Enter') { e.preventDefault(); typed(); }
    };
    // Closed some other way than with Escape: keep it if it has a name by now.
    m.onClose = () => { if (!done && (m.cancelled || !typed())) { done = true; draftZone = null; renderZones(); } };
    m.refresh();
    requestAnimationFrame(() => input.focus({ preventScroll: true }));
  });
}

// ---------- its menu ----------

function switchRow(text, hint, on, set) {
  const b = el('button', 'lb-switch');
  b.type = 'button';
  b.setAttribute('role', 'switch');
  b.setAttribute('aria-checked', String(on));
  const s = el('span', '', text);
  if (hint) s.append(el('small', '', hint));
  b.append(s, el('i'));
  b.onclick = () => set(!on);
  return b;
}

// For the tag's settings, here and in the tag menu.
const skipSwitch = (t, after) => switchRow('Assistants skip it', 'Left out unless they ask for it', !!t.skip, async (skip) => {
  try { await updateTag(t.id, { skip }); } catch (err) { toast(err.message); }
  after();
});

function zoneMenu(id) {
  const label = zoneNodes.get(id)?.querySelector('.zone-label');
  if (!label) return;
  lbClose();
  lbOpen(label, null, 'zone-menu', (root, m) => {
    m.zone = id;
    const refresh = () => { if (lbMenu === m) m.refresh(); };
    m.refresh = () => {
      const z = boardZones().find((x) => x.id === id), t = z && zoneTag(z);
      if (!t || !zoneNodes.has(id)) return lbClose();
      const body = el('div', 'zone-body');
      const name = el('input', 'lb-name');
      name.value = t.name;
      name.maxLength = 40;
      name.spellcheck = false;
      name.title = 'The tag this zone gives';
      const commit = async () => {
        const v = name.value.trim();
        if (!v || v === t.name) { name.value = t.name; return; }
        // Another tag's name: give that one from now on.
        const other = boardTags().find((x) => x.id !== t.id && x.name.toLowerCase() === v.toLowerCase());
        try {
          if (other) {
            await saveZone(id, { tag: other.id });
            undoLog.record({ label: 'Change zone', undo: () => saveZone(id, { tag: t.id }), redo: () => saveZone(id, { tag: other.id }) });
          } else await updateTag(t.id, { name: v });
        } catch (err) { toast(err.message); }
        refresh();
      };
      name.onkeydown = (e) => { if (e.key === 'Enter') { e.preventDefault(); name.blur(); } };
      name.onblur = commit;
      const n = itemsIn(z).length;
      const del = el('button', 'lb-del');
      del.type = 'button';
      del.innerHTML = icon('trash', 15) + '<span>Delete zone</span><small>items stay</small>';
      del.onclick = () => deleteZone(id);
      body.append(
        name,
        swatches(t.color, async (c) => { try { await updateTag(t.id, { color: c }); } catch (err) { toast(err.message); } refresh(); }),
        skipSwitch(t, refresh),
        switchRow('Move items with it', coarse ? '' : isMac ? 'Or hold ⇧ while dragging' : 'Or hold Shift while dragging', zoneCarries, (v) => { zoneCarries = v; refresh(); }),
        el('div', 'zone-about', n === 1 ? '1 item in this zone' : `${n} items in this zone`),
        del,
      );
      root.replaceChildren(body);
      lbPlace();
    };
    m.refresh();
  });
}

// ---------- wiring ----------

$('#add-zone').insertAdjacentHTML('afterbegin', icon('zone', 18));
$('#add-zone').onclick = () => drawZone(!sheet);

// Pressing anywhere but on the zone or its menu lets go of it.
document.addEventListener('pointerdown', (e) => {
  if (!selectedZone || e.target.closest?.('.zone, .lb-pop, .float')) return;
  selectZone(null);
}, true);
document.addEventListener('keydown', (e) => {
  if (!board || editing || isTyping(e) || !$('#modal-root').hidden) return;
  if (e.key === 'Escape' && sheet) { e.preventDefault(); draftZone = null; drawZone(false); showCaught(null); renderZones(); }
  else if (e.key === 'Escape' && selectedZone) selectZone(null);
  else if ((e.key === 'Delete' || e.key === 'Backspace') && selectedZone && !selectedId && !locked) { e.preventDefault(); deleteZone(selectedZone); }
});

hooks.boardShown.push(renderZones);
hooks.pageShown.push(() => { drawZone(false); draftZone = null; selectedZone = null; renderZones(); });
hooks.locked.push((v) => { if (v) { drawZone(false); selectZone(null); } });
