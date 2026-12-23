import { $, el } from './dom.js';

export const modalOpen = () => !$('#modal-root').hidden;

export function modal(build, cls = '', onDismiss) {
  const root = $('#modal-root');
  root.replaceChildren();
  root.hidden = false;
  const box = el('div', 'modal ' + cls);
  root.append(box);
  const dismiss = () => { close(); onDismiss?.(); };
  const onKey = (e) => { if (e.key === 'Escape' && !e.defaultPrevented) { e.stopPropagation(); dismiss(); } };
  const close = () => {
    root.hidden = true;
    root.replaceChildren();
    document.removeEventListener('keydown', onKey, true);
  };
  document.addEventListener('keydown', onKey, true);
  root.onpointerdown = (e) => { if (e.target === root) dismiss(); };
  build(box, close);
}
