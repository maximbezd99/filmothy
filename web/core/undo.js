// The board's parts report every change made in this page to undoLog.record() as
// { label, undo, redo } (async functions that talk to the server and update
// the view). This file keeps the stacks, runs one step at a time, and wires
// up ⌘Z / ⇧⌘Z (Ctrl+Z / Ctrl+Shift+Z / Ctrl+Y elsewhere) and two buttons.

import { sentence } from '../lib/format.js';
import { $, el, isMac, isTyping, toast } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { state } from './state.js';

const LIMIT = 100;        // steps kept
const QUEUE_MAX = 30;     // presses waiting while a step runs

const done = [];          // undo stack (last = most recent)
const undone = [];        // redo stack (last = next to redo)
const queue = [];         // 'undo' | 'redo' presses not handled yet
let busy = false;
let epoch = 0;            // bumped by clear(): results of older steps are dropped
let records = 0;          // bumped by record(): spots changes made during a step

// "Edit text" -> "edit text"; words in capitals (e.g. "AI") stay as they are.
const phrase = (label) => String(label || 'change')
  .split(' ')
  .map((w) => (w.length > 1 && w === w.toUpperCase() ? w : w.toLowerCase()))
  .join(' ');

const UNDO_KEYS = isMac ? '⌘Z' : 'Ctrl+Z';
const REDO_KEYS = isMac ? '⇧⌘Z' : 'Ctrl+Shift+Z';

function record(entry) {
  records++;
  done.push(entry);
  if (done.length > LIMIT) done.splice(0, done.length - LIMIT);
  undone.length = 0;
  refresh();
}

function clear() {
  epoch++;
  done.length = 0;
  undone.length = 0;
  queue.length = 0;
  refresh();
}

// Take back an entry recorded before its change was made, when it wasn't (a refused edit).
function forget(entry) {
  const at = done.lastIndexOf(entry);
  if (at >= 0) { done.splice(at, 1); refresh(); }
}

export const undoLog = { record, clear, forget };

function press(kind) {
  if (queue.length < QUEUE_MAX) queue.push(kind);
  pump();
}

async function pump() {
  if (busy) return;
  busy = true;
  try {
    while (queue.length) await step(queue.shift());
  } finally {
    busy = false;
    refresh();
  }
}

async function step(kind) {
  const from = kind === 'undo' ? done : undone;
  const entry = from.pop();
  if (!entry) {
    toast(kind === 'undo' ? 'Nothing to undo' : 'Nothing to redo', 1600);
    queue.length = 0;
    return;
  }
  refresh();
  const myEpoch = epoch;
  const myRecords = records;
  const at = done.length;       // where a redone step goes back in the undo stack
  try {
    await (kind === 'undo' ? entry.undo() : entry.redo());
  } catch (err) {
    if (myEpoch !== epoch) return;
    // The entry is dropped (not put back), and later presses are cancelled
    // since they were made expecting this one to work.
    queue.length = 0;
    const reason = (err && err.message) || 'something went wrong';
    toast(`Couldn’t ${kind} — ${reason.charAt(0).toLowerCase() + reason.slice(1)}`);
    return;
  }
  if (myEpoch !== epoch) return;   // another board was opened meanwhile
  if (kind === 'undo') {
    // A change made while this ran clears what can be redone.
    if (records === myRecords) undone.push(entry);
  } else {
    // Keep the order of history even if the user changed something meanwhile.
    done.splice(Math.min(at, done.length), 0, entry);
    if (done.length > LIMIT) done.splice(0, done.length - LIMIT);
  }
  toast(`${kind === 'undo' ? 'Undid' : 'Redid'} ${phrase(entry.label)}`, 1600);
}

let undoBtn = null, redoBtn = null;

// The keys, and two buttons in the zoom float (bottom right).
export function install() {
  // ---------- keyboard ----------

  document.addEventListener('keydown', (e) => {
    if (e.defaultPrevented || e.altKey) return;
    const mod = isMac ? e.metaKey : e.ctrlKey;
    if (!mod) return;
    const key = (e.key || '').toLowerCase();
    let kind = null;
    if (key === 'z') kind = e.shiftKey ? 'redo' : 'undo';
    else if (key === 'y' && !isMac && !e.shiftKey) kind = 'redo';
    if (!kind) return;
    // Leave the browser's own text undo alone while typing.
    if (!state.board || state.editing || isTyping(e) || !$('#modal-root').hidden) return;
    if (state.locked) { e.preventDefault(); return toast('Unlock to make changes', 1600); }
    e.preventDefault();
    if (state.drag) return;   // mid-drag: ignore
    press(kind);
  });

  // ---------- buttons (on the right, or in the zoom bar) ----------

  const make = (kind) => el('button', 'icon-btn sm undo-btn', {
    type: 'button', innerHTML: icon(kind, 16), disabled: true, ariaLabel: sentence(kind),
    // Don't take focus from the canvas (keeps Space / Delete working after a click).
    onmousedown: (e) => { if (!state.editing) e.preventDefault(); },
    onclick: () => { if (state.board && $('#modal-root').hidden) press(kind); },
  });
  undoBtn = make('undo'); redoBtn = make('redo');
  // (lock, undo and redo: in the column on the right, under what can be added; on phones and in
  // short windows, where that's a row at the bottom, in the zoom bar)
  const lock = $('#lock-btn'), lockSep = $('.zoom .lock-sep'), undoSep = el('span', 'undo-sep');
  const narrow = matchMedia('(max-width: 640px), (max-height: 700px)');
  const place = () => {
    if (narrow.matches) $('.zoom').prepend(lock, lockSep, undoBtn, redoBtn, undoSep);
    else { $('#edits').append(lock, undoBtn, redoBtn); lockSep.remove(); undoSep.remove(); }
  };
  narrow.addEventListener('change', place);
  place();
  refresh();
}

function refresh() {
  const u = done[done.length - 1], r = undone[undone.length - 1];
  undoBtn.disabled = !u;
  redoBtn.disabled = !r;
  undoBtn.title = u ? `Undo ${phrase(u.label)} (${UNDO_KEYS})` : `Undo (${UNDO_KEYS})`;
  redoBtn.title = r ? `Redo ${phrase(r.label)} (${REDO_KEYS})` : `Redo (${REDO_KEYS})`;
}
