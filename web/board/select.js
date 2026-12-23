// The selected item: its toolbar (hooks.itemTools) and handle, kept on screen.

import { hooks } from '../core/hooks.js';
import { boxes } from '../core/space.js';
import { state } from '../core/state.js';
import { el, stopEvent } from '../ui/dom.js';
import { draw, drawItem } from './draw.js';
import { kinds } from './kinds.js';
import { showBox } from './view.js';

const MARGIN = 10;       // px between the toolbar and the window's edges
const ROOM_ABOVE = 120;  // px it needs over the item
const ROOM_BELOW = 160;  // px it needs under it

export function select(id) {
  const old = state.selectedId;
  state.selectedId = state.items.has(id) ? id : null;
  const oldNode = old && state.nodes.get(old);
  if (oldNode) { oldNode.classList.remove('selected'); oldNode.style.removeProperty('--inv'); }
  if (state.selectedId) {
    const node = state.nodes.get(id) || drawItem(id);
    equip(node, state.items.get(id));
    node.classList.add('selected');
    node.style.setProperty('--inv', 1 / state.view.s);
  }
  for (const f of hooks.selected) f(state.selectedId, old);
  draw(true);
  fitToolsSoon();
}

// Select an item and bring it into view. `covered`: px on the right that a panel covers.
export function focusItem(id, covered = 0) {
  if (!state.items.has(id)) return false;
  select(id);
  const { x0, y0, x1 } = boxes.get(id), height = Math.max(state.nodes.get(id).offsetHeight, 1);
  showBox({ x0, y0, x1, y1: y0 + height }, covered);
  return true;
}

export function toolBtn(html, title, fn, cls = '') {
  return el('button', ('icon-btn ' + cls).trim(), {
    innerHTML: html, title, onpointerdown: stopEvent, ondblclick: stopEvent, onclick: (e) => { e.stopPropagation(); fn(); },
  });
}

function equip(node, it) {
  if (node.querySelector(':scope > .handle')) return;
  if (kinds[it.kind].standIn) return node.append(el('div', 'handle'));
  kinds[it.kind].use?.(node);
  const tools = el('div', 'tools'), inner = el('div', 'tools-inner');
  for (const f of hooks.itemTools) f(inner, it, node);
  tools.append(inner);
  node.append(tools, el('div', 'handle'));
  for (const f of hooks.itemRender) f(node, it);
}

let toolsQueued = false;
function fitToolsSoon() {
  if (toolsQueued) return;
  toolsQueued = true;
  requestAnimationFrame(() => { toolsQueued = false; fitTools(); });
}

function fitTools() {
  const node = state.selectedId && state.nodes.get(state.selectedId);
  const tools = node?.querySelector(':scope > .tools');
  if (!tools) return;
  const { width, height, top } = state.vpRect, box = node.getBoundingClientRect();
  tools.style.setProperty('--tdx', '0px');
  tools.classList.toggle('below', box.top - top < ROOM_ABOVE && box.bottom - top < height - ROOM_BELOW);
  const r = tools.getBoundingClientRect();
  const dx = r.left < MARGIN ? MARGIN - r.left : r.right > width - MARGIN ? width - MARGIN - r.right : 0;
  if (dx) tools.style.setProperty('--tdx', dx + 'px');
}

export function install() {
  hooks.itemRender.push((node, it) => {
    if (it.id === state.selectedId) { equip(node, it); fitToolsSoon(); }
  });
  hooks.viewSettled.push(() => { if (state.selectedId && !state.locked) fitToolsSoon(); });
}
