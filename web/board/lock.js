// Locked: look around (pan, zoom, pages, lists) but change nothing — no
// dragging, editing, adding or deleting. On by default on phones, where it's
// easy to move things by accident; off on desktop. Remembered per device.

import { hooks } from '../core/hooks.js';
import { state } from '../core/state.js';
import { closeGen } from '../generate/panel.js';
import { $, toast } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { showLinkInput } from './add.js';
import { select } from './select.js';

// Locked or not when the page opens.
export const lockedAtStart = () => {
  try {
    const v = localStorage.getItem('locked');
    if (v !== null) return v === '1';
  } catch {}
  return matchMedia('(pointer: coarse)').matches || innerWidth <= 640;
};

export function setLocked(v, announce) {
  state.locked = v;
  try { localStorage.setItem('locked', v ? '1' : '0'); } catch {}
  document.body.classList.toggle('locked', v);
  const b = $('#lock-btn');
  b.innerHTML = icon(v ? 'lock' : 'unlock', 16);
  b.title = v ? 'Locked — view only. Click to unlock' : 'Lock (view only)';
  b.classList.toggle('on', v);
  if (v) {
    if (state.editing) state.editing.blur();
    select(null);
    closeGen();
    showLinkInput(false);
  }
  for (const f of hooks.locked) f(v);
  if (announce) toast(v ? 'Locked — view only' : 'Unlocked', 1600);
}

// The lock button.
export function install() {
  $('#lock-btn').onclick = () => setLocked(!state.locked, true);
}
