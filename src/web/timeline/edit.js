// A timeline's edits, undos and redos run one at a time, so that each sees what the one before it left.
// Each edit has a key of its own, which lets it be sent again without being made twice.

import { api, retried, unreached } from '../core/api.js';
import { state } from '../core/state.js';
import { undoLog } from '../core/undo.js';
import { upsert } from '../board/draw.js';
import { saving } from '../board/sync.js';
import { toast } from '../ui/dom.js';
import { editUrl, timelineUrl } from './api.js';

const queues = new Map();   // timeline id -> the last of its steps

function inTurn(id, fn) {
  const run = (queues.get(id) || Promise.resolve()).then(fn);
  const last = run.catch(() => {});
  queues.set(id, last);
  last.then(() => { if (queues.get(id) === last) queues.delete(id); });
  return run;
}

const status = new Map();   // timeline id -> { waiting, failing }
const watchers = [];

export const onStatus = (fn) => watchers.push(fn);
const statusOf = (id) => status.get(id) || { waiting: 0, failing: false };

function note(id, change) {
  const s = { ...statusOf(id), ...change(statusOf(id)) };
  if (s.waiting) status.set(id, s); else status.delete(id);
  for (const f of watchers) f(id, statusOf(id));
}

// crypto.randomUUID only exists on https and localhost.
const newKey = () => [...crypto.getRandomValues(new Uint32Array(4))].map((n) => n.toString(36)).join('-');

// Sets `seen.again` if it had to be sent again.
async function send(id, method, url, body, seen = {}) {
  try {
    return await retried(method, url, body, { onRetry: () => { seen.again = true; note(id, () => ({ failing: true })); } });
  } finally {
    if (seen.again) note(id, () => ({ failing: false }));
  }
}

const why = (err) => (unreached(err) ? 'couldn’t reach the server (is the connection down?)' : err.message.replace(/ Nothing was changed\.$/, ''));

function show(id, timeline) {
  const it = state.all.get(id);
  if (!it) return;
  it.timeline = timeline;
  upsert(it);
}

// Without `duration`, which the server adds.
function bare(t) {
  const { duration, ...rest } = t;
  return structuredClone(rest);
}

function content(t) {
  const norm = (v) => (Array.isArray(v) ? v.map(norm) : v && typeof v === 'object'
    ? Object.fromEntries(Object.keys(v).filter((k) => k !== 'rev' && k !== 'duration').sort().map((k) => [k, norm(v[k])])) : v);
  return JSON.stringify(norm(t));
}

// -> what each op did, or null if they weren't made. `early`: can be undone before the server has made
// them. `settle(made)` runs just before the answer is shown, or when there's none to show.
export function edit(id, ops, label, { early = false, settle } = {}) {
  let made = null;   // { before, after }
  const entry = {
    label,
    undo: () => inTurn(id, () => (made ? change(id, made.after, made.before) : Promise.reject(new Error('it wasn’t made')))),
    redo: () => inTurn(id, () => change(id, made.before, made.after)),
  };
  if (early) undoLog.record(entry);
  note(id, (s) => ({ waiting: s.waiting + 1 }));
  return inTurn(id, async () => {
    try {
      const it = state.all.get(id);
      if (!it?.timeline) { settle?.(false); if (early) undoLog.forget(entry); return null; }
      const before = bare(it.timeline);
      let out;
      try {
        out = await saving(id, () => send(id, 'POST', editUrl(id), { ops, key: newKey() }));
      } catch (err) {
        settle?.(false);
        if (early) undoLog.forget(entry);
        toast(why(err).replace(/^./, (c) => c.toUpperCase()), 5000);
        return null;
      }
      settle?.(true);
      show(id, out.timeline);
      made = { before, after: bare(out.timeline) };
      if (!early) undoLog.record(entry);
      return out.did;
    } finally {
      note(id, (s) => ({ waiting: s.waiting - 1 }));
    }
  });
}

async function change(id, from, to) {
  const now = state.all.get(id)?.timeline;
  if (!now) throw new Error('the timeline is gone');
  if (content(now) !== content(from)) throw new Error('the timeline was changed since (by someone else)');
  const changed = /changed since|revision/i, seen = {};
  note(id, (s) => ({ waiting: s.waiting + 1 }));
  try {
    const out = await saving(id, () => send(id, 'PUT', timelineUrl(id), { timeline: to, rev: now.rev }, seen).catch(async (err) => {
      // Sent again after its answer was lost, it may already have been made.
      if (!seen.again || !changed.test(err.message)) throw err;
      const there = (await api('GET', timelineUrl(id))).timeline;
      if (content(there) !== content(to)) throw err;
      return { timeline: there };
    }));
    show(id, out.timeline);
  } catch (err) {
    throw new Error(changed.test(err.message) ? 'the timeline was changed since (by someone else)' : why(err));
  } finally {
    note(id, (s) => ({ waiting: s.waiting - 1 }));
  }
}
