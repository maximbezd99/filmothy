// Following changes made elsewhere (assistants, scripts, other tabs, the folder). They're never paused: only
// the items the user is busy with are left alone until that's done.

import { api, onBoard, request, sleep } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { state } from '../core/state.js';
import { toast } from '../ui/dom.js';
import { modalOpen } from '../ui/modal.js';
import { removeNode, updateEmpty, upsert } from './draw.js';
import { followScreen, screenNow } from './looking.js';
import { nameBoard, pickPage, renderPage } from './open.js';

let lastRev = null;            // the board's revision, when it was last asked for
const savingIds = new Map();   // item id -> number of our saves in flight

export const isSaving = (id) => savingIds.has(id);

export async function saving(id, fn) {
  savingIds.set(id, (savingIds.get(id) || 0) + 1);
  try { return await fn(); }
  finally {
    const n = savingIds.get(id) - 1;
    if (n > 0) savingIds.set(id, n); else savingIds.delete(id);
  }
}

function busyIds() {
  const edited = state.editing?.closest?.('.item')?.dataset.id;
  const ids = [...savingIds.keys(), state.drag?.id, edited, ...hooks.busy.flatMap((f) => f())];
  return new Set(ids.filter(Boolean));
}

const tab = Math.random().toString(36).slice(2);
let waiting = null;   // stops the request that's waiting for news

const syncUrl = (more) => '/api/sync?' + new URLSearchParams({ tab, ...more });

export async function syncLoop() {
  followScreen((screen) => request('POST', syncUrl(), screen));
  hooks.boardOpened.push(() => { lastRev = state.boardRev; waiting?.abort(); });
  for (;;) {
    const shown = state.board, since = shown ? lastRev : libraryRev;
    // In a background tab, ask now and then: browsers allow only a few open requests per server.
    const wait = since !== null && !document.hidden;
    waiting = new AbortController();
    try {
      const r = await request('POST', syncUrl(wait ? { wait: since } : {}), screenNow(), waiting);
      if (state.board !== shown) continue;
      if (shown) await applySync(r); else applyToHome(r);
      for (const f of hooks.synced) f(r);
      checkVersion(r.ui);
      if (!wait) await sleep(document.hidden ? 3000 : 300);
    } catch (err) {
      if (waiting.signal.aborted) continue;
      if (err.status === 401) reloadWhenDone('You’re no longer signed in. This page asks you to once you’re done here.');
      console.debug('Sync:', err);
      await sleep(2000);
    }
  }
}

let libraryRev = null;
// No board is shown any more.
export function followLibrary() {
  libraryRev = null;
  waiting?.abort();
}

function applyToHome(r) {
  if (r.rev === libraryRev) return;
  libraryRev = r.rev;
  for (const f of hooks.boardsChanged) f();
}

async function applySync(r) {
  if (!r.name) {
    for (const f of hooks.boardGone) f(state.board.name);
    return;
  }
  if (r.rev !== lastRev) await catchUp();
}

// -> false if another board is shown by now, or none
export async function catchUp() {
  const shown = state.board;
  const b = await api('GET', onBoard('?since=' + state.boardRev));
  if (state.board !== shown) return false;
  if (b.rev < state.boardRev) return true;   // overtaken by a later one
  lastRev = b.rev;
  reconcile(b);
  return true;
}

function reconcile(b) {
  for (const f of hooks.received) f(b);
  const { tags, zones, styles, pages, jobs = [] } = b;
  Object.assign(state.board, { tags, zones, styles, pages, jobs });
  nameBoard(b);
  const busy = busyIds();
  const gone = b.removed || missing(b.items), changed = b.items.map((i) => i.id);
  for (const id of gone) {
    if (busy.has(id)) continue;
    state.all.delete(id);
    if (state.items.has(id)) removeNode(id);
  }
  const pageGone = !pages.some((p) => p.id === state.currentPage);
  for (const it of b.items) if (!busy.has(it.id)) { if (pageGone) state.all.set(it.id, it); else upsert(it); }
  const left = [...gone, ...changed].filter((id) => busy.has(id));
  if (left.length) askAgain(left); else state.boardRev = b.rev;
  if (pageGone) {
    state.currentPage = pickPage(b);
    renderPage();
    for (const f of hooks.pageShown) f(state.board);
  } else updateEmpty();
  for (const f of hooks.boardShown) f(state.board);
}

function missing(items) {
  const now = new Set(items.map((i) => i.id));
  return [...state.all.keys()].filter((id) => !now.has(id));
}

let busyTimer = 0;
function askAgain(ids) {
  clearInterval(busyTimer);
  busyTimer = setInterval(() => {
    const busy = busyIds();
    if (state.board && ids.some((id) => busy.has(id))) return;
    clearInterval(busyTimer);
    if (state.board) catchUp().catch((err) => console.debug('Catching up:', err));
  }, 250);
}

// The app was updated while this page was open: load the new UI, as soon as nothing is lost by that.
let uiVersion = null, saidWhy = false;
function checkVersion(now) {
  uiVersion ??= now;
  if (now && now !== uiVersion) reloadWhenDone('Filmothy was updated. This page reloads when you’re done here.');
}

function reloadWhenDone(why) {
  const busy = state.editing || busyIds().size || modalOpen() || hooks.unfinished.some((f) => f())
    || [...document.querySelectorAll('video')].some((v) => !v.paused);
  if (!busy) return location.reload();
  if (!saidWhy) toast(why, 6000);
  saidWhy = true;
}
