import { state } from '../core/state.js';
import { el } from '../ui/dom.js';

export const text = {
  build: () => el('div', 'text'),
  update(node, it) {
    const t = node.querySelector('.text');
    if (t !== state.editing && t.textContent !== (it.text || '')) t.textContent = it.text || '';
    t.style.fontSize = (it.font || 28) + 'px';
  },
};
