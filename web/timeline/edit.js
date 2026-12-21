// Changing a timeline from this page: edits go to the server as ops (the same ones
// assistants use), all or none; each one can be undone by putting the timeline back
// as it was, unless it was changed since in another way (by someone else).
//
// A timeline's edits, undos and redos run one at a time, in order: each sees the
// timeline as the one before it left it.

import { api } from '../core/api.js';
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
export function edit(id, ops, label) {
  return inTurn(id, async () => {
    const it = state.all.get(id);
    if (!it?.timeline) return null;
    const before = bare(it.timeline);
    let out;
    try {
      out = await saving(id, () => api('POST', path(id) + '/edit', { ops }));
    } catch (err) {
      toast(err.message.replace(/ Nothing was changed\.$/, ''), 5000);
      return null;
    }
    show(id, out.timeline);
    const after = bare(out.timeline);
    undoLog.record({
      label,
      undo: () => inTurn(id, () => change(id, after, before)),
      redo: () => inTurn(id, () => change(id, before, after)),
    });
    return out.did;
  });
}

// Put timeline `id` from `from` back to `to`, if it's still as `from` left it.
async function change(id, from, to) {
  const now = state.all.get(id)?.timeline;
  if (!now) throw new Error('the timeline is gone');
  if (content(now) !== content(from)) throw new Error('the timeline was changed since (by someone else)');
  try {
    const out = await saving(id, () => api('PUT', path(id), { timeline: to, rev: now.rev }));
    show(id, out.timeline);
  } catch (err) {
    if (/changed since|revision/i.test(err.message)) throw new Error('the timeline was changed since (by someone else)');
    throw err;
  }
}
