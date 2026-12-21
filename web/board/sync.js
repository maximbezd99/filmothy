// The board is shared: an AI assistant (MCP), scripts (REST API), other tabs and
// the folder itself can change it while you work. The server keeps a revision
// number that changes on every edit; the page keeps a request open that the
// server answers as soon as it changes (long polling), then redraws.
// Updates never pause. Only items you're busy with right now (dragging,
// editing, or a change of yours still being saved) are left alone until done.

import { api, request, sleep } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { gen, state } from '../core/state.js';
import { isJobNode, renderJobs } from '../generate/video.js';
import { showHome } from '../home/home.js';
import { keepBusyZones } from '../organize/zones.js';
import { $, toast, world } from '../ui/dom.js';
import { removeNode, updateEmpty, upsert } from './draw.js';
import { pickPage, renderPage, showBoard } from './open.js';

let lastRev = null;
const savingIds = new Map();   // item id -> number of our saves in flight

// Run `fn` (a save of item `id`) and protect that item from updates meanwhile.
export async function saving(id, fn) {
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
  if (state.drag?.id) ids.add(state.drag.id);
  const ed = state.editing?.closest?.('.item')?.dataset.id;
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
  if (!state.board) {
    const b = await api('GET', '/api/board');
    lastRev = b.rev;
    return showBoard(b);
  }
  await catchUp();
}

// Get what changed since what we have, and show it. False if another board turned out to be open.
export async function catchUp() {
  const b = await api('GET', '/api/board?since=' + state.boardRev);
  if (state.board.path !== b.path) {
    lastRev = b.rev;
    showBoard(b.removed ? await api('GET', '/api/board') : b);
    return false;
  }
  if (b.rev < state.boardRev) return true;   // overtaken by a later one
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
  const busy = state.editing || busyIds().size || !$('#modal-root').hidden
    || (!$('#gen').hidden && ($('#gen-prompt').value.trim() || gen.refs.length))
    || (!$('#link-form').hidden && $('#link-input').value)
    || [...world.querySelectorAll('.generating')].some((n) => !isJobNode(n))   // images being made, or failed
    || [...document.querySelectorAll('video')].some((v) => !v.paused);
  if (!busy) return location.reload();
  if (!saidUpdated) toast('Moodboard was updated. This page reloads when you’re done here.', 6000);
  saidUpdated = true;
}

// Follows the server's changes, for as long as the page is open.
export async function syncLoop() {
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
}

function reconcile(b) {
  state.board.name = b.name;
  state.board.tags = b.tags;
  state.board.zones = keepBusyZones(b.zones);
  state.board.pages = b.pages;
  state.board.jobs = b.jobs || [];
  $('#board-name').textContent = b.name;
  const busy = busyIds();
  let gone = b.removed;
  if (!gone) {   // all of it, not just what changed
    const now = new Set(b.items.map((i) => i.id));
    gone = [...state.all.keys()].filter((id) => !now.has(id));
  }
  const left = [...gone, ...b.items.map((i) => i.id)].filter((id) => busy.has(id));
  for (const id of gone) {
    if (busy.has(id)) continue;
    state.all.delete(id);
    if (state.items.has(id)) removeNode(id);
  }
  // The page we're on was deleted (e.g. by an assistant): go to the first one.
  const pageGone = !b.pages.some((p) => p.id === state.currentPage);
  for (const it of b.items) if (!busy.has(it.id)) { if (pageGone) state.all.set(it.id, it); else upsert(it); }
  // Changes to what the user is busy with are asked for again when that's done.
  if (left.length) afterBusy(left); else state.boardRev = b.rev;
  if (pageGone) {
    state.currentPage = pickPage(b);
    renderPage();
    for (const f of hooks.pageShown) f(state.board);
  } else {
    renderJobs();
    updateEmpty();
  }
  for (const f of hooks.boardShown) f(state.board);
}

let busyTimer = 0;
function afterBusy(ids) {
  clearInterval(busyTimer);
  busyTimer = setInterval(() => {
    const busy = busyIds();
    if (state.board && ids.some((id) => busy.has(id))) return;
    clearInterval(busyTimer);
    if (state.board) catchUp().catch(() => {});
  }, 250);
}
