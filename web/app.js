'use strict';

// ---------- settings ----------

const ZOOM_DEFAULT = 1;     // boards open at 100%
const ZOOM_MIN = 0.25;
const ZOOM_MAX = 3;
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
  search: '<circle cx="11" cy="11" r="6.5"/><path d="m20 20-4.2-4.2"/>',
  lock: '<rect x="5" y="10.5" width="14" height="10" rx="2.5"/><path d="M8.5 10.5V7.5a3.5 3.5 0 0 1 7 0v3"/>',
  unlock: '<rect x="5" y="10.5" width="14" height="10" rx="2.5"/><path d="M8.5 10.5V7.5a3.5 3.5 0 0 1 6.8-1.2"/>',
  history: '<path d="M4.5 12a7.5 7.5 0 1 0 2.2-5.3L4.5 9"/><path d="M4.5 4.5V9H9"/><path d="M12 8v4.2l2.8 1.8"/>',
  sparkle: '<path d="M11 4.5 12.6 9 17 10.6l-4.4 1.6L11 16.7l-1.6-4.5L5 10.6 9.4 9Z"/><path d="m17.5 15 .7 1.8 1.8.7-1.8.7-.7 1.8-.7-1.8-1.8-.7 1.8-.7Z"/>',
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

let scene = null;   // draws the board with the graphics card (scene.js sets it, before any board is shown)

// ---------- extension points ----------
// Other scripts (undo.js, labels.js, generations.js, video.js…) plug in here. app.js is
// loaded first; the others add to these when they load.
const hooks = {
  itemTools: [],    // (inner, item, node): add buttons to an item's toolbar (before Remove)
  itemRender: [],   // (node, item): called whenever an item is drawn or updated
  boardShown: [],   // (board): a board was opened (or reloaded from another tab/app)
  pageShown: [],    // (board): another page of the board is now shown
  busy: [],         // (): ids of items that updates from outside must leave alone for now
  locked: [],       // (locked): the board was locked or unlocked
  genControls: [],  // (): the generate panel's controls were redrawn (model changed, opened…)
  synced: [],       // (reply): the server said how things are (POST /api/sync)
};
// Undo. app.js reports each change it makes as { label, undo, redo } (async
// functions); undo.js replaces `record` and keeps the stack.
const undoLog = { record(entry) {}, clear() {} };


// All scripts are loaded (they define things used when a board is drawn).
const scriptsReady = new Promise((ok) => {
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', ok, { once: true });
  else ok();
}).then(() => sceneReady);   // (and the graphics card is: see scene.js)

async function api(method, path, body) {
  return request(method, path, body);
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
// An item's image address at a given width (0: full size). The server's `url`
// carries the file's version, which lets the browser keep the image for good.
const imageUrl = (it, w) => {
  const base = it.url || fileUrl(it.file);
  return w ? base + (base.includes('?') ? '&' : '?') + 'w=' + w : base;
};
const isTyping = (e) => !!e.target.closest?.('input, textarea, [contenteditable]');

let HOME = '';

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
    renderCards(st.boards);
  } catch (err) { toast(err.message); }
}

function renderCards(boards) {
  const wrap = $('#cards');
  wrap.replaceChildren();
  const any = boards.length > 0;
  $('#boards-section').hidden = !any;
  $('#home-empty').hidden = any;
  $('.home-actions').style.visibility = any ? '' : 'hidden';

  for (const r of boards) {
    const card = el('article', 'card');

    const thumb = el('div', 'thumb n' + Math.min(r.previews.length, 4));
    for (const f of r.previews) {
      const img = el('img');
      img.loading = 'lazy';
      img.alt = '';
      img.src = `/preview?board=${encodeURIComponent(r.name)}&file=${encodeURIComponent(f)}&w=480`;
      thumb.append(img);
    }
    if (!r.previews.length) thumb.append(el('span', 'thumb-empty', 'Empty'));

    const acts = el('div', 'card-acts');
    const act = (ic, title, fn, cls = '') => {
      const b = el('button', 'card-act ' + cls);
      b.type = 'button';
      b.innerHTML = icon(ic, 15);
      b.title = title;
      b.onclick = (e) => { e.stopPropagation(); fn(); };
      acts.append(b);
    };
    act('pencil', 'Rename', () => renameBoardModal(r.name));
    act('trash', 'Delete board', () => deleteBoardModal(r), 'del');

    const info = el('div', 'card-info');
    info.append(
      el('div', 'card-name', r.name),
      el('div', 'card-meta', `${r.count} ${r.count === 1 ? 'item' : 'items'}` + (r.opened ? ` · ${timeAgo(r.opened)}` : '')),
    );
    card.append(thumb, acts, info);
    card.onclick = () => openBoard(r.name);
    wrap.append(card);
  }
}

async function openBoard(name) {
  try {
    showBoard(await api('POST', '/api/open', { name }));
  } catch (err) { toast(err.message); }
}

$('#new-board-btn').onclick = () => newBoardModal();
$('#first-board-btn').onclick = () => newBoardModal();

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

// A small form with one name field.
function nameModal({ title, sub, value = '', action, submit }) {
  modal((box, close) => {
    const form = el('form');
    const input = el('input', 'field');
    input.placeholder = 'Name your board';
    input.value = value;
    input.maxLength = 80;
    const foot = el('div', 'modal-foot');
    foot.append(el('span', 'grow'), button('Cancel', 'ghost', close), button(action, 'dark', null, 'submit'));
    form.append(input, foot);
    form.onsubmit = async (e) => {
      e.preventDefault();
      const name = input.value.trim();
      if (!name) return input.focus();
      try {
        await submit(name);
        close();
      } catch (err) { toast(err.message); }
    };
    box.append(el('h2', 'modal-title', title));
    if (sub) box.append(el('p', 'modal-sub', sub));
    box.append(form);
    setTimeout(() => { input.focus(); input.select(); }, 30);
  });
}

function newBoardModal() {
  nameModal({
    title: 'New board',
    action: 'Create board',
    submit: async (name) => showBoard(await api('POST', '/api/create', { name })),
  });
}

function renameBoardModal(name, after = showHome) {
  nameModal({
    title: 'Rename board',
    value: name,
    action: 'Rename',
    submit: async (to) => {
      if (to !== name) await api('PATCH', '/api/boards/' + encodeURIComponent(name), { name: to });
      after(to);
    },
  });
}

function deleteBoardModal(r) {
  modal((box, close) => {
    const foot = el('div', 'modal-foot');
    foot.append(el('span', 'grow'), button('Cancel', 'ghost', close), button('Delete board', 'danger-solid', async () => {
      try {
        await api('DELETE', '/api/boards/' + encodeURIComponent(r.name));
        close();
        showHome();
      } catch (err) { toast(err.message); }
    }));
    box.append(
      el('h2', 'modal-title', `Delete “${r.name}”?`),
      el('p', 'modal-sub', `The board and its ${r.count} ${r.count === 1 ? 'item' : 'items'} are moved to the library’s .trash folder, so the files can still be recovered from there.`),
      foot,
    );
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
      keyRow(),
      foot,
    );
  }, 'wide');
}

// OpenRouter key status, with connect / change / remove.
function keyRow() {
  const r = el('div', 'connect-row');
  const line = el('div', 'key-line');
  r.append(el('label', '', 'OpenRouter (for generating images and videos)'), line);
  const status = (text, sub, cls = '') => {
    const st = el('div', 'key-status ' + cls);
    st.append(el('div', '', text));
    if (sub) { const f = el('div', 'key-file', sub); f.title = sub; st.append(f); }
    return st;
  };
  const render = () => {
    const s = gen.settings?.openrouter;
    line.replaceChildren();
    if (!s) return line.append(status('Checking…', '', 'muted'));
    const change = button(s.connected || s.file ? 'Change' : 'Sign in', 'ghost sm', () => signInModal(connectModal, connectModal));
    const remove = button('Remove', 'ghost sm danger', async () => {
      try {
        gen.settings = await request('DELETE', '/api/settings/openrouter');
        closeGen();
        render();
      } catch (err) { toast(err.message); }
    });
    if (s.file && s.file_error) {
      line.append(status(`Can’t read the key file: ${s.file_error}`, s.file, 'error'), change, remove);
    } else if (s.file) {
      remove.title = s.file_managed ? 'Delete the saved key' : 'Stop using this file (the file itself is kept)';
      line.append(status(`Connected ${s.hint}`, s.file), change, remove);
    } else if (s.from_env) {
      line.append(status(`Connected ${s.hint}`, 'from the OPENROUTER_API_KEY environment variable'), change);
    } else {
      line.append(status('Not connected', '', 'muted'), change);
    }
  };
  render();
  request('GET', '/api/settings').then((s) => { gen.settings = s; render(); }).catch(() => {});
  return r;
}

for (const b of document.querySelectorAll('.info-btn')) b.onclick = connectModal;

// ---------- board state ----------

let board = null;            // { path, name, items }
const all = new Map();       // id -> item, on every page
let boardRev = 0;            // the revision `all` is at
const items = new Map();     // id -> item, on the current page
const nodes = new Map();     // id -> element, only for the items near the screen (see "what's drawn")
const view = { x: 0, y: 0, s: ZOOM_DEFAULT };
let selectedId = null;
let editing = null;          // element being edited
let lastPointer = null;      // last pointer position, in board coordinates
let drag = null;
let spaceHeld = false;

const viewport = $('#viewport');
const world = $('#world');

// The viewport's position on the page. Kept up to date here, because measuring
// it on every pointer move forces the browser to lay out the page each time.
let vpRect = viewport.getBoundingClientRect();
const measureViewport = () => { vpRect = viewport.getBoundingClientRect(); };
new ResizeObserver(measureViewport).observe(viewport);
window.addEventListener('resize', measureViewport);

// ---------- read-only lock ----------
// Locked: look around (pan, zoom, pages, lists) but change nothing — no
// dragging, editing, adding or deleting. On by default on phones, where it's
// easy to move things by accident; off on desktop. Remembered per device.

let locked = (() => {
  try {
    const v = localStorage.getItem('locked');
    if (v !== null) return v === '1';
  } catch {}
  return matchMedia('(pointer: coarse)').matches || innerWidth <= 640;
})();

function setLocked(v, announce) {
  locked = v;
  try { localStorage.setItem('locked', v ? '1' : '0'); } catch {}
  document.body.classList.toggle('locked', v);
  const b = $('#lock-btn');
  b.innerHTML = icon(v ? 'lock' : 'unlock', 16);
  b.title = v ? 'Locked — view only. Click to unlock' : 'Lock (view only)';
  b.classList.toggle('on', v);
  if (v) {
    if (editing) editing.blur();
    select(null);
    closeGen?.();
    showLinkInput?.(false);
  }
  for (const f of hooks.locked) f(v);
  if (announce) toast(v ? 'Locked — view only' : 'Unlocked', 1600);
}
$('#lock-btn').onclick = () => setLocked(!locked, true);

// ---------- pages ----------
// A board has pages; the browser shows one at a time (remembered per board).

let currentPage = null;
const pageKey = () => 'page:' + board.path;
const onPage = (it) => !board?.pages?.length || (it.page || board.pages[0].id) === currentPage;

function pickPage(b) {
  const ids = (b.pages || []).map((p) => p.id);
  if (currentPage && ids.includes(currentPage)) return currentPage;
  let saved = null;
  try { saved = localStorage.getItem('page:' + b.path); } catch {}
  return ids.includes(saved) ? saved : ids[0] || null;
}

// Show another page of the open board.
async function showPage(id) {
  if (!board || id === currentPage) return;
  try {
    // (every page's items are here already, and kept up to date)
    const known = () => board.pages.some((p) => p.id === id);
    if (!known() && (!await catchUp() || !known())) return;
    saveViewNow();
    currentPage = id;
    try { localStorage.setItem(pageKey(), id); } catch {}
    renderPage();
    for (const f of hooks.pageShown) f(board);
  } catch (err) { toast(err.message); }
}

function showBoard(b) {
  all.clear();
  for (const it of b.items) all.set(it.id, it);
  boardRev = b.rev;
  delete b.items;   // (from here on, they're in `all`)
  board = b;
  currentPage = null;
  currentPage = pickPage(b);
  $('#home').hidden = true;
  $('#board').hidden = false;
  measureViewport();   // it had no size while hidden, and centring needs it
  $('#board-name').textContent = b.name;
  $('#board-name').title = pretty(b.path);
  document.title = b.name;
  renderPage();
  for (const f of hooks.boardShown) f(b);
}

// Every item of the board, for lists that go beyond the current page.
async function wholeBoard() {
  await catchUp();
  return { pages: board.pages, items: [...all.values()] };
}

// Show the current page's items.
function renderPage() {
  items.clear();
  resetDrawn();
  world.replaceChildren();
  selectedId = null;
  lastPointer = null;
  showLinkInput(false);
  closeGen();
  for (const it of all.values()) if (onPage(it)) { items.set(it.id, it); place(it); }
  renderJobs();
  updateEmpty();
  undoLog.clear();
  if (!restoreView()) requestAnimationFrame(() => centerContent(ZOOM_DEFAULT));
  else scene.dirty();
}

// ---------- image sizes and loading ----------
// Images are shown from a copy about as wide as they appear on screen (the
// server makes 480/960/1920 px copies), and switch to a sharper one as you zoom
// in — never back down, so zooming out doesn't reload anything. Downloads that
// fail or stall (flaky mobile connections) are retried.

const IMAGE_SIZES = [480, 960, 1920];
const sizeRank = (s) => (s ? s : Infinity);    // 0 means the original

// Is the item on screen (or close to it)?
function nearScreen(it) {
  const h = it.iw && it.ih ? (it.w * it.ih) / it.iw : it.w;
  const x = view.x + it.x * view.s, y = view.y + it.y * view.s;
  const pad = 300;
  return x + it.w * view.s > -pad && y + h * view.s > -pad &&
    x < vpRect.width + pad && y < vpRect.height + pad;
}

// `slack` > 1 asks "is a smaller copy clearly enough?" — used before stepping
// down, so an image doesn't flip between sizes when the zoom sits at a boundary.
function wantedSize(it, slack = 1) {
  // Off screen: the smallest copy for now; a sharper one loads when it scrolls into view.
  if (!nearScreen(it)) return it.iw > IMAGE_SIZES[0] ? IMAGE_SIZES[0] : 0;
  // Capped at 2x: phones are often 3x, but that extra detail isn't visible on a
  // moving board and costs a lot of memory and download time.
  const need = it.w * view.s * Math.min(window.devicePixelRatio || 1, 2) * slack;
  const s = IMAGE_SIZES.find((x) => x >= need);
  return !s || !it.iw || s >= it.iw ? 0 : s;
}

function sizeImage(node, it, force) {
  const img = node.querySelector('img');
  const sameFile = node.dataset.file === (it.url || it.file);
  const have = +node.dataset.size;
  let want = wantedSize(it);
  // Stepping down: only when the smaller copy is clearly enough.
  if (sameFile && sizeRank(want) < sizeRank(have)) want = wantedSize(it, 1.3);
  if (sameFile && !force && want === have) { img._pending = null; return; }
  const url = imageUrl(it, want);
  const loaded = img.complete && img.naturalWidth > 0;
  if (!sameFile || force || !loaded) {
    // Nothing shown yet (or a different file): load it straight away.
    img._pending = null;
    node.dataset.file = it.url || it.file;
    node.dataset.size = String(want);
    loadImage(img, url);
    return;
  }
  // Showing a picture already: fetch and decode the other size in the
  // background, then swap — so the image never goes blank.
  if (img._pending === url) return;
  img._pending = url;
  const next = new Image();
  next.src = url;
  next.decode().then(() => {
    if (img._pending !== url || !img.isConnected) return;
    img._pending = null;
    img._url = url;
    img._tries = 0;
    img.src = url;                 // already decoded: shows at once
    node.dataset.size = String(want);
  }).catch(() => {
    if (img._pending === url) img._pending = null;   // try again after the next move
  });
}

function loadImage(img, url) {
  img._url = url;
  img._tries = 0;
  img.src = url;
  watchImage(img);
}

// Nothing after 30 s: start the download again.
function watchImage(img) {
  clearTimeout(img._watch);
  img._watch = setTimeout(() => {
    if (img.isConnected && !(img.complete && img.naturalWidth)) retryImage(img);
  }, 30000);
}

function retryImage(img) {
  clearTimeout(img._watch);
  const n = (img._tries || 0) + 1;
  img._tries = n;
  if (n > 8 || !img.isConnected) { img.classList.add('loaded'); return; }
  const url = img._url;
  setTimeout(() => {
    if (!img.isConnected || img._url !== url) return;
    img.src = url + (url.includes('?') ? '&' : '?') + 'retry=' + n;
    watchImage(img);
  }, Math.min(15000, 500 * 2 ** n));
}

// After zooming in, load sharper copies of the images on screen.
let sizesTimer;
function queueSizes() {
  clearTimeout(sizesTimer);
  // Once the board has stopped moving: every image gets the size it needs now
  // (sharper on screen when zoomed in, smaller when zoomed out or off screen).
  sizesTimer = setTimeout(() => {
    for (const [id, node] of nodes) {
      const it = items.get(id);
      if (it?.kind === 'image') sizeImage(node, it);
      else if (it?.kind === 'video') sizeStill(node, it);
    }
  }, 300);
}

function maxZ() {
  let z = 0;
  for (const it of items.values()) z = Math.max(z, it.z || 0);
  return z;
}

function updateEmpty() {
  $('#empty-hint').hidden = items.size > 0 || world.children.length > 0;
}

// ---------- rendering items ----------

// An item is new or has changed: show it, if it's on this page.
function upsert(it) {
  all.set(it.id, it);
  // Not on the page being shown (e.g. moved to another page): take it off screen.
  if (!onPage(it)) {
    if (items.has(it.id)) removeNode(it.id);
    return null;
  }
  items.set(it.id, it);
  place(it);
  const node = nodes.get(it.id);
  if (node) paint(node, it);
  else if (scene.needs(it)) queueDraw();
  scene.changed();
}

// Make an item's element look like the item.
function paint(node, it) {
  // Unchanged since it was last drawn: leave the page alone. Rewriting
  // identical text still makes the browser lay out and redraw it.
  const sig = JSON.stringify(it) + (it.id === selectedId);
  if (node._sig === sig) return;
  node._sig = sig;
  node.style.left = it.x + 'px';
  node.style.top = it.y + 'px';
  node.style.width = it.w + 'px';
  if (it.kind === 'video') node.style.setProperty('--vw', it.w + 'px');
  node.style.zIndex = it.z || 0;
  if (it.kind === 'text') {
    const t = node.querySelector('.text');
    if (t !== editing && t.textContent !== (it.text || '')) t.textContent = it.text || '';
    t.style.fontSize = (it.font || 28) + 'px';
  } else {
    if (it.kind === 'image') {
      // Reserve the right height before the image has loaded.
      node.querySelector('img').style.aspectRatio = it.iw && it.ih ? `${it.iw} / ${it.ih}` : '';
      sizeImage(node, it);
    } else updateVideo(node, it);
    const cap = node.querySelector('.caption');
    if (cap !== editing && cap.textContent !== (it.caption || '')) cap.textContent = it.caption || '';
  }
  node.classList.toggle('selected', it.id === selectedId);
  if (it.id === selectedId) { equip(node, it); queueToolsFit(); }
  for (const f of hooks.itemRender) f(node, it);
  // Being edited: some of it wasn't written, so draw it again next time.
  if (editing && node.contains(editing)) node._sig = null;
}

// ---------- what's drawn ----------
// The graphics card draws the items (scene.js); only the few that need an element
// are in the document. `boxes` knows where every item is without asking the browser,
// and a coarse grid of cells finds the ones in an area without going through all.

const boxes = new Map();      // id -> { x0, y0, x1, y1, cells }
const cells = new Map();      // "column,row" -> ids of the items that touch it
const CELL = 1600;
const measured = new Map();   // id -> { h, w, font, text }: heights as last seen drawn
const order = new Map();      // id -> its place among items that lie equally high
let orderNext = 0;
let drawnArea = null;         // the part of the board that counts as near the screen (a box)
const spare = new Map();      // id -> element of an item that was drawn recently
const SPARES = 250;

function resetDrawn() {
  for (const id of [...nodes.keys()]) undraw(id);
  for (const m of [boxes, cells, measured, order, spare]) m.clear();
  drawnArea = null;
  hovered = null;
  boundsChanged();
}

// How many lines text takes, roughly.
const linesOf = (text, font, w) => text.replace(/\n$/, '').split('\n').reduce((n, l) => n + Math.max(1, Math.ceil(l.length * font * 0.5 / w)), 0);

const words = (it) => (it.kind === 'text' ? it.text : it.caption) || '';

// An item's height: as it was when last drawn, or else a good guess.
function heightOf(it) {
  const m = measured.get(it.id);
  if (m && m.w === it.w && m.font === it.font && m.text === words(it)) return m.h;
  if (it.kind === 'text') { const f = it.font || 28; return linesOf(words(it), f, it.w) * f * 1.2 + 4; }
  return pictureHeight(it) + (it.caption ? 10 + linesOf(it.caption, 13, it.w) * 18.85 : 0);
}
const pictureHeight = (it) => (it.iw && it.ih ? (it.w * it.ih) / it.iw : it.w);

// Note where an item is (call it whenever that changes).
function place(it) {
  if (!order.has(it.id)) order.set(it.id, orderNext++);
  const old = boxes.get(it.id);
  const b = { x0: it.x, y0: it.y, x1: it.x + it.w, y1: it.y + heightOf(it) };
  if (old && old.x0 === b.x0 && old.y0 === b.y0 && old.x1 === b.x1 && old.y1 === b.y1) return;
  boundsChanged();
  b.cells = cellsOf(b);
  if (old && old.cells.join() !== b.cells.join()) forgetCells(it.id, old);
  for (const c of b.cells) {
    if (!cells.has(c)) cells.set(c, new Set());
    cells.get(c).add(it.id);
  }
  boxes.set(it.id, b);
  scene.dirty();
}
function cellsOf(b) {
  const out = [], at = (v) => Math.floor(v / CELL);
  for (let i = at(b.x0); i <= at(b.x1); i++) for (let j = at(b.y0); j <= at(b.y1); j++) out.push(i + ',' + j);
  return out;
}
function forgetCells(id, b) {
  for (const c of b.cells) {
    const ids = cells.get(c);
    ids?.delete(id);
    if (ids && !ids.size) cells.delete(c);
  }
}

const inside = (b, area) => !!b && !!area && b.x1 > area.x0 && b.x0 < area.x1 && b.y1 > area.y0 && b.y0 < area.y1;

// Drawn wherever they are: what the user is busy with.
function keptDrawn() {
  const full = document.fullscreenElement?.closest?.('.item')?.dataset.id;
  return [selectedId, drag?.id, editing?.closest('.item')?.dataset.id, lbMenu?.itemId, full, pinchedOn].filter((id) => id && items.has(id));
}

// The item that's on top at a place on the board, if any.
function itemAt(p) {
  let top = null;
  const point = { x0: p.x, y0: p.y, x1: p.x, y1: p.y };
  for (const id of cells.get(cellsOf(point)[0]) || []) {
    const b = boxes.get(id);
    if (b && p.x >= b.x0 && p.x <= b.x1 && p.y >= b.y0 && p.y <= b.y1 && (!top || isAbove(items.get(id), top))) top = items.get(id);
  }
  return top?.id || null;
}
const isAbove = (a, b) => ((a.z || 0) - (b.z || 0) || order.get(a.id) - order.get(b.id)) > 0;

let hovered = null;   // id of the item that's pointed at

// Keep elements for just the items that need one. Most only carry buttons, tags and
// the like, over the item's card (class `card`); `_real` ones show the item itself.
// Does nothing until the view gets near the edge of `drawnArea`, unless asked to (`again`).
function draw(again) {
  const { width, height } = vpRect;
  if (!board || !width || !height) return false;
  const x0 = -view.x / view.s, y0 = -view.y / view.s;
  const see = { x0, y0, x1: x0 + width / view.s, y1: y0 + height / view.s };
  const a = drawnArea;
  if (a && !again && see.x0 >= a.x0 && see.y0 >= a.y0 && see.x1 <= a.x1 && see.y1 <= a.y1
    && a.x1 - a.x0 < (see.x1 - see.x0) * 4) return false;   // (zoomed in a lot: less is needed now)
  const px = (see.x1 - see.x0) * 0.5, py = (see.y1 - see.y0) * 0.6;
  drawnArea = { x0: see.x0 - px, y0: see.y0 - py, x1: see.x1 + px, y1: see.y1 + py };

  const want = new Set(keptDrawn()), real = new Set();
  if (hovered && items.has(hovered)) want.add(hovered);
  for (const c of cellsOf(drawnArea)) {
    for (const id of cells.get(c) || []) if (scene.needs(items.get(id)) && inside(boxes.get(id), drawnArea)) real.add(id);
  }
  // A video that was started stays as it is; a used one has its player.
  for (const [id, n] of nodes) if (n._kind === 'video' && n.querySelector('.vid.started') && inside(boxes.get(id), drawnArea)) real.add(id);
  for (const id of want) if (items.get(id).kind === 'video' || !scene.has(id)) real.add(id);
  const edited = editing?.closest('.item')?.dataset.id;
  if (edited && items.has(edited)) real.add(edited);
  if (drag?.type === 'resize' && drag.moved) real.add(drag.id);
  // One that just changed stays until its card looks the same.
  for (const [id, n] of nodes) {
    n._leaving = n._real && !real.has(id) && items.has(id) && inside(boxes.get(id), drawnArea) && !scene.fresh(items.get(id));
    if (n._leaving) real.add(id);
  }
  // Elements are in front of all cards, so what lies on a real one has to be one too.
  const lying = [...real];
  while (lying.length && real.size < 60) {
    const id = lying.pop(), b = boxes.get(id);
    for (const c of b?.cells || []) for (const o of cells.get(c)) {
      if (!real.has(o) && inside(boxes.get(o), b) && isAbove(items.get(o), items.get(id))) { real.add(o); lying.push(o); }
    }
  }
  for (const id of real) want.add(id);
  for (const id of [...nodes.keys()]) if (!want.has(id)) undraw(id);
  for (const id of want) {
    const node = nodes.get(id) || drawItem(id);
    node._real = real.has(id);
    node.classList.toggle('card', !node._real);
  }
  scene.render();   // (now: together with the elements)
  return true;
}
let drawQueued = false;
function queueDraw() {
  if (drawQueued) return;
  drawQueued = true;
  requestAnimationFrame(() => { drawQueued = false; draw(true); });
}

function drawItem(id) {
  const it = items.get(id), kept = spare.get(id);
  const node = kept?._kind === it.kind ? kept : buildNode(it);
  spare.delete(id);
  nodes.set(id, node);
  node._sig = null;
  node._real = false;
  node.classList.add('card');
  paint(node, it);
  const img = kept && it.kind === 'image' && node.querySelector('img');
  if (img && !img.naturalWidth) sizeImage(node, it, true);   // it hadn't loaded: start again
  // Items that lie equally high cover each other in the order of the document.
  const n = order.get(id);
  node._order = n;
  let next = world.lastElementChild, before = null;
  while (next && !(next._order < n)) { before = next; next = next.previousElementSibling; }
  world.insertBefore(node, before);
  heights.observe(node);
  return node;
}

function undraw(id) {
  const node = nodes.get(id);
  heights.unobserve(node);
  node.querySelector('video')?.pause();
  node.remove();
  nodes.delete(id);
  // Kept for a while: coming back to it is then instant, and a video is still where it was.
  spare.set(id, node);
  if (spare.size > SPARES) spare.delete(spare.keys().next().value);
}

// The browser tells the height of what's drawn, whenever it changes.
const heights = new ResizeObserver((seen) => {
  for (const { target, contentRect } of seen) {
    const it = items.get(target.dataset.id);
    if (!it || !contentRect.height || nodes.get(it.id) !== target) continue;
    measured.set(it.id, { h: contentRect.height, w: it.w, font: it.font, text: words(it) });
    place(it);
  }
});

function buildNode(it) {
  const node = el('div', 'item ' + it.kind);
  node.dataset.id = it.id;
  node._kind = it.kind;
  if (it.kind === 'image') {
    const img = el('img');
    img.alt = '';
    img.draggable = false;
    img.onload = () => { clearTimeout(img._watch); img.classList.add('loaded'); };
    img.onerror = () => retryImage(img);
    node.append(img, el('div', 'caption'));
  } else if (it.kind === 'video') {
    node.append(buildVideo(node, it), el('div', 'caption'));
  } else {
    node.append(el('div', 'text'));
  }
  return node;
}

// What an item only needs once it's selected: its toolbar and handle.
function equip(node, it) {
  if (node.querySelector(':scope > .tools')) return;
  node.querySelector('.vid')?._equip();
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
  }
  for (const f of hooks.itemTools) f(inner, it, node);
  const del = toolBtn(icon('trash', 16), 'Remove', () => deleteItem(it.id));
  del.classList.add('del');
  inner.append(del);
  tools.append(inner);
  node.append(tools, el('div', 'handle'));
  for (const f of hooks.itemRender) f(node, it);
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
  const old = selectedId && nodes.get(selectedId), was = items.get(selectedId);
  if (old) { old.classList.remove('selected'); old.style.removeProperty('--inv'); }
  selectedId = items.has(id) ? id : null;
  if (old && was) renderChips(old, was);
  if (selectedId) {
    const node = nodes.get(id) || drawItem(id);
    equip(node, items.get(id));
    node.classList.add('selected');
    renderChips(node, items.get(id));
    node.style.setProperty('--inv', 1 / view.s);
  }
  draw(true);
  queueToolsFit();
}

// Keep the selected item's toolbar on screen: slide it sideways, or show it
// below the item when there's no room above (common on phones).
let toolsQueued = false;
function queueToolsFit() {
  if (toolsQueued) return;
  toolsQueued = true;
  requestAnimationFrame(() => { toolsQueued = false; fitTools(); });
}
function fitTools() {
  const node = selectedId && nodes.get(selectedId);
  const tools = node?.querySelector(':scope > .tools');
  if (!tools) return;
  const vw = vpRect.width, top = vpRect.top;
  const nr = node.getBoundingClientRect();
  tools.style.setProperty('--tdx', '0px');
  tools.classList.toggle('below', nr.top - top < 120 && nr.bottom - top < vpRect.height - 160);
  const r = tools.getBoundingClientRect();
  const margin = 10;
  let dx = 0;
  if (r.left < margin) dx = margin - r.left;
  else if (r.right > vw - margin) dx = vw - margin - r.right;
  if (dx) tools.style.setProperty('--tdx', dx + 'px');
}

// Take an item off the page.
function removeNode(id) {
  boundsChanged();
  if (nodes.has(id)) undraw(id);
  if (boxes.has(id)) forgetCells(id, boxes.get(id));
  for (const m of [spare, boxes, measured, items]) m.delete(id);
  if (selectedId === id) selectedId = null;
  if (hovered === id) hovered = null;
  scene.changed();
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
    x: axis(v.x, b.x0, b.x1, vpRect.width),
    y: axis(v.y, b.y0, b.y1, vpRect.height),
  };
}

// Called on every pan/zoom step (once per frame: see queueView), so keep it cheap:
// the graphics card draws the items at their new places, and the few elements there
// are move along. Everything else is updated when its value changes, or shortly after
// the movement stops.
let shownZoom = null, shownInv = null, invTimer = 0, movingTimer = 0;
const coarse = matchMedia('(pointer: coarse)').matches;
const zoomIn = $('#zoom-in'), zoomOut = $('#zoom-out');
// Where the board is put: on whole pixels, so that text looks the same wherever it is.
function placed() {
  const r = window.devicePixelRatio || 1;
  return { x: Math.round(view.x * r) / r, y: Math.round(view.y * r) / r };
}

// What's under the pointer gets its element, when the pointer or the board has come to rest there.
let pointerAt = null, pointerOn = null;
viewport.addEventListener('pointermove', (e) => {
  pointerAt = e.pointerType === 'mouse' ? [e.clientX, e.clientY] : null;
  pointerOn = e.target;
  pointed();
}, { passive: true });
viewport.addEventListener('pointerleave', () => { pointerAt = null; pointed(); });
function pointed() {
  if (!board || movingTimer || drag) return;
  let id = null;
  if (pointerAt) {
    const node = pointerOn?.closest?.('.item');
    if (node ? node.dataset.id && pointerOn.closest('.tools, .handle, [contenteditable]') : pointerOn?.closest?.('.generating, #zone-sheet')) id = node?.dataset.id || null;
    else if (!node || node.dataset.id) id = itemAt(toWorld(...pointerAt));
  }
  if (id !== hovered) point(id);
  pointZone(pointerAt && !id && !pointerOn?.closest?.('.item, .generating, #zone-sheet') ? zoneAt(...pointerAt) : null);
}
function point(id) {
  hovered = id;
  draw(true);
  showChipsOf(id);
  if (id && !coarse) nodes.get(id)?.querySelector('.vid')?._equip();
}

function applyView() {
  lastViewAt = performance.now();
  Object.assign(view, clampView(view));
  const at = placed();
  world.style.transform = `translate(${at.x}px, ${at.y}px) scale(${view.s})`;
  viewQueued = false;
  const starts = !movingTimer;
  clearTimeout(movingTimer);
  movingTimer = setTimeout(() => {
    if (viewQueued) return;   // (a slow frame: it still moves, and applyView sets this again)
    movingTimer = 0;
    if (pointerAt) { pointerOn = document.elementFromPoint(...pointerAt); pointed(); }
    draw(true);
    if (selectedId && !locked) queueToolsFit();   // measuring forces a layout: only once stopped
  }, 120);
  if (starts) pointZone(null);
  if (starts && hovered) { hovered = null; showChipsOf(null); }
  const pct = Math.round(view.s * 100);
  if (pct !== shownZoom) {
    shownZoom = pct;
    zoomLabel.textContent = pct + '%';
    zoomIn.disabled = view.s >= ZOOM_MAX - 1e-6;
    zoomOut.disabled = view.s <= ZOOM_MIN + 1e-6;
  }
  // --inv keeps toolbars, outlines and tags the same size on screen. Changing it
  // restyles what's below, so during a zoom only the selected item follows; the
  // rest does once it stops.
  if (1 / view.s !== shownInv) {
    if (selectedId) nodes.get(selectedId)?.style.setProperty('--inv', 1 / view.s);
    clearTimeout(invTimer);
    invTimer = setTimeout(() => {
      shownInv = 1 / view.s;
      world.style.setProperty('--inv', shownInv);
    }, shownInv === null ? 0 : 160);
  }
  layZones();
  if (!draw(starts)) scene.render();
  saveViewSoon();
  queueSizes();
  perfFrame();
}
// Wheel, pinch and finger events can arrive faster than the screen refreshes: apply at most once per frame.
let viewQueued = false;
function queueView() {
  if (viewQueued) return;
  viewQueued = true;
  requestAnimationFrame(() => { if (viewQueued) applyView(); });
}

// Speed probe for real devices: open the board with ?perf once, and each
// gesture's frame times are sent to the server, which prints them.
const perfOn = (() => {
  try {
    if (new URLSearchParams(location.search).has('perf')) sessionStorage.setItem('perf', '1');
    return sessionStorage.getItem('perf') === '1';
  } catch { return false; }
})();
let perfRun = null;
function perfFrame() {
  if (!perfOn || perfRun) return;
  perfRun = { start: performance.now(), frames: [], last: performance.now(), idle: 0, events: perfEvents, zooms: [] };
  perfEvents = {};
  const tick = (t) => {
    const r = perfRun;
    r.frames.push(t - r.last); r.last = t; r.zooms.push(view.s);
    if (lastViewAt < t - 400) { perfRun = null; perfSend(r); return; }
    requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
}
let lastViewAt = 0;
// Which input arrived during a gesture: pinches come as gesture events in Safari, as wheel events with ctrl elsewhere.
let perfEvents = {};
function perfEvent(type) {
  if (!perfOn) return;
  const into = perfRun ? perfRun.events : perfEvents;
  into[type] = (into[type] || 0) + 1;
}
function perfSend(r) {
  const f = r.frames.slice(1).sort((a, b) => a - b);
  if (f.length < 10) return;
  const pick = (q) => +f[Math.min(f.length - 1, Math.floor(q * f.length))].toFixed(1);
  const body = {
    frames: f.length, ms: Math.round(r.last - r.start),
    median: pick(0.5), p90: pick(0.9), p99: pick(0.99), max: +f[f.length - 1].toFixed(1),
    slow: f.filter((x) => x > 25).length,
    events: r.events,
    // Times the zoom changed direction: two inputs fighting look like dropped frames.
    turns: r.zooms.reduce((n, z, i, a) => n + (i > 1 && (z - a[i - 1]) * (a[i - 1] - a[i - 2]) < 0 ? 1 : 0), 0),
    zoomFrom: Math.round(r.zooms[0] * 100), zoomMin: Math.round(Math.min(...r.zooms) * 100), zoomMax: Math.round(Math.max(...r.zooms) * 100),
    zoom: Math.round(view.s * 100), dpr: window.devicePixelRatio,
    vw: innerWidth, vh: innerHeight, items: nodes.size,
    imgs: [...document.querySelectorAll('.item.image img')].map((i) => i.naturalWidth).join(','),
    ua: navigator.userAgent.slice(0, 120),
  };
  fetch('/api/debug/perf', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) }).catch(() => {});
}

let saveViewTimer;
function saveViewSoon() {
  clearTimeout(saveViewTimer);
  saveViewTimer = setTimeout(() => {
    saveViewNow();
  }, 300);
}

const viewKey = () => 'view:' + board.path + (currentPage && currentPage !== board.pages?.[0]?.id ? '#' + currentPage : '');
function saveViewNow() {
  try { if (board) localStorage.setItem(viewKey(), JSON.stringify(view)); } catch {}
}

function restoreView() {
  try {
    const v = JSON.parse(localStorage.getItem(viewKey()));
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
  queueView();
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
  animateTo(zoomTarget(vpRect.width / 2, vpRect.height / 2, next));
}

function toWorld(clientX, clientY) {
  const r = vpRect;
  return { x: (clientX - r.left - view.x) / view.s, y: (clientY - r.top - view.y) / view.s };
}

function viewCenter() {
  return toWorld(vpRect.width / 2, vpRect.height / 2);
}

function contentBounds() {
  let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
  for (const b of [...boxes.values(), ...zoneBoxes()]) {
    x0 = Math.min(x0, b.x0);
    y0 = Math.min(y0, b.y0);
    x1 = Math.max(x1, b.x1);
    y1 = Math.max(y1, b.y1);
  }
  return isFinite(x0) ? { x0, y0, x1, y1 } : null;
}

function viewFor(s, b) {
  const w = vpRect.width, h = vpRect.height;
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
    (vpRect.width - pad * 2) / (b.x1 - b.x0 || 1),
    (vpRect.height - pad * 2) / (b.y1 - b.y0 || 1),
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
  perfEvent(e.ctrlKey ? 'pinchWheel' : 'wheel');
  if (drag) return;
  const unit = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? vpRect.height : 1;
  const dx = e.deltaX * unit, dy = e.deltaY * unit;
  if (e.metaKey || e.ctrlKey || spaceHeld) {
    cancelAnimationFrame(anim);
    const r = vpRect;
    const pinch = e.ctrlKey && !e.metaKey && !spaceHeld;   // macOS reports pinch as ctrl+wheel
    const factor = clamp(Math.exp(-dy * (pinch ? 0.01 : 0.004)), 0.8, 1.25);
    zoomAt(e.clientX - r.left, e.clientY - r.top, view.s * factor);
  } else {
    cancelAnimationFrame(anim);
    view.x -= dx;
    view.y -= dy;
    queueView();
  }
}, { passive: false });

// Safari reports pinch as gesture events.
let gestureBase = 1;
// Safari sends a whole pinch to the element it started on: if that element went away (an
// item's, when the pointer rested on it), the rest of the pinch would never arrive. So it stays.
let pinchedOn = null, pinchTimer = 0;
viewport.addEventListener('gesturestart', (e) => {
  e.preventDefault();
  perfEvent('gesturestart');
  pinchedOn = e.target.closest?.('.item')?.dataset.id || null;
  gestureBase = view.s;
});
const pinchEnded = () => { clearTimeout(pinchTimer); if (pinchedOn) { pinchedOn = null; draw(true); } };
viewport.addEventListener('gestureend', (e) => { e.preventDefault(); pinchEnded(); });
viewport.addEventListener('gesturechange', (e) => {
  e.preventDefault();
  perfEvent('gesture');
  // (in case its end never comes)
  clearTimeout(pinchTimer); pinchTimer = setTimeout(pinchEnded, 1000);
  const r = vpRect;
  zoomAt(e.clientX - r.left, e.clientY - r.top, gestureBase * e.scale);
});
document.addEventListener('gesturestart', (e) => e.preventDefault());

$('#nav-hint').textContent = `Scroll to move around · hold ${MOD} or Space and scroll to zoom`;

new ResizeObserver(() => { measureViewport(); if (scene) draw(true); }).observe(viewport);

// ---------- pointer: pan, move, resize ----------

// Fingers on the screen (touch only), for pinch-zoom.
const touches = new Map();   // pointerId -> { x, y }
const pinchInfo = () => {
  const [a, b] = [...touches.values()];
  return { d: Math.hypot(a.x - b.x, a.y - b.y) || 1, mx: (a.x + b.x) / 2, my: (a.y + b.y) / 2 };
};

// What's pressed: an item has an element (with its buttons) only once it's pointed at,
// and a finger comes out of nowhere. So look what's there, and give it one.
function pressed(e) {
  const t = e.target, node = t.closest('.item, .generating');
  if (t.closest('.tools, .handle, [contenteditable], #zone-sheet') || (node && !node.dataset.id)) return t;
  if (t.closest('#zones') && spaceHeld) return t;
  const id = itemAt(toWorld(e.clientX, e.clientY));
  if (id && node?.dataset.id === id) return t;
  if (!id) {
    const z = !node && !spaceHeld && !t.closest('#zones') && zoneAt(e.clientX, e.clientY);
    if (!z) return t;
    pointZone(z);
    return document.elementFromPoint(e.clientX, e.clientY)?.closest('.zone-label, .zone-grip') || t;
  }
  point(id);
  const now = document.elementFromPoint(e.clientX, e.clientY), its = nodes.get(id);
  return its.contains(now) ? now : its;
}
// (Before anything else gets it: an item lies over the edges and names of zones.)
viewport.addEventListener('pointerdown', (e) => {
  if (touches.size && e.pointerType === 'touch') return;
  const target = pressed(e);
  if (target === e.target) return;
  if (e.target.closest('#zones')) e.stopPropagation();
  e._seen = true;
  // A button or timeline that just appeared: the press is for it.
  const grip = target.closest('.vid-bar, .zone-label, .zone-grip');
  if (grip) {
    grip.dispatchEvent(new PointerEvent('pointerdown', { pointerId: e.pointerId, pointerType: e.pointerType, isPrimary: e.isPrimary, button: e.button, buttons: e.buttons, clientX: e.clientX, clientY: e.clientY, bubbles: true, cancelable: true }));
    e.preventDefault();
  } else if (target.closest('button')) {
    e.preventDefault();
    document.addEventListener('pointerup', (u) => {
      if (u.pointerId === e.pointerId && Math.hypot(u.clientX - e.clientX, u.clientY - e.clientY) < 10) target.closest('button').click();
    }, { once: true });
  } else press(e, target);
}, true);
viewport.addEventListener('pointerdown', (e) => { if (!e._seen) press(e, e.target); });
function press(e, target) {
  if (e.pointerType === 'touch') {
    touches.set(e.pointerId, { x: e.clientX, y: e.clientY });
    if (touches.size >= 2) {
      // A second finger: pinch to zoom (and pan). Undo a move the first finger started.
      if (drag?.type === 'move' && drag.moved) {
        const it = items.get(drag.id), node = nodes.get(drag.id);
        if (it && node) { it.x = drag.ox; it.y = drag.oy; node.style.left = it.x + 'px'; node.style.top = it.y + 'px'; place(it); }
      }
      if (touches.size === 2) {
        cancelAnimationFrame(anim);
        const r = vpRect;
        drag = { type: 'pinch', start: pinchInfo(), view: { ...view }, left: r.left, top: r.top };
        viewport.classList.add('panning');
      }
      viewport.setPointerCapture(e.pointerId);
      e.preventDefault();
      return;
    }
  }
  if (target.closest('[contenteditable]')) return;
  if (editing) editing.blur();
  const node = target.closest('.item');

  if (!node || e.button === 1 || spaceHeld || locked) {
    if (e.button !== 0 && e.button !== 1) return;
    // Locked: tapping an item selects it (to see its tags), dragging pans.
    // Selecting waits for the finger to lift, so a scroll that starts on an
    // image doesn't select it (and restyle it) on the way.
    const tap = locked ? (node ? node.dataset.id : null) : undefined;
    if (!spaceHeld && tap === undefined) select(null);
    cancelAnimationFrame(anim);
    drag = { type: 'pan', sx: e.clientX, sy: e.clientY, ox: view.x, oy: view.y, tap };
    viewport.classList.add('panning');
  } else {
    if (e.button !== 0) return;
    const it = items.get(node.dataset.id);
    if (!it) return;
    select(it.id);
    const top = maxZ();
    let tops = 0;
    for (const i of items.values()) if ((i.z || 0) === top) tops++;
    const raised = (it.z || 0) < top || tops > 1;
    if (raised) { it.z = top + 1; node.style.zIndex = it.z; scene.changed(); }
    drag = {
      type: target.classList.contains('handle') ? 'resize' : 'move',
      id: it.id, sx: e.clientX, sy: e.clientY,
      ox: it.x, oy: it.y, ow: it.w, moved: false, raised,
    };
  }
  viewport.setPointerCapture(e.pointerId);
  e.preventDefault();
}

viewport.addEventListener('pointermove', (e) => {
  lastPointer = toWorld(e.clientX, e.clientY);
  if (touches.has(e.pointerId)) touches.set(e.pointerId, { x: e.clientX, y: e.clientY });
  if (!drag) return;
  if (drag.type === 'pinch') {
    if (touches.size < 2) return;
    const { start, view: v0, left, top } = drag, now = pinchInfo();
    const s = clamp(v0.s * now.d / start.d, ZOOM_MIN, ZOOM_MAX);
    // keep the board point that was between the fingers between them
    const wx = (start.mx - left - v0.x) / v0.s, wy = (start.my - top - v0.y) / v0.s;
    Object.assign(view, { s, x: now.mx - left - wx * s, y: now.my - top - wy * s });
    queueView();
    return;
  }
  const dx = e.clientX - drag.sx, dy = e.clientY - drag.sy;
  if (drag.type === 'pan') {
    if (!drag.moved && Math.hypot(dx, dy) >= 10) drag.moved = true;
    view.x = drag.ox + dx;
    view.y = drag.oy + dy;
    queueView();
    return;
  }
  if (!drag.moved && Math.hypot(dx, dy) < 3) return;
  if (!drag.moved) { drag.moved = true; if (drag.type === 'resize') draw(true); }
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
    if (it.kind === 'video') node.style.setProperty('--vw', it.w + 'px');
  }
  place(it);
});

function endDrag() {
  if (!drag) return;
  const d = drag;
  drag = null;
  viewport.classList.remove('panning');
  if (d.type === 'resize') queueDraw();
  if (pointerAt) setTimeout(pointed);
  if (d.type === 'pan' && d.tap !== undefined && !d.moved) select(d.tap);
  if (d.type === 'pan' || d.type === 'pinch') return;
  const it = items.get(d.id);
  if (!it) return;
  const patch = {};
  if (d.moved && d.type === 'move') Object.assign(patch, { x: it.x, y: it.y });
  if (d.moved && d.type === 'resize') patch.w = it.w;
  if (d.raised) patch.z = it.z;
  if (Object.keys(patch).length) save(it.id, patch);
  if (d.moved && d.type === 'move') recordPatch(it.id, 'Move', { x: d.ox, y: d.oy }, { x: it.x, y: it.y });
  if (d.moved && d.type === 'resize') recordPatch(it.id, 'Resize', { w: d.ow }, { w: it.w });
}
// Double-tap: browsers on phones don't send dblclick reliably, so spot two
// quick taps in the same place ourselves.
let lastTap = null, lastTouchDouble = 0;
function touchUp(e) {
  if (e.pointerType !== 'touch') { endDrag(); return; }
  const wasPinch = drag?.type === 'pinch';
  const d = drag;
  touches.delete(e.pointerId);
  if (wasPinch) {
    if (touches.size < 2) { drag = null; viewport.classList.remove('panning'); lastTap = null; }
    return;
  }
  const still = d && !d.moved && Math.hypot(e.clientX - d.sx, e.clientY - d.sy) < 10;
  endDrag();
  if (e.type !== 'pointerup' || !still) { lastTap = null; return; }
  const now = performance.now();
  if (lastTap && now - lastTap.t < 350 && Math.hypot(e.clientX - lastTap.x, e.clientY - lastTap.y) < 30) {
    lastTap = null;
    lastTouchDouble = now;
    doubleAt(e.clientX, e.clientY);
  } else {
    lastTap = { t: now, x: e.clientX, y: e.clientY };
  }
}
viewport.addEventListener('pointerup', touchUp);
viewport.addEventListener('pointercancel', touchUp);

// Double-click / double-tap: edit an item's text or caption, or add text on the board.
function doubleAt(clientX, clientY) {
  // (not the event's target: that's the viewport, which took the pointer when it was pressed)
  const there = document.elementFromPoint(clientX, clientY);
  if (!there || !viewport.contains(there)) return;
  const target = pressed({ target: there, clientX, clientY });
  if (locked || target.closest('[contenteditable], .tools')) return;
  const node = target.closest('.item');
  if (node) {
    const it = items.get(node.dataset.id);
    if (it) startEdit(node.querySelector(it.kind === 'text' ? '.text' : '.caption'), it.id);
  } else {
    const p = toWorld(clientX, clientY);
    newText({ x: p.x, y: p.y - 18 });
  }
}
viewport.addEventListener('dblclick', (e) => {
  if (performance.now() - lastTouchDouble < 600) return;   // already handled as a double-tap
  doubleAt(e.clientX, e.clientY);
});

async function save(id, patch) {
  try {
    const updated = await saving(id, () => api('PATCH', '/api/items/' + encodeURIComponent(id), patch));
    // Replace, don't merge: fields back at their default are left out of the reply.
    if (items.has(id)) upsert(updated);
  } catch (err) { toast('Couldn’t save that change: ' + err.message); }
}

// ---------- changes that can be undone ----------
// Every change made in this page is reported to undoLog with a way to reverse
// it. Undo/redo throw if the item is gone (e.g. removed by an AI assistant).

const DEFAULTS = { caption: '', font: 0, priority: 'default', tags: [] };

// Patch an item on the server and show the result (throws on failure).
async function applyPatch(id, patch) {
  const updated = await saving(id, () => api('PATCH', '/api/items/' + encodeURIComponent(id), patch));
  upsert(updated);   // replace, don't merge (see save)
  updateEmpty();
  return updated;
}

// The item's current values for the keys of `patch` (to undo it).
function valuesBefore(it, patch) {
  const before = {};
  for (const k of Object.keys(patch)) {
    const v = it[k];
    before[k] = v === undefined || v === null ? DEFAULTS[k] : Array.isArray(v) ? [...v] : v;
  }
  return before;
}

// Change an item right away, save it, and make it undoable.
// e.g. changeItem(id, 'Disable', { priority: 'disabled' })
function changeItem(id, label, patch) {
  const it = items.get(id);
  if (!it) return;
  const before = valuesBefore(it, patch);
  Object.assign(it, patch);
  upsert(it);
  save(id, patch);
  recordPatch(id, label, before, patch);
}

function recordPatch(id, label, before, after) {
  undoLog.record({ label, undo: () => applyPatch(id, before), redo: () => applyPatch(id, after) });
}

// Remove an item (its file goes to the board's .trash). Returns what's needed to restore it.
async function removeItem(id) {
  const gone = await api('DELETE', '/api/items/' + encodeURIComponent(id));
  all.delete(id);
  removeNode(id);
  return gone;   // { item, trashed }
}

async function restoreItem(gone) {
  const it = await api('POST', '/api/items/restore', { item: gone.item, trashed: gone.trashed });
  upsert(it);
  updateEmpty();
  return it;
}

// A new item was added: undo removes it, redo brings it back.
function recordAdded(it, label) {
  let gone;
  undoLog.record({
    label,
    undo: async () => { gone = await removeItem(it.id); },
    redo: async () => { await restoreItem(gone); },
  });
}

// ---------- editing text & captions ----------

function startEdit(target, id) {
  if (editing && editing !== target) editing.blur();
  editing = target;
  draw(true);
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
    queueDraw();
    const value = target.innerText.replace(/\n$/, '');
    if (id === null) return commitNewText(target, value);
    const it = items.get(id);
    if (!it) return;
    if (isCaption) {
      target.textContent = value.trim();
      if (value.trim() !== (it.caption || '')) {
        recordPatch(id, 'Edit caption', { caption: it.caption || '' }, { caption: value.trim() });
        it.caption = value.trim();
        scene.changed();
        save(id, { caption: value });
      }
    } else if (!value.trim()) {
      deleteItem(id);
    } else if (value !== it.text) {
      recordPatch(id, 'Edit text', { text: it.text }, { text: value });
      it.text = value;
      scene.changed();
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
    const it = await api('POST', '/api/texts', { text, x: Math.round(at.x), y: Math.round(at.y), w, page: currentPage });
    upsert(it);
    select(it.id);
    recordAdded(it, 'Add text');
  } catch (err) { toast(err.message); }
  updateEmpty();
}

function setFont(id, factor) {
  const it = items.get(id);
  if (!it) return;
  const before = { font: it.font || 0 };
  it.font = Math.round(clamp((it.font || 28) * factor, 10, 240));
  upsert(it);
  save(id, { font: it.font });
  recordPatch(id, 'Text size', before, { font: it.font });
}

async function deleteItem(id) {
  try {
    let gone = await removeItem(id);
    const still = (gone.item.also_on || []).map((p) => `“${board.pages.find((x) => x.id === p.page)?.name}”`);
    if (still.length) toast(`Removed from this page. Still on ${still.join(', ')}`);
    undoLog.record({
      label: 'Remove',
      undo: async () => { await restoreItem(gone); },
      redo: async () => { gone = await removeItem(id); },
    });
  } catch (err) { toast(err.message); }
}

// ---------- adding images, videos & links ----------

// (some systems don't know the type of a .mov)
const isMedia = (f) => /^image\//.test(f.type) || /^video\/(mp4|quicktime)$/.test(f.type) || /\.(mp4|m4v|mov)$/i.test(f.name || '');

const dropPoint = () => lastPointer || viewCenter();

async function uploadFiles(files, at) {
  const media = [...files].filter(isMedia);
  if (!media.length) return toast('Only images and videos can be added this way');
  let i = 0;
  for (const f of media) {
    const video = !f.type.startsWith('image/');
    const x = Math.round(at.x - (video ? 200 : 150) + i * 36), y = Math.round(at.y - 100 + i * 36);
    i++;
    if (f.size > 200 * 1024 * 1024) { toast(`${f.name} is too large (200 MB at most)`); continue; }
    if (f.size > 8e6) toast(`Adding ${f.name || 'it'}…`, 60000);
    try {
      const it = await api('POST', `/api/images?name=${encodeURIComponent(f.name || 'pasted')}&x=${x}&y=${y}&page=${encodeURIComponent(currentPage || '')}`, f);
      if (f.size > 8e6) $('#toast').classList.remove('show');
      upsert(it);
      select(it.id);
      recordAdded(it, video ? 'Add video' : 'Add image');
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
  toast('Adding…', 60000);
  const it = await api('POST', '/api/images/url', { url, x: Math.round(at.x - 150), y: Math.round(at.y - 100), page: currentPage });
  $('#toast').classList.remove('show');
  upsert(it);
  select(it.id);
  updateEmpty();
  recordAdded(it, it.kind === 'video' ? 'Add video' : 'Add image');
}

// Add a link as an image or video if it is one (or has a preview image), otherwise as text.
async function addLinkOrText(url, at) {
  try {
    await addFromUrl(url, at);
  } catch (err) {
    if (/not an image/.test(err.message)) {
      toast('No image or video found at that link, so it was added as text');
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
// ---------- generating images and videos (OpenRouter) ----------
// (the parts only for videos are in video.js)

const ASPECTS = ['1:1', '4:3', '3:4', '16:9', '9:16'];
const VIDEO_ASPECTS = ['16:9', '9:16', '1:1', '4:3', '3:4', '21:9'];
const gen = {
  mode: 'image',      // or 'video'
  kept: {},           // model and aspect of the other mode
  videoModels: null,  // like models, for videos
  resolution: null, duration: null, audio: null,   // for videos
  frameKey: null,     // the first frame the video's shape was matched to
  refs: [],           // attached images for the next generation (see refs.js)
  settings: null,     // { openrouter: { connected, hint, from_env, file, file_managed, file_error }, model, aspect_ratio }
  models: null,       // [{ id, name, description, aspect_ratios, created }]
  model: null,
  aspect: null,
  at: null,           // where to put the next image (board coordinates), or the view centre
};

const ratio = (a) => { const [w, h] = a.split(':').map(Number); return w / h; };
function nearestAspect(r) {
  return ASPECTS.reduce((best, a) => Math.abs(Math.log(ratio(a) / r)) < Math.abs(Math.log(ratio(best) / r)) ? a : best);
}
// "Google: Nano Banana 2 (Gemini 3.1 Flash Image)" -> ["Nano Banana 2 (Gemini 3.1 Flash Image)", "Google"]
function splitName(m) {
  const i = m.name.indexOf(': ');
  return i > 0 ? [m.name.slice(i + 2), m.name.slice(0, i)] : [m.name || m.id, m.id.split('/')[0]];
}
// "Nano Banana 2 (Gemini 3.1 Flash Image)" -> ["Nano Banana 2", "Gemini 3.1 Flash Image"]
function nameParts(name) {
  const m = name.match(/^(.*?)\s*\((.+)\)$/);
  return m ? [m[1], m[2]] : [name, ''];
}
const modelInfo = (id) => gen.models?.find((m) => m.id === id) || gen.videoModels?.find((m) => m.id === id);
const modeModels = () => (gen.mode === 'video' ? gen.videoModels : gen.models);

// "$0.04", "≈ $0.077", "from $0.011"
function priceLabel(p) {
  if (!p) return '';
  const n = p.per_image;
  const amount = n === 0 ? 'Free' : '$' + (n >= 1 ? n.toFixed(2) : String(Number(n.toPrecision(2))).replace(/^0(?=\.)/, '0'));
  return (p.varies ? 'from ' : p.estimated ? '≈ ' : '') + amount;
}
function priceHint(p) {
  if (!p) return 'Price unknown';
  const per = { token: 'per output token', megapixel: 'per megapixel', image: 'per image', request: 'per image' }[p.unit] || 'per ' + p.unit;
  if (p.varies) return `Price depends on size and quality; ${priceLabel(p).replace('from ', '')} for the smallest`;
  if (p.estimated) return `Billed ${per} ($${p.unit_cost}): about ${priceLabel(p).replace('≈ ', '')} for a typical 1-megapixel image`;
  return `${priceLabel(p)} per image`;
}
const modelLabel = (id) => { const m = modelInfo(id); return m ? nameParts(splitName(m)[0])[0] : (id || '').split('/').pop(); };

async function openGen(prefill = {}) {
  if (!gen.settings) {
    try { gen.settings = await request('GET', '/api/settings'); }
    catch (err) { return toast(err.message); }
  }
  if (!gen.settings.openrouter.connected) return signInModal(() => openGen(prefill));
  showLinkInput(false);
  $('#dock').hidden = true;
  $('#gen').hidden = false;
  gen.at = prefill.at || null;
  const mode = prefill.mode || gen.mode;
  if (mode !== gen.mode) {
    gen.kept[gen.mode] = { model: gen.model, aspect: gen.aspect };
    ({ model: gen.model = null, aspect: gen.aspect = null } = gen.kept[mode] || {});
    renumberRefs(() => { gen.mode = mode; });
    $('#gen-menu').hidden = true;
  }
  if (prefill.prompt) $('#gen-prompt').value = prefill.prompt;
  if (prefill.refs) gen.refs = prefill.refs.slice();   // attached images (see refs.js)
  const last = mode === 'video' ? gen.settings.video || {} : gen.settings;
  gen.model = prefill.model || gen.model || last.model;
  gen.aspect = prefill.aspect || gen.aspect || last.aspect_ratio || (mode === 'video' ? '16:9' : '1:1');
  if (mode === 'video') {
    gen.resolution = prefill.resolution || gen.resolution || last.resolution || '720p';
    gen.duration = prefill.duration || gen.duration || last.duration || 5;
    gen.audio = prefill.audio ?? gen.audio ?? last.audio ?? true;
    // Keep the shape asked for, even if the first frame's is different.
    if (prefill.aspect) gen.frameKey = startKey();
  }
  growPrompt();
  $('#gen-prompt').focus();
  $('#gen-prompt').select();
  renderGenControls();
  const known = () => modeModels().some((m) => m.id === gen.model);
  if (modeModels()) {
    if (!known()) { gen.model = defaultModel(); renderGenControls(); }
  } else {
    try {
      if (mode === 'video') {
        gen.videoModels = (await request('GET', '/api/videos/models')).map((m) => ({ ...m, video: true, min_references: 0 }));
      } else {
        gen.models = await request('GET', '/api/images/models');
      }
      if (gen.mode !== mode) return;   // switched meanwhile
      if (!known()) gen.model = defaultModel();
      renderGenControls();
    } catch (err) {
      if (gen.mode !== mode) return;
      $('#gen-model .chip-label').textContent = 'Models unavailable';
      toast(err.message);
    }
  }
}

function defaultModel() {
  if (gen.mode === 'video') return gen.videoModels[0]?.id || null;   // (the server puts its pick first)
  const preferred = ['google/gemini-3.1-flash-image', 'openai/gpt-image-2', 'bytedance-seed/seedream-5-0-lite'];
  return preferred.find((id) => modelInfo(id)) || gen.models?.[0]?.id || null;
}

function closeGen() {
  $('#gen').hidden = true;
  $('#gen-menu').hidden = true;
  $('#dock').hidden = false;
  gen.at = null;
}

function growPrompt() {
  const t = $('#gen-prompt');
  t.style.height = 'auto';
  t.style.height = Math.min(t.scrollHeight, 180) + 'px';
}

// The aspect ratios the chosen model takes (all of ours, if it doesn't say).
function aspectsFor(id) {
  const m = modelInfo(id);
  const ours = gen.mode === 'video' ? VIDEO_ASPECTS : ASPECTS;
  if (!m) return ours;
  if (!m.aspect_ratios.length) return [];
  return ours.filter((a) => m.aspect_ratios.includes(a));
}

function renderGenControls() {
  $('#gen-model .chip-label').textContent = modeModels() ? modelLabel(gen.model) : 'Loading models…';
  const cur = modelInfo(gen.model);
  $('#gen-model .chip-price').textContent = cur?.price ? priceLabel(cur.price) : '';
  $('#gen-model .chip-price').title = cur && !cur.video ? priceHint(cur.price) : '';
  $('#gen-model').title = gen.model ? `Model: ${gen.model}` : 'Choose a model';
  const allowed = aspectsFor(gen.model);
  if (allowed.length && !allowed.includes(gen.aspect)) gen.aspect = gen.mode === 'image' && allowed.includes('1:1') ? '1:1' : allowed[0];
  hooks.genControls.forEach((f) => f());
  const box = $('#gen-aspects');
  box.replaceChildren();
  for (const a of allowed) {
    const b = el('button', 'aspect' + (a === gen.aspect ? ' on' : ''));
    b.type = 'button';
    b.title = a;
    const r = ratio(a);
    const shape = el('i');
    shape.style.width = Math.round(r >= 1 ? 16 : 16 * r) + 'px';
    shape.style.height = Math.round(r >= 1 ? 16 / r : 16) + 'px';
    b.append(shape);
    b.onclick = () => { gen.aspect = a; renderGenControls(); $('#gen-prompt').focus(); };
    box.append(b);
  }
  const s = gen.settings?.openrouter;
  $('#gen-key-hint').textContent = s?.from_env ? 'Key from OPENROUTER_API_KEY' : `OpenRouter key ${s?.hint || ''}`;
  $('#gen-key').hidden = !!s?.from_env;
  if (s && !s.connected) { $('#gen-key-hint').textContent = 'OpenRouter isn’t connected'; }
  $('#gen-key').textContent = s?.connected ? 'Change key' : 'Sign in';
}

// model picker
let menuIndex = 0;
let menuRows = [];   // the models shown, in order

function openMenu() {
  if (!modeModels()) return;
  $('#gen-menu').hidden = false;
  $('#gen-search').value = '';
  renderMenu();
  menuIndex = Math.max(0, menuRows.findIndex((m) => m.id === gen.model));
  markActive(true);
  $('#gen-search').focus();
}
function closeMenu() {
  $('#gen-menu').hidden = true;
  $('#gen-prompt').focus();
}
// Models matching the search, grouped by provider (A–Z), newest first in each.
function menuMatches() {
  const q = $('#gen-search').value.trim().toLowerCase().split(/\s+/).filter(Boolean);
  const found = modeModels().filter((m) => {
    const hay = (m.name + ' ' + m.id).toLowerCase();
    return q.every((w) => hay.includes(w));
  });
  return found
    .map((m) => ({ m, by: splitName(m)[1] }))
    .sort((a, b) => a.by.localeCompare(b.by) || b.m.created - a.m.created)
    .map(({ m }) => m);
}
function renderMenu() {
  const list = $('#gen-list');
  list.replaceChildren();
  list.scrollTop = 0;
  menuRows = menuMatches();
  if (!menuRows.length) list.append(el('div', 'menu-empty', 'No models match'));
  let group = null;
  menuRows.forEach((m, i) => {
    const [full, by] = splitName(m);
    if (by !== group) {
      group = by;
      list.append(el('div', 'menu-group', by));
    }
    const [name, detail] = nameParts(full);
    const row = el('button', 'menu-item' + (m.id === gen.model ? ' selected' : ''));
    row.type = 'button';
    row.dataset.i = i;
    row.title = m.video ? videoModelHint(m) : m.description || m.id;
    const label = el('span', 'mi-name', name);
    if (detail) label.append(el('small', '', detail));
    const price = el('span', 'mi-price', m.video ? videoRateLabel(m) : priceLabel(m.price));
    price.title = m.video ? videoRateHint(m) : priceHint(m.price);
    row.append(label);
    // Models that can work from reference images
    if (m.max_references) {
      const r = el('span', 'mi-refs');
      r.innerHTML = icon('image', 13);
      r.title = m.min_references
        ? `Edits images: needs ${m.min_references}${m.max_references > m.min_references ? `–${m.max_references}` : ''} reference image${m.max_references === 1 ? '' : 's'}`
        : `Takes up to ${m.max_references} reference image${m.max_references === 1 ? '' : 's'}`;
      row.append(r);
    }
    row.append(price);
    if (m.id === gen.model) row.insertAdjacentHTML('beforeend', icon('check', 16));
    row.onclick = () => pickModel(m.id);
    row.onpointermove = () => { if (menuIndex !== i) { menuIndex = i; markActive(false); } };
    list.append(row);
  });
}
// Highlight the keyboard row, and scroll the list (only the list) to show it.
function markActive(center) {
  const list = $('#gen-list');
  for (const r of list.querySelectorAll('.menu-item.active')) r.classList.remove('active');
  const row = list.querySelector(`.menu-item[data-i="${menuIndex}"]`);
  if (!row) return;
  row.classList.add('active');
  const top = row.offsetTop, bottom = top + row.offsetHeight;
  const header = 34;   // room for the sticky provider heading
  if (center) list.scrollTop = top - list.clientHeight / 2 + row.offsetHeight / 2;
  else if (top - header < list.scrollTop) list.scrollTop = top - header;
  else if (bottom > list.scrollTop + list.clientHeight) list.scrollTop = bottom - list.clientHeight + 8;
}
function pickModel(id) {
  gen.model = id;
  renderGenControls();
  closeMenu();
}
$('#gen-model').onclick = () => ($('#gen-menu').hidden ? openMenu() : closeMenu());
$('#gen-search').oninput = () => { menuIndex = 0; renderMenu(); markActive(false); };
$('#gen-search').addEventListener('keydown', (e) => {
  if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
    e.preventDefault();
    menuIndex = clamp(menuIndex + (e.key === 'ArrowDown' ? 1 : -1), 0, menuRows.length - 1);
    markActive(false);
  } else if (e.key === 'Enter') {
    e.preventDefault();
    const m = menuRows[menuIndex];
    if (m) pickModel(m.id);
  } else if (e.key === 'Escape') {
    e.preventDefault(); e.stopPropagation();
    closeMenu();
  }
});
document.addEventListener('pointerdown', (e) => {
  if (!$('#gen-menu').hidden && !e.target.closest('#gen-menu, #gen-model')) $('#gen-menu').hidden = true;
});
$('#gen-key').onclick = () => { $('#gen-menu').hidden = true; signInModal(() => openGen()); };

$('#add-gen').onclick = () => openGen();
$('#gen-close').onclick = closeGen;
$('#gen-prompt').addEventListener('input', growPrompt);
$('#gen-prompt').addEventListener('keydown', (e) => {
  if (atMenuKey(e)) return;   // picking an image after typing @ (refs.js)
  if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
    e.preventDefault();
    $('#gen').requestSubmit();
  } else if (e.key === 'Escape') {
    e.preventDefault();
    closeGen();
  }
});
$('#gen').onsubmit = (e) => {
  e.preventDefault();
  const prompt = $('#gen-prompt').value.trim();
  if (!prompt) return $('#gen-prompt').focus();
  if (!gen.model) return toast('Choose a model first');
  const aspect = aspectsFor(gen.model).length ? gen.aspect : null;
  const job = { prompt, model: gen.model, aspect, refs: gen.refs.slice(), at: gen.at || viewCenter() };
  if (gen.mode === 'video') {
    // Started without these fitting the model, it would only be refused.
    const m = modelInfo(gen.model);
    if (!m) return toast('The models are still loading');
    const wrong = refsProblem();
    if (wrong) return toast(wrong);
    generateVideo({ ...job, resolution: gen.resolution, duration: gen.duration, audio: gen.audio });
  } else {
    generateInPlace(job);
  }
  gen.refs = [];
  closeGen();
};

// A reference image as the server takes it.
const refInput = (r) => ({ item: r.item });

// A picture or video that isn't there yet, drawn on the board.
function placeholder({ x, y, w, h }, prompt, label) {
  const ph = el('div', 'generating');
  Object.assign(ph.style, { left: x + 'px', top: y + 'px', width: w + 'px', height: h + 'px', zIndex: maxZ() + 1 });
  const meta = el('div', 'g-meta');
  const text = el('span', '', label);
  meta.append(el('span', 'spin'), text);
  ph.append(el('div', 'g-prompt', prompt), meta);
  world.append(ph);
  return { ph, meta, text };
}

function failPlaceholder(ph, meta, label, message, { retry, edit, dismiss }) {
  ph.classList.add('failed');
  meta.replaceChildren(el('span', '', label));
  const actions = el('div', 'g-actions');
  actions.append(button('Try again', 'sm', retry), button('Edit prompt', 'sm', edit), button('Dismiss', 'sm', dismiss));
  ph.append(el('div', 'g-error', message.charAt(0).toUpperCase() + message.slice(1)), actions);
  for (const b of actions.children) b.onpointerdown = (e) => e.stopPropagation();
}

// Put a placeholder on the board right away, and swap in the picture when it's ready.
function generateInPlace(job) {
  const w = 320;
  const h = Math.round(w / (job.aspect ? ratio(job.aspect) : 1));
  // Several at once: step each new one down and to the right.
  const n = world.querySelectorAll('.generating').length;
  const x = Math.round(job.at.x - w / 2 + n * 28);
  const y = Math.round(job.at.y - h / 2 + n * 28);

  const { ph, meta } = placeholder({ x, y, w, h }, job.prompt, `Generating with ${modelLabel(job.model)}`);
  updateEmpty();

  const forBoard = board.path;
  // Not through api(): it can take a minute, and syncing shouldn't wait for it.
  const references = (job.refs || []).map(refInput);
  request('POST', '/api/images/generate', { prompt: job.prompt, model: job.model, aspect_ratio: job.aspect, references, x, y, w, page: currentPage })
    .then((it) => {
      ph.remove();
      // (if another board was opened meanwhile, the image was saved to the one it was made for)
      if (board?.path === forBoard) { upsert(it); select(it.id); recordAdded(it, 'Generate image'); }
      updateEmpty();
    })
    .catch((err) => {
      const at = { x: x + w / 2, y: y + h / 2 };
      failPlaceholder(ph, meta, modelLabel(job.model), err.message, {
        retry: () => { ph.remove(); generateInPlace({ ...job, at }); },
        edit: () => { ph.remove(); updateEmpty(); openGen({ ...job, mode: 'image', at }); },
        dismiss: () => { ph.remove(); updateEmpty(); },
      });
      if (/API key/i.test(err.message)) gen.settings = null;   // re-check next time
    });
}

// `then` runs after a key is saved; `back` when the dialog is left (cancel, remove).
// The key is either pasted (the app saves it to its own key file) or read
// from a file the user already has.
function keyModal(then, back) {
  const s = gen.settings?.openrouter;
  const ownFile = s?.file && !s.file_managed ? s.file : '';
  let mode = ownFile ? 'file' : 'key';
  modal((box, close) => {
    const form = el('form');
    const input = el('input', 'field');
    input.autocomplete = 'off';
    input.spellcheck = false;
    const help = el('p', 'key-help');
    const toggle = el('button', 'link-btn');
    toggle.type = 'button';

    const showMode = () => {
      input.value = mode === 'file' ? ownFile : '';
      input.type = mode === 'file' ? 'text' : 'password';
      input.placeholder = mode === 'file' ? '~/.secrets/openrouter' : 'sk-or-…';
      help.replaceChildren();
      if (mode === 'file') {
        help.append('A text file with your OpenRouter key in it. Moodboard reads the key from that file each time and doesn’t copy it anywhere.');
        toggle.textContent = 'Paste the key instead';
      } else {
        const a = el('a', '', 'openrouter.ai/keys');
        a.href = 'https://openrouter.ai/keys';
        a.target = '_blank';
        a.rel = 'noopener';
        help.append('Create one at ', a, '. It’s saved in its own file in Moodboard’s settings folder, readable only by you. What you generate is billed to your OpenRouter account.');
        toggle.textContent = 'Use a key file instead';
      }
      input.focus();
    };
    toggle.onclick = () => { mode = mode === 'file' ? 'key' : 'file'; showMode(); };

    const foot = el('div', 'modal-foot');
    foot.append(toggle);
    const save = button(s?.connected ? 'Save' : 'Connect', 'dark', null, 'submit');
    foot.append(el('span', 'grow'), button('Cancel', 'ghost', () => { close(); back?.(); }), save);
    form.append(input, help, foot);
    form.onsubmit = async (e) => {
      e.preventDefault();
      const value = input.value.trim();
      if (!value) return input.focus();
      save.disabled = true;
      save.textContent = 'Checking…';
      try {
        gen.settings = await request('PUT', '/api/settings/openrouter', mode === 'file' ? { file: value } : { key: value });
        close();
        then?.();
      } catch (err) {
        toast(err.message.charAt(0).toUpperCase() + err.message.slice(1));
        save.disabled = false;
        save.textContent = s?.connected ? 'Save' : 'Connect';
        input.select();
      }
    };
    box.append(
      el('h2', 'modal-title', 'OpenRouter key'),
      el('p', 'modal-sub', s?.connected || s?.file
        ? 'Paste a new key, or choose a file that holds one. It’s checked with OpenRouter before it’s saved.'
        : 'Moodboard generates images and videos with OpenRouter, which offers models from Google, OpenAI, Black Forest Labs and others. Add your OpenRouter API key to start.'),
      form,
    );
    showMode();
    setTimeout(() => input.focus(), 30);
  }, '', back);
}

$('#back-btn').onclick = async () => {
  if (editing) editing.blur();
  await api('POST', '/api/close').catch(() => {});
  showHome();
};

// paste
document.addEventListener('paste', (e) => {
  if (!board || isTyping(e) || !$('#modal-root').hidden) return;
  if (locked) return toast('Unlock to add things', 1600);
  const at = dropPoint();
  const files = [...e.clipboardData.files].filter(isMedia);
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
  if (!board || locked) return;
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
  if (locked) return toast('Unlock to add things', 1600);
  dragDepth = 0;
  overlay.hidden = true;
  const dt = e.dataTransfer;
  // (dropped on the generate panel: put it where it can be seen)
  const at = e.target.closest?.('#gen') ? viewCenter() : toWorld(e.clientX, e.clientY);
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
    animateTo(zoomTarget(vpRect.width / 2, vpRect.height / 2, ZOOM_DEFAULT));
  } else if (e.shiftKey && e.code === 'Digit1') {
    e.preventDefault(); fit();
  } else if (locked && ['Delete', 'Backspace', 'Enter'].includes(e.key)) {
    // read-only
  } else if ((e.key === 'Delete' || e.key === 'Backspace') && selectedId) {
    e.preventDefault(); deleteItem(selectedId);
  } else if (e.key === 'Escape') {
    select(null);
  } else if (e.key === 'Enter' && selectedId) {
    e.preventDefault();
    const it = items.get(selectedId);
    if (!nodes.has(selectedId)) drawItem(selectedId);
    startEdit(nodes.get(selectedId).querySelector(it.kind === 'text' ? '.text' : '.caption'), it.id);
  }
});
document.addEventListener('keyup', (e) => {
  if (e.code === 'Space') { spaceHeld = false; viewport.classList.remove('space'); }
});
window.addEventListener('blur', () => { spaceHeld = false; viewport.classList.remove('space'); });

// ---------- keep in sync ----------
// The board is shared: an AI assistant (MCP), scripts (REST API), other tabs and
// the folder itself can change it while you work. The server keeps a revision
// number that changes on every edit; the page keeps a request open that the
// server answers as soon as it changes (long polling), then redraws.
// Updates never pause. Only items you're busy with right now (dragging,
// editing, or a change of yours still being saved) are left alone until done.

let lastRev = null;
const savingIds = new Map();   // item id -> number of our saves in flight

// Run `fn` (a save of item `id`) and protect that item from updates meanwhile.
async function saving(id, fn) {
  savingIds.set(id, (savingIds.get(id) || 0) + 1);
  try { return await fn(); }
  finally {
    const n = savingIds.get(id) - 1;
    if (n > 0) savingIds.set(id, n); else savingIds.delete(id);
  }
}

// Items the user is busy with: don't overwrite or remove them from outside.
function busyIds() {
  const ids = new Set(savingIds.keys());
  if (drag?.id) ids.add(drag.id);
  const ed = editing?.closest?.('.item')?.dataset.id;
  if (ed) ids.add(ed);
  for (const f of hooks.busy) for (const id of f()) ids.add(id);
  return ids;
}

async function applySync(r) {
  if (r.rev === lastRev) return;
  if (!r.open) {
    lastRev = r.rev;
    showHome();
    return;
  }
  if (!board) {
    const b = await api('GET', '/api/board');
    lastRev = b.rev;
    return showBoard(b);
  }
  await catchUp();
}

// Get what changed since what we have, and show it. False if another board turned out to be open.
async function catchUp() {
  const b = await api('GET', '/api/board?since=' + boardRev);
  if (board.path !== b.path) {
    lastRev = b.rev;
    showBoard(b.removed ? await api('GET', '/api/board') : b);
    return false;
  }
  if (b.rev < boardRev) return true;   // overtaken by a later one
  lastRev = b.rev;
  reconcile(b);
  return true;
}

// The app was updated while this page was open: load the new UI, as soon as
// that doesn't take away something the user is in the middle of.
let uiVersion = null, saidUpdated = false;
function checkVersion(now) {
  uiVersion ??= now;
  if (!now || now === uiVersion) return;
  const busy = editing || busyIds().size || !$('#modal-root').hidden
    || (!$('#gen').hidden && ($('#gen-prompt').value.trim() || gen.refs.length))
    || (!$('#link-form').hidden && $('#link-input').value)
    || [...world.querySelectorAll('.generating')].some((n) => !isJobNode(n))   // images being made, or failed
    || [...document.querySelectorAll('video')].some((v) => !v.paused);
  if (!busy) return location.reload();
  if (!saidUpdated) toast('Moodboard was updated. This page reloads when you’re done here.', 6000);
  saidUpdated = true;
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
(async function syncLoop() {
  await scriptsReady;
  if (!scene) return;
  for (;;) {
    try {
      // In a background tab, check now and then instead of holding a
      // connection open (browsers allow only a few per server).
      const wait = lastRev !== null && !document.hidden;
      const r = await request('POST', '/api/sync' + (wait ? '?wait=' + lastRev : ''));
      await applySync(r);
      for (const f of hooks.synced) f(r);
      checkVersion(r.ui);
      if (!wait) await sleep(document.hidden ? 3000 : 300);
    } catch {
      await sleep(2000);   // server restarting or offline: try again shortly
    }
  }
})();

function reconcile(b) {
  board.name = b.name;
  board.tags = b.tags;
  board.zones = keepBusyZones(b.zones);
  board.pages = b.pages;
  board.jobs = b.jobs || [];
  $('#board-name').textContent = b.name;
  const busy = busyIds();
  let gone = b.removed;
  if (!gone) {   // all of it, not just what changed
    const now = new Set(b.items.map((i) => i.id));
    gone = [...all.keys()].filter((id) => !now.has(id));
  }
  const left = [...gone, ...b.items.map((i) => i.id)].filter((id) => busy.has(id));
  for (const id of gone) {
    if (busy.has(id)) continue;
    all.delete(id);
    if (items.has(id)) removeNode(id);
  }
  // The page we're on was deleted (e.g. by an assistant): go to the first one.
  const pageGone = !b.pages.some((p) => p.id === currentPage);
  for (const it of b.items) if (!busy.has(it.id)) { if (pageGone) all.set(it.id, it); else upsert(it); }
  // Changes to what the user is busy with are asked for again when that's done.
  if (left.length) afterBusy(left); else boardRev = b.rev;
  if (pageGone) {
    currentPage = pickPage(b);
    renderPage();
    for (const f of hooks.pageShown) f(board);
  } else {
    renderJobs();
    updateEmpty();
  }
  for (const f of hooks.boardShown) f(board);
}

let busyTimer = 0;
function afterBusy(ids) {
  clearInterval(busyTimer);
  busyTimer = setInterval(() => {
    const busy = busyIds();
    if (board && ids.some((id) => busy.has(id))) return;
    clearInterval(busyTimer);
    if (board) catchUp().catch(() => {});
  }, 250);
}


// ---------- start ----------

setLocked(locked);

// The board is drawn through WebGPU, and by nothing else.
function sayNoGpu() {
  const box = el('div', 'no-gpu');
  box.append(el('h1', '', 'Moodboard can’t draw here'), el('p', '', window.isSecureContext
    ? 'It needs WebGPU, which this browser doesn’t have or has turned off. Chrome and Edge have it from version 113, Safari from version 26.'
    : 'It needs WebGPU, which browsers only allow on https:// addresses and on localhost. This one is ' + location.origin + '. With Tailscale, “tailscale serve --bg ' + (location.port || 80) + '” on the computer it runs on gives it an https:// address.'));
  document.body.replaceChildren(box);
}

(async () => {
  await scriptsReady;
  if (!scene) return sayNoGpu();
  try {
    const st = await api('GET', '/api/state');
    HOME = st.home || '';
    if (st.board) showBoard(st.board);
    else showHome();
  } catch (err) {
    document.body.textContent = 'Couldn’t reach Moodboard. Is the app still running? (' + err.message + ')';
  }
})();
