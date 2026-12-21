// A dialog in the middle of the page, one at a time. Escape or a click outside
// dismisses it.

import { $, el } from './dom.js';

export function modal(build, cls = '', onDismiss) {
  const root = $('#modal-root');
  root.replaceChildren();
  root.hidden = false;
  const box = el('div', 'modal ' + cls);
  root.append(box);
  const dismiss = () => { close(); onDismiss?.(); };
  const onKey = (e) => { if (e.key === 'Escape') { e.stopPropagation(); dismiss(); } };
  const close = () => {
    root.hidden = true;
    root.replaceChildren();
    document.removeEventListener('keydown', onKey, true);
  };
  document.addEventListener('keydown', onKey, true);
  root.onpointerdown = (e) => { if (e.target === root) dismiss(); };
  build(box, close);
}
