'use strict';

// ---------- undo / redo ----------
// app.js reports every change made in this page to undoLog.record() as
// { label, undo, redo } (async functions that talk to the server and update
// the view). This file keeps the stacks, runs one step at a time, and wires
// up ⌘Z / ⇧⌘Z (Ctrl+Z / Ctrl+Shift+Z / Ctrl+Y elsewhere) and two buttons.

(() => {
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

  undoLog.record = (entry) => {
    if (!entry || typeof entry.undo !== 'function' || typeof entry.redo !== 'function') return;
    records++;
    done.push(entry);
    if (done.length > LIMIT) done.splice(0, done.length - LIMIT);
    undone.length = 0;
    refresh();
  };

  undoLog.clear = () => {
    epoch++;
    done.length = 0;
    undone.length = 0;
    queue.length = 0;
    refresh();
  };

  function request(kind) {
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
    if (!board || editing || isTyping(e) || !$('#modal-root').hidden) return;
    if (locked) { e.preventDefault(); return toast('Unlock to make changes', 1600); }
    e.preventDefault();
    if (typeof drag !== 'undefined' && drag) return;   // mid-drag: ignore
    request(kind);
  });

  // ---------- buttons (in the zoom float, bottom right) ----------

  ICONS.undo = '<path d="M9 14 4.5 9.5 9 5"/><path d="M4.5 9.5H15a4.5 4.5 0 0 1 0 9h-3.5"/>';
  ICONS.redo = '<path d="m15 14 4.5-4.5L15 5"/><path d="M19.5 9.5H9a4.5 4.5 0 0 0 0 9h3.5"/>';

  const style = document.createElement('style');
  style.textContent = `
    .zoom .undo-btn:disabled { opacity: .32; background: none; color: var(--ink-2); cursor: default; }
    .zoom .undo-sep { width: 1px; height: 16px; margin: 0 4px; background: var(--hairline); flex: none; }
  `;
  document.head.append(style);

  let undoBtn = null, redoBtn = null;
  const zoomFloat = $('.float.zoom');
  if (zoomFloat) {
    const make = (name, kind) => {
      const b = el('button', 'icon-btn sm undo-btn');
      b.type = 'button';
      b.innerHTML = icon(name, 16);
      b.disabled = true;
      // Don't take focus from the canvas (keeps Space / Delete working after a click).
      b.addEventListener('mousedown', (e) => {
        if (!editing) e.preventDefault();
      });
      b.addEventListener('click', () => {
        if (!board || !$('#modal-root').hidden) return;
        request(kind);
      });
      return b;
    };
    undoBtn = make('undo', 'undo');
    redoBtn = make('redo', 'redo');
    const lockSep = zoomFloat.querySelector('.lock-sep');
    if (lockSep) lockSep.after(undoBtn, redoBtn, el('span', 'undo-sep'));
    else zoomFloat.prepend(undoBtn, redoBtn, el('span', 'undo-sep'));
  }

  function refresh() {
    if (!undoBtn) return;
    const u = done[done.length - 1], r = undone[undone.length - 1];
    undoBtn.disabled = !u;
    redoBtn.disabled = !r;
    undoBtn.title = u ? `Undo ${phrase(u.label)} (${UNDO_KEYS})` : `Undo (${UNDO_KEYS})`;
    redoBtn.title = r ? `Redo ${phrase(r.label)} (${REDO_KEYS})` : `Redo (${REDO_KEYS})`;
    undoBtn.setAttribute('aria-label', 'Undo');
    redoBtn.setAttribute('aria-label', 'Redo');
  }
  refresh();
})();
