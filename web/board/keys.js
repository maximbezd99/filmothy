import { state } from '../core/state.js';
import { isTyping, viewport } from '../ui/dom.js';
import { modalOpen } from '../ui/modal.js';
import { deleteItem, editWords } from './edit.js';
import { select } from './select.js';
import { ZOOM_DEFAULT, fit, zoomStep, zoomTo } from './view.js';

function holdSpace(held) {
  state.spaceHeld = held;
  viewport.classList.toggle('space', held);
}

function action(e) {
  const mod = e.metaKey || e.ctrlKey, id = state.selectedId;
  if (e.code === 'Space') {
    return () => {
      if (document.activeElement instanceof HTMLButtonElement) document.activeElement.blur();
      holdSpace(true);
    };
  }
  if (mod && (e.key === '=' || e.key === '+')) return () => zoomStep(1);
  if (mod && e.key === '-') return () => zoomStep(-1);
  if (mod && e.key === '0') return () => zoomTo(ZOOM_DEFAULT);
  if (e.shiftKey && e.code === 'Digit1') return fit;
  if (!id || state.locked) return undefined;
  if (e.key === 'Delete' || e.key === 'Backspace') return () => deleteItem(id);
  if (e.key === 'Enter') return () => editWords(id);
}

export function install() {
  document.addEventListener('keydown', (e) => {
    if (!state.board || state.editing || isTyping(e) || modalOpen()) return;
    const act = action(e);
    if (act) { e.preventDefault(); act(); } else if (e.key === 'Escape') select(null);
  });
  document.addEventListener('keyup', (e) => { if (e.code === 'Space') holdSpace(false); });
  window.addEventListener('blur', () => holdSpace(false));
}
