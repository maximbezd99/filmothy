// The undo log: entries { label, undo, redo } (async functions), run back and forth one at a time.

import { midSentence } from '../lib/format.js';

const LIMIT = 100;        // steps kept
const QUEUE_MAX = 30;     // presses waiting while a step runs

const done = [];          // the last is the next to undo
const undone = [];        // the last is the next to redo
const queue = [];         // 'undo' | 'redo' presses not handled yet
let busy = false;
let epoch = 0;            // bumped by clear(): results of older steps are dropped
let records = 0;          // bumped by record(): spots changes made during a step
let watcher = { changed() {}, say() {} };

export const undoLog = { record, clear, forget, press, next, watch };

function record(entry) {
  records++;
  done.push(entry);
  if (done.length > LIMIT) done.splice(0, done.length - LIMIT);
  undone.length = 0;
  watcher.changed();
}

function clear() {
  epoch++;
  done.length = 0;
  undone.length = 0;
  queue.length = 0;
  watcher.changed();
}

// Take back an entry recorded before its change was made, when that was refused.
function forget(entry) {
  const at = done.lastIndexOf(entry);
  if (at >= 0) { done.splice(at, 1); watcher.changed(); }
}

function press(kind) {
  if (queue.length < QUEUE_MAX) queue.push(kind);
  pump();
}

function next(kind) {
  return (kind === 'undo' ? done : undone).at(-1);
}

// `changed()`: what can be undone or redone is something else now. `say(text, ms)`: tell the user.
function watch(w) { watcher = w; }

async function pump() {
  if (busy) return;
  busy = true;
  try {
    while (queue.length) await step(queue.shift());
  } finally {
    busy = false;
    watcher.changed();
  }
}

async function step(kind) {
  const entry = (kind === 'undo' ? done : undone).pop();
  if (!entry) {
    watcher.say(kind === 'undo' ? 'Nothing to undo' : 'Nothing to redo', 1600);
    queue.length = 0;
    return;
  }
  watcher.changed();
  const myEpoch = epoch, myRecords = records, at = done.length;
  try {
    await (kind === 'undo' ? entry.undo() : entry.redo());
  } catch (err) {
    if (myEpoch !== epoch) return;
    queue.length = 0;   // later presses were made expecting this one to work
    const reason = (err && err.message) || 'something went wrong';
    watcher.say(`Couldn’t ${kind} — ${reason.charAt(0).toLowerCase() + reason.slice(1)}`);
    return;
  }
  if (myEpoch !== epoch) return;
  if (kind === 'undo') {
    // A change made while this ran clears what can be redone.
    if (records === myRecords) undone.push(entry);
  } else {
    // Before what was recorded meanwhile.
    done.splice(Math.min(at, done.length), 0, entry);
    if (done.length > LIMIT) done.splice(0, done.length - LIMIT);
  }
  watcher.say(`${kind === 'undo' ? 'Undid' : 'Redid'} ${midSentence(entry.label)}`, 1600);
}
