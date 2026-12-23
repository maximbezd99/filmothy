import { state } from '../core/state.js';
import { undoLog } from '../core/undo.js';
import { midSentence, sentence } from '../lib/format.js';
import { $, el, isMac, isTyping, toast } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { modalOpen } from '../ui/modal.js';

const KEYS = isMac ? { undo: '⌘Z', redo: '⇧⌘Z' } : { undo: 'Ctrl+Z', redo: 'Ctrl+Shift+Z' };

function onKey(e) {
  if (e.defaultPrevented || e.altKey || !(isMac ? e.metaKey : e.ctrlKey)) return;
  const key = (e.key || '').toLowerCase();
  const kind = key === 'z' ? (e.shiftKey ? 'redo' : 'undo') : key === 'y' && !isMac && !e.shiftKey ? 'redo' : null;
  if (!kind || !state.board || state.editing || isTyping(e) || modalOpen()) return;
  e.preventDefault();
  if (state.locked) return toast('Unlock to make changes', 1600);
  if (!state.drag) undoLog.press(kind);
}

const makeButton = (kind) => el('button', 'icon-btn sm undo-btn', {
  type: 'button', innerHTML: icon(kind, 16), disabled: true, ariaLabel: sentence(kind),
  // Focus stays on the board, so that Space and Delete work after a click.
  onmousedown: (e) => { if (!state.editing) e.preventDefault(); },
  onclick: () => { if (state.board && !modalOpen()) undoLog.press(kind); },
});

function showNext(button, kind) {
  const entry = undoLog.next(kind);
  button.disabled = !entry;
  button.title = entry ? `${sentence(kind)} ${midSentence(entry.label)} (${KEYS[kind]})` : `${sentence(kind)} (${KEYS[kind]})`;
}

// In the column on the right, or in the zoom bar where that column is a row at the bottom.
function placeButtons(undo, redo) {
  const lock = $('#lock-btn'), lockSep = $('.zoom .lock-sep'), undoSep = el('span', 'undo-sep');
  const narrow = matchMedia('(max-width: 640px), (max-height: 700px)');
  const put = () => {
    if (narrow.matches) $('.zoom').prepend(lock, lockSep, undo, redo, undoSep);
    else { $('#edits').append(lock, undo, redo); lockSep.remove(); undoSep.remove(); }
  };
  narrow.addEventListener('change', put);
  put();
}

export function install() {
  document.addEventListener('keydown', onKey);
  const undo = makeButton('undo'), redo = makeButton('redo');
  placeButtons(undo, redo);
  const changed = () => { showNext(undo, 'undo'); showNext(redo, 'redo'); };
  undoLog.watch({ changed, say: toast });
  changed();
}
