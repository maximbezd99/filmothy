// The selected item: its toolbar (with the buttons of hooks.itemTools) and handle,
// kept on screen.

import { hooks } from '../core/hooks.js';
import { state } from '../core/state.js';
import { renderChips } from '../organize/tags.js';
import { el, stopEvent } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { draw, drawItem } from './draw.js';
import { deleteItem, setFont, startEdit } from './edit.js';

// What an item only needs once it's selected: its toolbar and handle.
export function equip(node, it) {
  if (node.querySelector(':scope > .tools')) return;
  node.querySelector('.vid')?._equip();
  const tools = el('div', 'tools'), inner = el('div', 'tools-inner');
  if (it.kind === 'text') {
    inner.append(
      toolBtn('<span class="aa sm">A</span>', 'Smaller text', () => setFont(it.id, 1 / 1.2)),
      toolBtn('<span class="aa lg">A</span>', 'Larger text', () => setFont(it.id, 1.2)),
      el('span', 'divider'),
      toolBtn(icon('pencil', 16), 'Edit text', () => startEdit(node.querySelector('.text'), it.id)),
    );
  } else {
    inner.append(toolBtn(icon('caption', 17), 'Caption', () => startEdit(node.querySelector('.caption'), it.id)));
  }
  for (const f of hooks.itemTools) f(inner, it, node);
  inner.append(toolBtn(icon('trash', 16), 'Remove', () => deleteItem(it.id), 'del'));
  tools.append(inner);
  node.append(tools, el('div', 'handle'));
  for (const f of hooks.itemRender) f(node, it);
}

// `cls`: more classes.
export function toolBtn(html, title, fn, cls = '') {
  return el('button', ('icon-btn ' + cls).trim(), { innerHTML: html, title, onpointerdown: stopEvent, ondblclick: stopEvent, onclick: (e) => { e.stopPropagation(); fn(); } });
}

export function select(id) {
  const old = state.selectedId && state.nodes.get(state.selectedId), was = state.items.get(state.selectedId);
  if (old) { old.classList.remove('selected'); old.style.removeProperty('--inv'); }
  state.selectedId = state.items.has(id) ? id : null;
  if (old && was) renderChips(old, was);
  if (state.selectedId) {
    const node = state.nodes.get(id) || drawItem(id);
    equip(node, state.items.get(id));
    node.classList.add('selected');
    renderChips(node, state.items.get(id));
    node.style.setProperty('--inv', 1 / state.view.s);
  }
  draw(true);
  queueToolsFit();
}

// Keep the selected item's toolbar on screen: slide it sideways, or show it
// below the item when there's no room above (common on phones).
let toolsQueued = false;
export function queueToolsFit() {
  if (toolsQueued) return;
  toolsQueued = true;
  requestAnimationFrame(() => { toolsQueued = false; fitTools(); });
}
function fitTools() {
  const node = state.selectedId && state.nodes.get(state.selectedId);
  const tools = node?.querySelector(':scope > .tools');
  if (!tools) return;
  const vw = state.vpRect.width, top = state.vpRect.top;
  const nr = node.getBoundingClientRect();
  tools.style.setProperty('--tdx', '0px');
  tools.classList.toggle('below', nr.top - top < 120 && nr.bottom - top < state.vpRect.height - 160);
  const r = tools.getBoundingClientRect();
  const margin = 10;
  let dx = 0;
  if (r.left < margin) dx = margin - r.left;
  else if (r.right > vw - margin) dx = vw - margin - r.right;
  if (dx) tools.style.setProperty('--tdx', dx + 'px');
}
