'use strict';

// ---------- settings ----------

const ZOOM_DEFAULT = 1;     // boards open at 100%
const ZOOM_MIN = 0.25;
const ZOOM_MAX = 3;
const POLL_MS = 1000;       // how often to check for changes (folder, API, MCP)
const GRID = 24;            // dot spacing at 100%
const PAN_MARGIN = 2000;    // max empty canvas space (at 100% zoom: px) between the content and the window edge

// ---------- helpers ----------

const $ = (sel) => document.querySelector(sel);
const isMac = /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent);
const MOD = isMac ? '⌘' : 'Ctrl';
const clamp = (v, lo, hi) => Math.min(hi, Math.max(lo, v));

const ICONS = {
  arrowLeft: '<path d="M19 12H5M11 18l-6-6 6-6"/>',
  type: '<path d="M5 7V5.5h14V7M12 5.5v13M9 18.5h6"/>',
  image: '<rect x="3.5" y="3.5" width="17" height="17" rx="3"/><circle cx="9" cy="9" r="1.6"/><path d="m20.5 15-4.5-4.5L5 20.5"/>',
  link: '<path d="M10 13.5a4.5 4.5 0 0 0 6.8.5l2.7-2.7a4.5 4.5 0 0 0-6.4-6.4l-1.5 1.5"/><path d="M14 10.5a4.5 4.5 0 0 0-6.8-.5l-2.7 2.7a4.5 4.5 0 0 0 6.4 6.4l1.5-1.5"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  minus: '<path d="M5 12h14"/>',
  trash: '<path d="M4 7h16M9.5 7V4.5h5V7M6.5 7l1 13h9l1-13"/>',
  pencil: '<path d="M15.5 4.5a2.1 2.1 0 0 1 3 3L8 18l-4 1 1-4Z"/>',
  caption: '<path d="M4 7h16M4 12h16M4 17h9"/>',
  external: '<path d="M14 4h6v6M20 4l-9 9M18 14v4.5a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 4 18.5v-11A1.5 1.5 0 0 1 5.5 6H10"/>',
  folder: '<path d="M3.5 7.5A2 2 0 0 1 5.5 5.5h3.6l2 2h7.4a2 2 0 0 1 2 2v7.5a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2Z"/>',
  folderPlus: '<path d="M3.5 7.5A2 2 0 0 1 5.5 5.5h3.6l2 2h7.4a2 2 0 0 1 2 2v7.5a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2Z"/><path d="M12 10.5v5M9.5 13h5"/>',
  x: '<path d="M17 7 7 17M7 7l10 10"/>',
  info: '<circle cx="12" cy="12" r="8.5"/><path d="M12 11v5M12 8h.01"/>',
  copy: '<rect x="8.5" y="8.5" width="11" height="11" rx="2"/><path d="M15.5 8.5V6a1.5 1.5 0 0 0-1.5-1.5H6A1.5 1.5 0 0 0 4.5 6v8A1.5 1.5 0 0 0 6 15.5h2.5"/>',
  check: '<path d="m5 12.5 4.5 4.5L19 7.5"/>',
};

function icon(name, size = 18) {
  return `<svg class="ic" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" ` +
    `stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${ICONS[name]}</svg>`;
}
for (const e of document.querySelectorAll('[data-icon]')) {
  e.insertAdjacentHTML('afterbegin', icon(e.dataset.icon, e.dataset.size || 18));
}

function el(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
}

let pending = 0;             // our own changes still on their way to the server

async function api(method, path, body) {
  const mutating = method !== 'GET' && path !== '/api/sync';
  if (mutating) pending++;
  try {
    return await request(method, path, body);
  } finally {
    if (mutating) pending--;
  }
}

async function request(method, path, body) {
  const opts = { method, headers: {} };
  if (body instanceof Blob) {
    opts.body = body;
    opts.headers['Content-Type'] = body.type || 'application/octet-stream';
  } else if (body !== undefined) {
    opts.body = JSON.stringify(body);
    opts.headers['Content-Type'] = 'application/json';
  }
  const res = await fetch(path, opts);
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(data.error || `Something went wrong (${res.status})`);
  return data;
}

let toastTimer;
function toast(msg, ms = 3200) {
  const t = $('#toast');
  t.textContent = msg;
  t.classList.add('show');
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => t.classList.remove('show'), ms);
}

const fileUrl = (file) => '/files/' + file.split('/').map(encodeURIComponent).join('/');
const isTyping = (e) => !!e.target.closest?.('input, textarea, [contenteditable]');

let HOME = '';
let BOARDS_DIR = '';

function pretty(p) {
  if (HOME && (p === HOME || p.startsWith(HOME + '/') || p.startsWith(HOME + '\\'))) {
    return '~' + p.slice(HOME.length);
  }
  return p;
}

function timeAgo(sec) {
  const d = Date.now() / 1000 - sec;
  const plural = (n, w) => `${n} ${w}${n === 1 ? '' : 's'} ago`;
  if (d < 60) return 'just now';
  if (d < 3600) return plural(Math.floor(d / 60), 'minute');
  if (d < 86400) return plural(Math.floor(d / 3600), 'hour');
  const days = Math.floor(d / 86400);
  if (days === 1) return 'yesterday';
  if (days < 30) return `${days} days ago`;
  return new Date(sec * 1000).toLocaleDateString(undefined, { month: 'short', day: 'numeric', year: 'numeric' });
}

// ---------- home ----------

async function showHome() {
  board = null;
  $('#board').hidden = true;
  $('#home').hidden = false;
  document.title = 'Moodboard';
  try {
    const st = await api('GET', '/api/state');
    HOME = st.home || '';
    BOARDS_DIR = st.boards_dir || '';
    renderCards(st.recents);
  } catch (err) { toast(err.message); }
}

function renderCards(recents) {
  const wrap = $('#cards');
  wrap.replaceChildren();
  const any = recents.length > 0;
  $('#boards-section').hidden = !any;
  $('#home-empty').hidden = any;
  $('.home-actions').style.visibility = any ? '' : 'hidden';

  for (const r of recents) {
    const card = el('article', 'card' + (r.exists ? '' : ' missing'));
    card.title = pretty(r.path);

    const thumb = el('div', 'thumb n' + Math.min(r.previews.length, 4));
    for (const f of r.previews) {
      const img = el('img');
      img.loading = 'lazy';
      img.alt = '';
      img.src = `/preview?board=${encodeURIComponent(r.path)}&file=${encodeURIComponent(f)}`;
      thumb.append(img);
    }
    if (!r.previews.length) thumb.append(el('span', 'thumb-empty', r.exists ? 'Empty' : 'Not found'));

    const remove = el('button', 'card-remove');
    remove.innerHTML = icon('x', 15);
    remove.title = 'Remove from this list (the folder is kept)';
    remove.onclick = async (e) => {
      e.stopPropagation();
      await api('POST', '/api/recents/forget', { path: r.path }).catch(() => {});
      showHome();
    };

    const info = el('div', 'card-info');
    info.append(
      el('div', 'card-name', r.name || r.path),
      el('div', 'card-meta', r.exists
        ? `${r.count} ${r.count === 1 ? 'item' : 'items'} · ${timeAgo(r.opened)}`
        : 'The folder was moved or deleted'),
    );
    card.append(thumb, remove, info);
    card.onclick = () => r.exists ? openBoard(r.path) : toast('This board’s folder was moved or deleted');
    wrap.append(card);
  }
}

async function openBoard(path) {
  try {
    showBoard(await api('POST', '/api/open', { path }));
  } catch (err) { toast(err.message); }
}

$('#new-board-btn').onclick = () => newBoardModal();
$('#first-board-btn').onclick = () => newBoardModal();
$('#open-folder-btn').onclick = () => openFolderModal();
$('#first-open-btn').onclick = () => openFolderModal();

// ---------- modals ----------

function modal(build, cls = '', onDismiss) {
  const root = $('#modal-root');
  root.replaceChildren();
  root.hidden = false;
  const box = el('div', 'modal ' + cls);
  root.append(box);
  const dismiss = () => { close(); onDismiss?.(); };
  const onKey = (e) => { if (e.key === 'Escape') { e.stopPropagation(); dismiss(); } };
  const close = () => {
    root.hidden = true;
    root.replaceChildren();
    document.removeEventListener('keydown', onKey, true);
  };
  document.addEventListener('keydown', onKey, true);
  root.onpointerdown = (e) => { if (e.target === root) dismiss(); };
  build(box, close);
}

function button(label, cls, onclick, type = 'button') {
  const b = el('button', 'btn ' + cls, label);
  b.type = type;
  if (onclick) b.onclick = onclick;
  return b;
}

function newBoardModal(location = BOARDS_DIR, name = '') {
  modal((box, close) => {
    const form = el('form');
    const input = el('input', 'field');
    input.placeholder = 'Name your board';
    input.value = name;
    input.maxLength = 80;

    const loc = el('div', 'location');
    loc.append('Saved in', el('strong', '', pretty(location)));
    loc.append(button('Change', 'ghost', () => {
      const typed = input.value;
      close();
      folderModal({
        title: 'Choose where to save',
        sub: 'Your new board will be created as a folder inside the one you choose.',
        action: () => 'Save here',
        start: location,
        onChoose: (p) => newBoardModal(p, typed),
        onCancel: () => newBoardModal(location, typed),
      });
    }));

    const foot = el('div', 'modal-foot');
    foot.append(el('span', 'grow'), button('Cancel', 'ghost', close), button('Create board', 'dark', null, 'submit'));

    form.append(input, loc, foot);
    form.onsubmit = async (e) => {
      e.preventDefault();
      try {
        const b = await api('POST', '/api/create', { name: input.value.trim() || 'Untitled', parent: location });
        close();
        showBoard(b);
      } catch (err) { toast(err.message); }
    };
    box.append(el('h2', 'modal-title', 'New board'), el('p', 'modal-sub', 'Everything you add is kept in a folder on your computer.'), form);
    setTimeout(() => input.focus(), 30);
  });
}

// How to connect an AI assistant (MCP) or a script (REST API).
function connectModal() {
  const base = location.origin;
  modal((box, close) => {
    const row = (label, value) => {
      const r = el('div', 'connect-row');
      const field = el('div', 'copy-field');
      const copy = el('button', 'icon-btn');
      copy.type = 'button';
      copy.title = 'Copy';
      copy.innerHTML = icon('copy', 16);
      copy.onclick = async () => {
        try {
          await navigator.clipboard.writeText(value);
        } catch {
          const sel = getSelection();
          const range = document.createRange();
          range.selectNodeContents(field.querySelector('code'));
          sel.removeAllRanges();
          sel.addRange(range);
          document.execCommand('copy');
        }
        copy.innerHTML = icon('check', 16);
        setTimeout(() => { copy.innerHTML = icon('copy', 16); }, 1200);
      };
      field.append(el('code', '', value), copy);
      r.append(el('label', '', label), field);
      return r;
    };
    const foot = el('div', 'modal-foot');
    foot.append(el('span', 'grow'), button('Done', 'dark', close));
    box.append(
      el('h2', 'modal-title', 'Connect'),
      row('MCP server', `${base}/mcp`),
      row('Add to Claude Code', `claude mcp add --transport http moodboard ${base}/mcp`),
      row('Add to Codex', `codex mcp add moodboard --url ${base}/mcp`),
      row('REST API (OpenAPI spec)', `${base}/openapi.json`),
      foot,
    );
  }, 'wide');
}

for (const b of document.querySelectorAll('.info-btn')) b.onclick = connectModal;

function openFolderModal() {
  folderModal({
    title: 'Open a folder',
    sub: 'Choose a folder to use as a board. Images and notes you add are saved inside it.',
    action: (d) => d.board ? 'Open board' : 'Use this folder',
    start: HOME,
    onChoose: openBoard,
  });
}

function crumbsFor(path) {
  const win = /^[A-Za-z]:/.test(path);
  const sep = win ? '\\' : '/';
  const out = [];
  let acc;
  let parts;
  if (HOME && (path === HOME || path.startsWith(HOME + sep))) {
    out.push({ label: 'Home', path: HOME });
    acc = HOME;
    parts = path.slice(HOME.length).split(sep).filter(Boolean);
    for (const s of parts) { acc += sep + s; out.push({ label: s, path: acc }); }
    return out;
  }
  parts = path.split(sep).filter(Boolean);
  if (!win) out.push({ label: 'Computer', path: '/' });
  acc = '';
  parts.forEach((s, i) => {
    acc = win ? (i === 0 ? s + '\\' : acc.replace(/\\$/, '') + '\\' + s) : acc + '/' + s;
    out.push({ label: s, path: acc });
  });
  return out;
}

function folderModal({ title, sub, action, start, onChoose, onCancel }) {
  modal((box, close) => {
    const crumbs = el('nav', 'crumbs');
    const list = el('div', 'folder-list');
    const newRow = el('form', 'new-folder-row');
    newRow.hidden = true;
    const newInput = el('input', 'field');
    newInput.placeholder = 'Folder name';
    newRow.append(newInput, button('Create', 'dark sm', null, 'submit'), button('Cancel', 'ghost sm', () => { newRow.hidden = true; }));

    const primary = button('Open', 'dark', () => { close(); onChoose(cur.path); });
    const newBtn = button('', 'ghost', () => { newRow.hidden = false; newInput.value = ''; newInput.focus(); });
    newBtn.innerHTML = icon('folderPlus', 16) + 'New folder';
    const cancel = button('Cancel', 'ghost', () => { close(); onCancel?.(); });
    const foot = el('div', 'modal-foot');
    foot.append(newBtn, el('span', 'grow'), cancel, primary);

    let cur = null;
    async function go(path) {
      let d;
      try {
        d = await api('GET', '/api/browse?path=' + encodeURIComponent(path));
      } catch (err) {
        if (path !== HOME) return go(HOME);
        return toast(err.message);
      }
      cur = d;
      crumbs.replaceChildren();
      for (const c of crumbsFor(d.path)) {
        if (crumbs.children.length) crumbs.append('›');
        const b = el('button', '', c.label);
        b.type = 'button';
        b.onclick = () => go(c.path);
        crumbs.append(b);
      }
      list.replaceChildren();
      for (const dir of d.dirs) {
        const row = el('button', 'folder-row');
        row.type = 'button';
        row.innerHTML = icon('folder', 18);
        row.append(el('span', 'name', dir.name));
        if (dir.board) row.append(el('span', 'tag', 'Board'));
        row.onclick = () => go(dir.path);
        list.append(row);
      }
      if (!d.dirs.length) list.append(el('div', 'folder-empty', 'No folders inside'));
      list.scrollTop = 0;
      primary.textContent = action(d);
    }

    newRow.onsubmit = async (e) => {
      e.preventDefault();
      const name = newInput.value.trim();
      if (!name) return;
      try {
        const r = await api('POST', '/api/mkdir', { parent: cur.path, name });
        newRow.hidden = true;
        go(r.path);
      } catch (err) { toast(err.message); }
    };

    box.classList.add('wide');
    box.append(el('h2', 'modal-title', title), el('p', 'modal-sub', sub), crumbs, list, newRow, foot);
    go(start || HOME);
  }, '', onCancel);
}

// ---------- board state ----------

let board = null;            // { path, name, items }
const items = new Map();     // id -> item
const nodes = new Map();     // id -> element
const view = { x: 0, y: 0, s: ZOOM_DEFAULT };
let selectedId = null;
let editing = null;          // element being edited
let lastPointer = null;      // last pointer position, in board coordinates
let drag = null;
let spaceHeld = false;

const viewport = $('#viewport');
const world = $('#world');

function showBoard(b) {
  board = b;
  $('#home').hidden = true;
  $('#board').hidden = false;
  $('#board-name').textContent = b.name;
  $('#board-name').title = pretty(b.path);
  document.title = b.name;
  items.clear();
  nodes.clear();
  world.replaceChildren();
  boundsChanged();
  selectedId = null;
  lastPointer = null;
  showLinkInput(false);
  for (const it of b.items) upsert(it);
  updateEmpty();
  if (!restoreView()) requestAnimationFrame(() => centerContent(ZOOM_DEFAULT));
  else drawGrid();
}

function maxZ() {
  let z = 0;
  for (const it of items.values()) z = Math.max(z, it.z || 0);
  return z;
}

function updateEmpty() {
  $('#empty-hint').hidden = world.children.length > 0;
}

// ---------- rendering items ----------

function upsert(it) {
  boundsChanged();
  items.set(it.id, it);
  let node = nodes.get(it.id);
  if (!node) {
    node = buildNode(it);
    nodes.set(it.id, node);
    world.append(node);
  }
  node.style.left = it.x + 'px';
  node.style.top = it.y + 'px';
  node.style.width = it.w + 'px';
  node.style.zIndex = it.z || 0;
  if (it.kind === 'image') {
    const img = node.querySelector('img');
    // Reserve the right height before the image has loaded.
    img.style.aspectRatio = it.iw && it.ih ? `${it.iw} / ${it.ih}` : '';
    const src = fileUrl(it.file);
    if (img.getAttribute('src') !== src) img.src = src;
    const cap = node.querySelector('.caption');
    if (cap !== editing) cap.textContent = it.caption || '';
  } else {
    const t = node.querySelector('.text');
    if (t !== editing) t.textContent = it.text || '';
    t.style.fontSize = (it.font || 28) + 'px';
  }
  node.classList.toggle('selected', it.id === selectedId);
  return node;
}

function buildNode(it) {
  const node = el('div', 'item ' + it.kind);
  node.dataset.id = it.id;
  if (it.kind === 'image') {
    const img = el('img');
    img.alt = '';
    img.draggable = false;
    img.onload = () => { img.classList.add('loaded'); boundsChanged(); };
    img.onerror = () => img.classList.add('loaded');
    node.append(img, el('div', 'caption'));
  } else {
    node.append(el('div', 'text'));
  }

  const tools = el('div', 'tools');
  const inner = el('div', 'tools-inner');
  if (it.kind === 'text') {
    inner.append(
      toolBtn('<span class="aa sm">A</span>', 'Smaller text', () => setFont(it.id, 1 / 1.2)),
      toolBtn('<span class="aa lg">A</span>', 'Larger text', () => setFont(it.id, 1.2)),
      el('span', 'divider'),
      toolBtn(icon('pencil', 16), 'Edit text', () => startEdit(node.querySelector('.text'), it.id)),
    );
  } else {
    inner.append(toolBtn(icon('caption', 17), 'Caption', () => startEdit(node.querySelector('.caption'), it.id)));
    if (it.source) {
      inner.append(toolBtn(icon('external', 16), 'Open original', () => window.open(it.source, '_blank', 'noopener')));
    }
  }
  const del = toolBtn(icon('trash', 16), 'Remove', () => deleteItem(it.id));
  del.classList.add('del');
  inner.append(del);
  tools.append(inner);
  node.append(tools, el('div', 'handle'));
  return node;
}

function toolBtn(html, title, fn) {
  const b = el('button', 'icon-btn');
  b.innerHTML = html;
  b.title = title;
  b.onpointerdown = (e) => e.stopPropagation();
  b.ondblclick = (e) => e.stopPropagation();
  b.onclick = (e) => { e.stopPropagation(); fn(); };
  return b;
}

function select(id) {
  if (selectedId) nodes.get(selectedId)?.classList.remove('selected');
  selectedId = id;
  if (id) nodes.get(id)?.classList.add('selected');
}

function removeNode(id) {
  boundsChanged();
  nodes.get(id)?.remove();
  nodes.delete(id);
  items.delete(id);
  if (selectedId === id) selectedId = null;
  updateEmpty();
}

// ---------- view: pan & zoom ----------

const zoomLabel = $('#zoom-label');

// Content bounds are cached and recomputed only after items change.
let boundsCache;
const boundsChanged = () => { boundsCache = undefined; };

/// Keep the view from drifting too far from the content: at most PAN_MARGIN of
/// empty canvas between content and the window edge (so it scales with zoom).
/// Content smaller than the window stays fully in view instead.
function clampView(v) {
  if (boundsCache === undefined) boundsCache = contentBounds();
  const b = boundsCache;
  if (!b) return v;
  const m = PAN_MARGIN * v.s;                  // margin in canvas units, shown on screen
  const axis = (pos, b0, b1, size) => {
    const lo = size - m - b1 * v.s;            // far edge reaches the margin
    const hi = m - b0 * v.s;                   // near edge reaches the margin
    return clamp(pos, Math.min(lo, hi), Math.max(lo, hi));
  };
  return {
    s: v.s,
    x: axis(v.x, b.x0, b.x1, viewport.clientWidth),
    y: axis(v.y, b.y0, b.y1, viewport.clientHeight),
  };
}

function applyView() {
  Object.assign(view, clampView(view));
  world.style.transform = `translate(${view.x}px, ${view.y}px) scale(${view.s})`;
  world.style.setProperty('--inv', 1 / view.s);
  zoomLabel.textContent = Math.round(view.s * 100) + '%';
  $('#zoom-in').disabled = view.s >= ZOOM_MAX - 1e-6;
  $('#zoom-out').disabled = view.s <= ZOOM_MIN + 1e-6;
  queueGrid();
  saveViewSoon();
}

let saveViewTimer;
function saveViewSoon() {
  clearTimeout(saveViewTimer);
  saveViewTimer = setTimeout(() => {
    try { if (board) localStorage.setItem('view:' + board.path, JSON.stringify(view)); } catch {}
  }, 300);
}

function restoreView() {
  try {
    const v = JSON.parse(localStorage.getItem('view:' + board.path));
    if (v && isFinite(v.x) && isFinite(v.y) && v.s > 0) {
      Object.assign(view, { x: v.x, y: v.y, s: clamp(v.s, ZOOM_MIN, ZOOM_MAX) });
      applyView();
      return true;
    }
  } catch {}
  return false;
}

function zoomTarget(cx, cy, s) {
  s = clamp(s, ZOOM_MIN, ZOOM_MAX);
  const k = s / view.s;
  return { x: cx - (cx - view.x) * k, y: cy - (cy - view.y) * k, s };
}

function zoomAt(cx, cy, s) {
  Object.assign(view, zoomTarget(cx, cy, s));
  applyView();
}

let anim = 0;
function animateTo(target) {
  cancelAnimationFrame(anim);
  target = clampView(target);
  const from = { ...view };
  const t0 = performance.now();
  const step = (now) => {
    const p = Math.min(1, (now - t0) / 240);
    const e = 1 - Math.pow(1 - p, 3);
    view.s = from.s * Math.pow(target.s / from.s, e);
    view.x = from.x + (target.x - from.x) * e;
    view.y = from.y + (target.y - from.y) * e;
    applyView();
    if (p < 1) anim = requestAnimationFrame(step);
  };
  anim = requestAnimationFrame(step);
}

function zoomStep(dir) {
  const steps = [0.25, 0.33, 0.5, 0.67, 0.8, 1, 1.25, 1.5, 2, 2.5, 3];
  const cur = view.s;
  const next = dir > 0
    ? steps.find((s) => s > cur + 0.01) ?? ZOOM_MAX
    : [...steps].reverse().find((s) => s < cur - 0.01) ?? ZOOM_MIN;
  animateTo(zoomTarget(viewport.clientWidth / 2, viewport.clientHeight / 2, next));
}

function toWorld(clientX, clientY) {
  const r = viewport.getBoundingClientRect();
  return { x: (clientX - r.left - view.x) / view.s, y: (clientY - r.top - view.y) / view.s };
}

function viewCenter() {
  return toWorld(viewport.clientWidth / 2, viewport.clientHeight / 2);
}

function contentBounds() {
  let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
  for (const n of nodes.values()) {
    // An image that hasn't loaded yet has no height; assume it's roughly square.
    const img = n.querySelector('img');
    const h = img && !img.complete ? Math.max(n.offsetHeight, n.offsetWidth) : n.offsetHeight;
    x0 = Math.min(x0, n.offsetLeft);
    y0 = Math.min(y0, n.offsetTop);
    x1 = Math.max(x1, n.offsetLeft + n.offsetWidth);
    y1 = Math.max(y1, n.offsetTop + h);
  }
  return isFinite(x0) ? { x0, y0, x1, y1 } : null;
}

function viewFor(s, b) {
  const w = viewport.clientWidth, h = viewport.clientHeight;
  if (!b) return { x: w / 2, y: h / 2, s };
  return {
    s,
    x: w / 2 - ((b.x0 + b.x1) / 2) * s,
    y: h / 2 - ((b.y0 + b.y1) / 2) * s,
  };
}

/// Center the content at a given zoom (used when a board is first opened).
function centerContent(s) {
  Object.assign(view, viewFor(s, contentBounds()));
  applyView();
}

/// Zoom to show everything (never past 100%).
function fit() {
  const b = contentBounds();
  if (!b) return animateTo(viewFor(ZOOM_DEFAULT, null));
  const pad = 120;
  const s = clamp(Math.min(
    (viewport.clientWidth - pad * 2) / (b.x1 - b.x0 || 1),
    (viewport.clientHeight - pad * 2) / (b.y1 - b.y0 || 1),
    ZOOM_DEFAULT,
  ), ZOOM_MIN, ZOOM_MAX);
  animateTo(viewFor(s, b));
}

$('#zoom-in').onclick = () => zoomStep(1);
$('#zoom-out').onclick = () => zoomStep(-1);
zoomLabel.onclick = fit;

// Trackpad / wheel: scroll pans. Zoom with ⌘ or Space held, or by pinching.
viewport.addEventListener('wheel', (e) => {
  e.preventDefault();
  if (drag) return;
  const unit = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? viewport.clientHeight : 1;
  const dx = e.deltaX * unit, dy = e.deltaY * unit;
  if (e.metaKey || e.ctrlKey || spaceHeld) {
    cancelAnimationFrame(anim);
    const r = viewport.getBoundingClientRect();
    const pinch = e.ctrlKey && !e.metaKey && !spaceHeld;   // macOS reports pinch as ctrl+wheel
    const factor = clamp(Math.exp(-dy * (pinch ? 0.01 : 0.004)), 0.8, 1.25);
    zoomAt(e.clientX - r.left, e.clientY - r.top, view.s * factor);
  } else {
    cancelAnimationFrame(anim);
    view.x -= dx;
    view.y -= dy;
    applyView();
  }
}, { passive: false });

// Safari reports pinch as gesture events.
let gestureBase = 1;
viewport.addEventListener('gesturestart', (e) => { e.preventDefault(); gestureBase = view.s; });
viewport.addEventListener('gesturechange', (e) => {
  e.preventDefault();
  const r = viewport.getBoundingClientRect();
  zoomAt(e.clientX - r.left, e.clientY - r.top, gestureBase * e.scale);
});
document.addEventListener('gesturestart', (e) => e.preventDefault());

$('#nav-hint').textContent = `Scroll to move around · hold ${MOD} or Space and scroll to zoom`;

// ---------- dot grid ----------
// Drawn on a canvas at exact sub-pixel positions so it moves smoothly.
// When zooming out, every other dot fades out so the density stays even.

const grid = $('#grid');
const gctx = grid.getContext('2d');
let dotColor = '#d3cec4';
let gridQueued = false;

function readColors() {
  dotColor = getComputedStyle(document.documentElement).getPropertyValue('--dot').trim() || dotColor;
}
readColors();
matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => { readColors(); drawGrid(); });

function queueGrid() {
  if (gridQueued) return;
  gridQueued = true;
  requestAnimationFrame(() => { gridQueued = false; drawGrid(); });
}

function drawGrid() {
  const dpr = window.devicePixelRatio || 1;
  const w = viewport.clientWidth, h = viewport.clientHeight;
  if (!w || !h) return;
  if (grid.width !== Math.round(w * dpr) || grid.height !== Math.round(h * dpr)) {
    grid.width = Math.round(w * dpr);
    grid.height = Math.round(h * dpr);
  }
  gctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  gctx.clearRect(0, 0, w, h);

  let L = GRID * view.s;
  while (L < 16) L *= 2;
  while (L >= 32) L /= 2;
  const fineAlpha = (L - 16) / 16;   // 0..1: how visible the in-between dots are
  const r = 1.1;

  const i0 = Math.floor(-view.x / L) - 1, i1 = Math.ceil((w - view.x) / L) + 1;
  const j0 = Math.floor(-view.y / L) - 1, j1 = Math.ceil((h - view.y) / L) + 1;
  const strong = new Path2D(), faint = new Path2D();
  for (let i = i0; i <= i1; i++) {
    const x = view.x + i * L;
    for (let j = j0; j <= j1; j++) {
      const y = view.y + j * L;
      const p = (i % 2 === 0 && j % 2 === 0) ? strong : faint;
      p.moveTo(x + r, y);
      p.arc(x, y, r, 0, Math.PI * 2);
    }
  }
  gctx.fillStyle = dotColor;
  gctx.fill(strong);
  if (fineAlpha > 0.01) {
    gctx.globalAlpha = fineAlpha;
    gctx.fill(faint);
    gctx.globalAlpha = 1;
  }
}

new ResizeObserver(() => drawGrid()).observe(viewport);

// ---------- pointer: pan, move, resize ----------

viewport.addEventListener('pointerdown', (e) => {
  if (e.target.closest('[contenteditable]')) return;
  if (editing) editing.blur();
  const node = e.target.closest('.item');

  if (!node || e.button === 1 || spaceHeld) {
    if (e.button !== 0 && e.button !== 1) return;
    if (!spaceHeld) select(null);
    cancelAnimationFrame(anim);
    drag = { type: 'pan', sx: e.clientX, sy: e.clientY, ox: view.x, oy: view.y };
    viewport.classList.add('panning');
  } else {
    if (e.button !== 0) return;
    const it = items.get(node.dataset.id);
    if (!it) return;
    select(it.id);
    const top = maxZ();
    const raised = (it.z || 0) < top || [...items.values()].filter((i) => i.z === top).length > 1;
    if (raised) { it.z = top + 1; node.style.zIndex = it.z; }
    drag = {
      type: e.target.classList.contains('handle') ? 'resize' : 'move',
      id: it.id, sx: e.clientX, sy: e.clientY,
      ox: it.x, oy: it.y, ow: it.w, moved: false, raised,
    };
  }
  viewport.setPointerCapture(e.pointerId);
  e.preventDefault();
});

viewport.addEventListener('pointermove', (e) => {
  lastPointer = toWorld(e.clientX, e.clientY);
  if (!drag) return;
  const dx = e.clientX - drag.sx, dy = e.clientY - drag.sy;
  if (drag.type === 'pan') {
    view.x = drag.ox + dx;
    view.y = drag.oy + dy;
    applyView();
    return;
  }
  if (!drag.moved && Math.hypot(dx, dy) < 3) return;
  drag.moved = true;
  boundsChanged();
  const it = items.get(drag.id), node = nodes.get(drag.id);
  if (!it || !node) return;
  if (drag.type === 'move') {
    it.x = Math.round(drag.ox + dx / view.s);
    it.y = Math.round(drag.oy + dy / view.s);
    node.style.left = it.x + 'px';
    node.style.top = it.y + 'px';
  } else {
    it.w = Math.round(Math.max(60, drag.ow + dx / view.s));
    node.style.width = it.w + 'px';
  }
});

function endDrag() {
  if (!drag) return;
  const d = drag;
  drag = null;
  viewport.classList.remove('panning');
  if (d.type === 'pan') return;
  const it = items.get(d.id);
  if (!it) return;
  const patch = {};
  if (d.moved && d.type === 'move') Object.assign(patch, { x: it.x, y: it.y });
  if (d.moved && d.type === 'resize') patch.w = it.w;
  if (d.raised) patch.z = it.z;
  if (Object.keys(patch).length) save(it.id, patch);
}
viewport.addEventListener('pointerup', endDrag);
viewport.addEventListener('pointercancel', endDrag);

viewport.addEventListener('dblclick', (e) => {
  if (e.target.closest('[contenteditable], .tools')) return;
  const node = e.target.closest('.item');
  if (node) {
    const it = items.get(node.dataset.id);
    if (it) startEdit(node.querySelector(it.kind === 'text' ? '.text' : '.caption'), it.id);
  } else {
    const p = toWorld(e.clientX, e.clientY);
    newText({ x: p.x, y: p.y - 18 });
  }
});

async function save(id, patch) {
  try {
    const updated = await api('PATCH', '/api/items/' + encodeURIComponent(id), patch);
    if (items.has(id)) upsert(Object.assign(items.get(id), updated));
  } catch (err) { toast('Couldn’t save that change: ' + err.message); }
}

// ---------- editing text & captions ----------

function startEdit(target, id) {
  if (editing && editing !== target) editing.blur();
  editing = target;
  target.contentEditable = 'plaintext-only';
  if (target.contentEditable !== 'plaintext-only') target.contentEditable = 'true';
  target.focus();
  const range = document.createRange();
  range.selectNodeContents(target);
  const sel = getSelection();
  sel.removeAllRanges();
  sel.addRange(range);

  const isCaption = target.classList.contains('caption');
  const finish = () => {
    target.removeEventListener('blur', finish);
    target.removeEventListener('keydown', onKey);
    target.removeAttribute('contenteditable');
    editing = null;
    const value = target.innerText.replace(/\n$/, '');
    if (id === null) return commitNewText(target, value);
    const it = items.get(id);
    if (!it) return;
    if (isCaption) {
      target.textContent = value.trim();
      if (value.trim() !== (it.caption || '')) save(id, { caption: value });
    } else if (!value.trim()) {
      deleteItem(id);
    } else if (value !== it.text) {
      it.text = value;
      save(id, { text: value });
    }
  };
  const onKey = (e) => {
    e.stopPropagation();
    const done = e.key === 'Escape'
      || (e.key === 'Enter' && (e.metaKey || e.ctrlKey))
      || (e.key === 'Enter' && isCaption && !e.shiftKey);
    if (done) { e.preventDefault(); target.blur(); }
  };
  target.addEventListener('blur', finish);
  target.addEventListener('keydown', onKey);
}

// A text item that only exists in the page until something is typed.
function newText(at) {
  select(null);
  const node = el('div', 'item text');
  node.style.left = at.x + 'px';
  node.style.top = at.y + 'px';
  node.style.width = '320px';
  node.style.zIndex = maxZ() + 1;
  const t = el('div', 'text');
  t.style.fontSize = '28px';
  node.append(t);
  world.append(node);
  updateEmpty();
  startEdit(t, null);
}

async function commitNewText(target, value) {
  const node = target.closest('.item');
  const x = parseFloat(node.style.left), y = parseFloat(node.style.top);
  node.remove();
  updateEmpty();
  if (value.trim()) await createText(value, { x, y }, 320);
}

async function createText(text, at, w) {
  try {
    const it = await api('POST', '/api/texts', { text, x: Math.round(at.x), y: Math.round(at.y), w });
    upsert(it);
    select(it.id);
  } catch (err) { toast(err.message); }
  updateEmpty();
}

function setFont(id, factor) {
  const it = items.get(id);
  if (!it) return;
  it.font = Math.round(clamp((it.font || 28) * factor, 10, 240));
  upsert(it);
  save(id, { font: it.font });
}

async function deleteItem(id) {
  try {
    await api('DELETE', '/api/items/' + encodeURIComponent(id));
    removeNode(id);
  } catch (err) { toast(err.message); }
}

// ---------- adding images & links ----------

const dropPoint = () => lastPointer || viewCenter();

async function uploadFiles(files, at) {
  const images = [...files].filter((f) => f.type.startsWith('image/'));
  if (!images.length) return toast('Only images can be added this way');
  let i = 0;
  for (const f of images) {
    const x = Math.round(at.x - 150 + i * 36), y = Math.round(at.y - 100 + i * 36);
    i++;
    try {
      const it = await api('POST', `/api/images?name=${encodeURIComponent(f.name || 'pasted')}&x=${x}&y=${y}`, f);
      upsert(it);
      select(it.id);
    } catch (err) { toast(`Couldn’t add ${f.name || 'that image'}: ${err.message}`); }
  }
  updateEmpty();
}

async function addFromUrl(url, at) {
  if (/^data:image\//i.test(url)) {
    const blob = await (await fetch(url)).blob();
    const ext = (blob.type.split('/')[1] || 'png').replace('jpeg', 'jpg').replace(/\+.*/, '');
    return uploadFiles([new File([blob], 'pasted.' + ext, { type: blob.type })], at);
  }
  toast('Adding image…', 15000);
  const it = await api('POST', '/api/images/url', { url, x: Math.round(at.x - 150), y: Math.round(at.y - 100) });
  $('#toast').classList.remove('show');
  upsert(it);
  select(it.id);
  updateEmpty();
}

// Add a link as an image if it is one (or has a preview image), otherwise as text.
async function addLinkOrText(url, at) {
  try {
    await addFromUrl(url, at);
  } catch (err) {
    if (/not an image/.test(err.message)) {
      toast('No image found at that link, so it was added as text');
      await createText(url, at);
    } else {
      toast('Couldn’t add that link: ' + err.message);
    }
  }
}

function imgSrcFromHtml(html) {
  if (!html) return null;
  const src = new DOMParser().parseFromString(html, 'text/html').querySelector('img')?.getAttribute('src');
  return src && /^(https?:|data:image\/)/i.test(src) ? src : null;
}

const isUrl = (s) => /^(https?:\/\/|data:image\/)\S+$/i.test(s);

function showLinkInput(show) {
  $('#link-form').hidden = !show;
  $('.dock-buttons').hidden = show;
  if (show) {
    $('#link-input').value = '';
    $('#link-input').focus();
  }
}

$('#add-text').onclick = () => {
  const c = viewCenter();
  newText({ x: c.x - 160, y: c.y - 20 });
};
$('#add-image').onclick = () => $('#file-input').click();
$('#file-input').onchange = async (e) => {
  await uploadFiles(e.target.files, viewCenter());
  e.target.value = '';
};
$('#add-url').onclick = () => showLinkInput(true);
$('#link-form').onsubmit = (e) => {
  e.preventDefault();
  const url = $('#link-input').value.trim();
  showLinkInput(false);
  if (url) addLinkOrText(url, viewCenter());
};
$('#link-input').addEventListener('keydown', (e) => {
  if (e.key === 'Escape') { e.preventDefault(); showLinkInput(false); }
});
$('#link-input').addEventListener('blur', () => {
  setTimeout(() => { if (!$('#link-input').value.trim()) showLinkInput(false); }, 150);
});
$('#back-btn').onclick = async () => {
  if (editing) editing.blur();
  await api('POST', '/api/close').catch(() => {});
  showHome();
};

// paste
document.addEventListener('paste', (e) => {
  if (!board || isTyping(e) || !$('#modal-root').hidden) return;
  const at = dropPoint();
  const files = [...e.clipboardData.files].filter((f) => f.type.startsWith('image/'));
  e.preventDefault();
  if (files.length) return uploadFiles(files, at);
  const text = e.clipboardData.getData('text/plain').trim();
  const htmlSrc = imgSrcFromHtml(e.clipboardData.getData('text/html'));
  if (isUrl(text)) addLinkOrText(text, at);
  else if (!text && htmlSrc) addLinkOrText(htmlSrc, at);
  else if (text) createText(text, at);
});

// drag & drop
let dragDepth = 0;
const overlay = $('#drop-overlay');
window.addEventListener('dragenter', (e) => {
  if (!board) return;
  e.preventDefault();
  dragDepth++;
  overlay.hidden = false;
});
window.addEventListener('dragleave', () => {
  if (--dragDepth <= 0) { dragDepth = 0; overlay.hidden = true; }
});
window.addEventListener('dragover', (e) => { if (board) e.preventDefault(); });
window.addEventListener('drop', (e) => {
  if (!board) return;
  e.preventDefault();
  dragDepth = 0;
  overlay.hidden = true;
  const dt = e.dataTransfer;
  const at = toWorld(e.clientX, e.clientY);
  if (dt.files.length) return uploadFiles(dt.files, at);
  const htmlSrc = imgSrcFromHtml(dt.getData('text/html'));
  if (htmlSrc) return addLinkOrText(htmlSrc, at);
  const uri = dt.getData('text/uri-list').split(/\r?\n/).find((l) => l && !l.startsWith('#'));
  if (uri) return addLinkOrText(uri.trim(), at);
  const text = dt.getData('text/plain').trim();
  if (text) isUrl(text) ? addLinkOrText(text, at) : createText(text, at);
});

// keyboard
document.addEventListener('keydown', (e) => {
  if (!board || editing || isTyping(e) || !$('#modal-root').hidden) return;
  const mod = e.metaKey || e.ctrlKey;
  if (e.code === 'Space') {
    e.preventDefault();
    if (document.activeElement instanceof HTMLButtonElement) document.activeElement.blur();
    if (!spaceHeld) { spaceHeld = true; viewport.classList.add('space'); }
  } else if (mod && (e.key === '=' || e.key === '+')) {
    e.preventDefault(); zoomStep(1);
  } else if (mod && e.key === '-') {
    e.preventDefault(); zoomStep(-1);
  } else if (mod && e.key === '0') {
    e.preventDefault();
    animateTo(zoomTarget(viewport.clientWidth / 2, viewport.clientHeight / 2, ZOOM_DEFAULT));
  } else if (e.shiftKey && e.code === 'Digit1') {
    e.preventDefault(); fit();
  } else if ((e.key === 'Delete' || e.key === 'Backspace') && selectedId) {
    e.preventDefault(); deleteItem(selectedId);
  } else if (e.key === 'Escape') {
    select(null);
  } else if (e.key === 'Enter' && selectedId) {
    e.preventDefault();
    const it = items.get(selectedId);
    startEdit(nodes.get(selectedId).querySelector(it.kind === 'text' ? '.text' : '.caption'), it.id);
  }
});
document.addEventListener('keyup', (e) => {
  if (e.code === 'Space') { spaceHeld = false; viewport.classList.remove('space'); }
});
window.addEventListener('blur', () => { spaceHeld = false; viewport.classList.remove('space'); });

// ---------- keep in sync ----------
// Changes can come from outside the page: files added to the folder, the REST
// API, or an AI assistant over MCP. The server keeps a revision number that
// changes on every edit; when it moves, reload what's shown.

let lastRev = null;
let syncBusy = false;

async function sync() {
  if (syncBusy || drag || editing || pending > 0 || document.hidden || !$('#modal-root').hidden) return;
  syncBusy = true;
  try {
    const r = await api('POST', '/api/sync');
    if (r.rev === lastRev) return;
    if (!r.open) {
      lastRev = r.rev;
      showHome();
      return;
    }
    const b = await api('GET', '/api/board');
    if (drag || editing || pending > 0) return;   // try again on the next tick
    lastRev = b.rev;
    if (!board || board.path !== b.path) showBoard(b);
    else reconcile(b);
  } catch {
    // ignore: the next check will try again
  } finally {
    syncBusy = false;
  }
}

function reconcile(b) {
  board.name = b.name;
  $('#board-name').textContent = b.name;
  const keep = new Set(b.items.map((i) => i.id));
  for (const id of [...items.keys()]) if (!keep.has(id)) removeNode(id);
  for (const it of b.items) upsert(it);
  updateEmpty();
}

setInterval(sync, POLL_MS);
window.addEventListener('focus', sync);

// ---------- start ----------

(async () => {
  try {
    const st = await api('GET', '/api/state');
    HOME = st.home || '';
    BOARDS_DIR = st.boards_dir || '';
    if (st.board) showBoard(st.board);
    else showHome();
  } catch (err) {
    document.body.textContent = 'Couldn’t reach Moodboard. Is the app still running? (' + err.message + ')';
  }
})();
