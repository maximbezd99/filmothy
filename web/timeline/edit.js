// Changing a timeline from this page: edits go to the server as ops (the same ones
// assistants use), all or none; each one can be undone by putting the timeline back
// as it was, unless it was changed since in another way (by someone else).
//
// A timeline's edits, undos and redos run one at a time, in order: each sees the
// timeline as the one before it left it. Each edit is sent with a key of its own and
// sent again (with that key) while it doesn't get through, so a flaky link never
// makes one twice: the server answers a key it has seen with its first answer.

import { api, retried, unreached } from '../core/api.js';
import { state } from '../core/state.js';
import { undoLog } from '../core/undo.js';
import { upsert } from '../board/draw.js';
import { saving } from '../board/sync.js';
import { toast } from '../ui/dom.js';

const path = (id) => '/api/timelines/' + encodeURIComponent(id);
const queues = new Map();   // timeline id -> the last of its steps (a promise)

// Run `fn` after timeline `id`'s steps before it.
function inTurn(id, fn) {
  const run = (queues.get(id) || Promise.resolve()).then(fn);
  const last = run.catch(() => {});
  queues.set(id, last);
  last.then(() => { if (queues.get(id) === last) queues.delete(id); });
  return run;
}

// ---------- how a timeline's edits are getting on: waiting, or failing to get through ----------

const status = new Map();   // timeline id -> { waiting, failing }
const watchers = [];

// `fn(id, { waiting, failing })` whenever that changes for a timeline.
export const onStatus = (fn) => watchers.push(fn);
export const statusOf = (id) => status.get(id) || { waiting: 0, failing: false };

function note(id, change) {
  const s = { ...statusOf(id), ...change(statusOf(id)) };
  if (s.waiting) status.set(id, s); else status.delete(id);
  for (const f of watchers) f(id, statusOf(id));
}

// A key no other edit has (random; crypto.randomUUID is only there on https and localhost).
const newKey = () => [...crypto.getRandomValues(new Uint32Array(4))].map((n) => n.toString(36)).join('-');

// A request for timeline `id`, sent again while it doesn't get through (and said so meanwhile).
// `seen.again`: set if it was.
async function send(id, method, url, body, seen = {}) {
  try {
    return await retried(method, path(id) + url, body, { onRetry: () => { seen.again = true; note(id, () => ({ failing: true })); } });
  } finally {
    if (seen.again) note(id, () => ({ failing: false }));
  }
}

// What a failed request says (one that never got through says so).
const why = (err) => (unreached(err) ? 'couldn’t reach the server (is the connection down?)' : err.message.replace(/ Nothing was changed\.$/, ''));

// ---------- edits ----------

// The timeline as the server sent it back: shown at once.
function show(id, timeline) {
  const it = state.all.get(id);
  if (!it) return;
  it.timeline = timeline;
  upsert(it);
}

// Just the timeline (without what the server adds to it, like its duration).
function bare(t) {
  const { duration, ...rest } = t;
  return structuredClone(rest);
}

// What a timeline is, to compare: everything but its revision (and duration), keys in order.
function content(t) {
  const norm = (v) => (Array.isArray(v) ? v.map(norm) : v && typeof v === 'object'
    ? Object.fromEntries(Object.keys(v).filter((k) => k !== 'rev' && k !== 'duration').sort().map((k) => [k, norm(v[k])])) : v);
  return JSON.stringify(norm(t));
}

// Make edits (`ops`) to timeline item `id`; `label` names them in the undo list.
// Returns what each did, or null if they couldn't be made (and says why).
// `early`: in the undo list at once, not once the server has made them (for edits the page
// shows before then, so that ⌘Z right after one undoes it). `settle(made)`: called just before
// the answer is shown, or when they couldn't be made (to let go of what was shown till then).
export function edit(id, ops, label, { early = false, settle } = {}) {
  let made = null;   // { before, after }, once made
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
        out = await saving(id, () => send(id, 'POST', '/edit', { ops, key: newKey() }));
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

// Put timeline `id` from `from` back to `to`, if it's still as `from` left it.
async function change(id, from, to) {
  const now = state.all.get(id)?.timeline;
  if (!now) throw new Error('the timeline is gone');
  if (content(now) !== content(from)) throw new Error('the timeline was changed since (by someone else)');
  const changed = /changed since|revision/i, seen = {};
  note(id, (s) => ({ waiting: s.waiting + 1 }));
  try {
    const out = await saving(id, () => send(id, 'PUT', '', { timeline: to, rev: now.rev }, seen).catch(async (err) => {
      // (sent again after its answer was lost: it may have been made the first time)
      if (!seen.again || !changed.test(err.message)) throw err;
      const there = (await api('GET', path(id))).timeline;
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
