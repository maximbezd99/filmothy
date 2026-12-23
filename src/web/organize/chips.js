// An item's tags, only while it's pointed at or selected: hundreds of unseen chips would slow the board down.

import { hooks } from '../core/hooks.js';
import { state } from '../core/state.js';
import { el } from '../ui/dom.js';
import { boardTags, tagsOf, zoneTagsOf } from './tags.js';

let pointed = null;   // id

function render(node, it) {
  const own = new Set(tagsOf(it)), byId = new Map(boardTags().map((t) => [t.id, t]));
  const tags = [...new Set([...own, ...zoneTagsOf(it)])].map((t) => byId.get(t)).filter(Boolean);
  let frame = node.querySelector(':scope > .lb-chips-frame');   // as large as the picture (or the whole text)
  if (!tags.length || (it.id !== pointed && it.id !== state.selectedId)) { frame?.remove(); return; }
  if (!frame) {
    frame = el('div', 'lb-chips-frame');
    frame.append(el('div', 'lb-chips'));
    node.insertBefore(frame, node.querySelector(':scope > .tools'));
  }
  if (it.kind !== 'text') frame.style.aspectRatio = it.iw && it.ih ? `${it.iw} / ${it.ih}` : '1';
  const box = frame.firstChild, key = tags.map((t) => t.id + ':' + own.has(t.id) + ':' + t.color + ':' + t.name).join('|');
  if (box.dataset.key === key) return;
  box.dataset.key = key;
  box.replaceChildren(...tags.map((t) => el('span', 'lb-chip lb-c-' + t.color + (own.has(t.id) ? '' : ' from-zone'), t.name)));
}

function renderOf(...ids) {
  for (const id of ids) if (state.nodes.has(id) && state.items.has(id)) render(state.nodes.get(id), state.items.get(id));
}

export function install() {
  const all = () => renderOf(...state.nodes.keys());
  hooks.itemRender.push(render);
  hooks.selected.push((id, before) => renderOf(before, id));
  hooks.hovered.push((id) => {
    if (id === pointed) return;
    const before = pointed;
    pointed = id;
    renderOf(before, id);
  });
  hooks.boardShown.push(all);
  hooks.tagsChanged.push(all);
}
