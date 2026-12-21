// Keyboard shortcuts on the board: zooming, fitting, deleting, editing, and Space
// held to pan and zoom with the pointer.

import { state } from '../core/state.js';
import { $, isTyping, viewport } from '../ui/dom.js';
import { drawItem } from './draw.js';
import { deleteItem, startEdit } from './edit.js';
import { select } from './select.js';
import { ZOOM_DEFAULT, animateTo, fit, zoomStep, zoomTarget } from './view.js';

export function install() {
  document.addEventListener('keydown', (e) => {
    if (!state.board || state.editing || isTyping(e) || !$('#modal-root').hidden) return;
    const mod = e.metaKey || e.ctrlKey;
    if (e.code === 'Space') {
      e.preventDefault();
      if (document.activeElement instanceof HTMLButtonElement) document.activeElement.blur();
      if (!state.spaceHeld) { state.spaceHeld = true; viewport.classList.add('space'); }
    } else if (mod && (e.key === '=' || e.key === '+')) {
      e.preventDefault(); zoomStep(1);
    } else if (mod && e.key === '-') {
      e.preventDefault(); zoomStep(-1);
    } else if (mod && e.key === '0') {
      e.preventDefault();
      animateTo(zoomTarget(state.vpRect.width / 2, state.vpRect.height / 2, ZOOM_DEFAULT));
    } else if (e.shiftKey && e.code === 'Digit1') {
      e.preventDefault(); fit();
    } else if (state.locked && ['Delete', 'Backspace', 'Enter'].includes(e.key)) {
      // read-only
    } else if ((e.key === 'Delete' || e.key === 'Backspace') && state.selectedId) {
      e.preventDefault(); deleteItem(state.selectedId);
    } else if (e.key === 'Escape') {
      select(null);
    } else if (e.key === 'Enter' && state.selectedId) {
      e.preventDefault();
      const it = state.items.get(state.selectedId);
      if (!state.nodes.has(state.selectedId)) drawItem(state.selectedId);
      startEdit(state.nodes.get(state.selectedId).querySelector(it.kind === 'text' ? '.text' : '.caption'), it.id);
    }
  });
  document.addEventListener('keyup', (e) => {
    if (e.code === 'Space') { state.spaceHeld = false; viewport.classList.remove('space'); }
  });
  window.addEventListener('blur', () => { state.spaceHeld = false; viewport.classList.remove('space'); });
}
