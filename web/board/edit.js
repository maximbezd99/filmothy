// Changing items: saving, making each change undoable (core/undo.js), editing
// texts and captions, text size, and removing.

import { api } from '../core/api.js';
import { state } from '../core/state.js';
import { undoLog } from '../core/undo.js';
import { scene } from '../gpu/scene.js';
import { clamp } from '../lib/geometry.js';
import { el, toast, world } from '../ui/dom.js';
import { draw, maxZ, queueDraw, removeNode, updateEmpty, upsert } from './draw.js';
import { select } from './select.js';
import { saving } from './sync.js';

export async function save(id, patch) {
  try {
    const updated = await saving(id, () => api('PATCH', '/api/items/' + encodeURIComponent(id), patch));
    // Replace, don't merge: fields back at their default are left out of the reply.
    if (state.items.has(id)) upsert(updated);
  } catch (err) { toast('Couldn’t save that change: ' + err.message); }
}

// ---------- changes that can be undone ----------
// Every change made in this page is reported to undoLog with a way to reverse
// it. Undo/redo throw if the item is gone (e.g. removed by an AI assistant).

const DEFAULTS = { caption: '', font: 0, priority: 'default', tags: [] };

// Patch an item on the server and show the result (throws on failure).
async function applyPatch(id, patch) {
  const updated = await saving(id, () => api('PATCH', '/api/items/' + encodeURIComponent(id), patch));
  upsert(updated);   // replace, don't merge (see save)
  updateEmpty();
  return updated;
}

// The item's current values for the keys of `patch` (to undo it).
function valuesBefore(it, patch) {
  const before = {};
  for (const k of Object.keys(patch)) {
    const v = it[k];
    before[k] = v === undefined || v === null ? DEFAULTS[k] : Array.isArray(v) ? [...v] : v;
  }
  return before;
}

// Change an item right away, save it, and make it undoable.
// e.g. changeItem(id, 'Disable', { priority: 'disabled' })
export function changeItem(id, label, patch) {
  const it = state.items.get(id);
  if (!it) return;
  const before = valuesBefore(it, patch);
  Object.assign(it, patch);
  upsert(it);
  save(id, patch);
  recordPatch(id, label, before, patch);
}

export function recordPatch(id, label, before, after) {
  undoLog.record({ label, undo: () => applyPatch(id, before), redo: () => applyPatch(id, after) });
}

// Remove an item (its file goes to the board's .trash). Returns what's needed to restore it.
export async function removeItem(id) {
  const gone = await api('DELETE', '/api/items/' + encodeURIComponent(id));
  state.all.delete(id);
  removeNode(id);
  return gone;   // { item, trashed }
}

export async function restoreItem(gone) {
  const it = await api('POST', '/api/items/restore', { item: gone.item, trashed: gone.trashed });
  upsert(it);
  updateEmpty();
  return it;
}

// A new item was added: undo removes it, redo brings it back.
export function recordAdded(it, label) {
  let gone;
  undoLog.record({
    label,
    undo: async () => { gone = await removeItem(it.id); },
    redo: async () => { await restoreItem(gone); },
  });
}

// ---------- editing text & captions ----------

export function startEdit(target, id) {
  if (state.editing && state.editing !== target) state.editing.blur();
  state.editing = target;
  draw(true);
  target.contentEditable = 'plaintext-only';
  if (target.contentEditable !== 'plaintext-only') target.contentEditable = 'true';
  target.focus();
  const range = document.createRange();
  range.selectNodeContents(target);
  const sel = getSelection();
  sel.removeAllRanges();
  sel.addRange(range);

  const isCaption = target.classList.contains('caption');
  const finish = () => {
    target.removeEventListener('blur', finish);
    target.removeEventListener('keydown', onKey);
    target.removeAttribute('contenteditable');
    state.editing = null;
    queueDraw();
    const value = target.innerText.replace(/\n$/, '');
    if (id === null) return commitNewText(target, value);
    const it = state.items.get(id);
    if (!it) return;
    if (isCaption) {
      target.textContent = value.trim();
      if (value.trim() !== (it.caption || '')) {
        recordPatch(id, 'Edit caption', { caption: it.caption || '' }, { caption: value.trim() });
        it.caption = value.trim();
        scene.changed();
        save(id, { caption: value });
      }
    } else if (!value.trim()) {
      deleteItem(id);
    } else if (value !== it.text) {
      recordPatch(id, 'Edit text', { text: it.text }, { text: value });
      it.text = value;
      scene.changed();
      save(id, { text: value });
    }
  };
  const onKey = (e) => {
    e.stopPropagation();
    const done = e.key === 'Escape'
      || (e.key === 'Enter' && (e.metaKey || e.ctrlKey))
      || (e.key === 'Enter' && isCaption && !e.shiftKey);
    if (done) { e.preventDefault(); target.blur(); }
  };
  target.addEventListener('blur', finish);
  target.addEventListener('keydown', onKey);
}

// A text item that only exists in the page until something is typed.
export function newText(at) {
  select(null);
  const node = el('div', 'item text');
  Object.assign(node.style, { left: at.x + 'px', top: at.y + 'px', width: '320px', zIndex: maxZ() + 1 });
  const t = el('div', 'text');
  t.style.fontSize = '28px';
  node.append(t);
  world.append(node);
  updateEmpty();
  startEdit(t, null);
}

async function commitNewText(target, value) {
  const node = target.closest('.item');
  const x = parseFloat(node.style.left), y = parseFloat(node.style.top);
  node.remove();
  updateEmpty();
  if (value.trim()) await createText(value, { x, y }, 320);
}

export async function createText(text, at, w) {
  try {
    const it = await api('POST', '/api/texts', { text, x: Math.round(at.x), y: Math.round(at.y), w, page: state.currentPage });
    upsert(it);
    select(it.id);
    recordAdded(it, 'Add text');
  } catch (err) { toast(err.message); }
  updateEmpty();
}

export function setFont(id, factor) {
  const it = state.items.get(id);
  if (!it) return;
  const before = { font: it.font || 0 };
  it.font = Math.round(clamp((it.font || 28) * factor, 10, 240));
  upsert(it);
  save(id, { font: it.font });
  recordPatch(id, 'Text size', before, { font: it.font });
}

export async function deleteItem(id) {
  try {
    let gone = await removeItem(id);
    const still = (gone.item.also_on || []).map((p) => `“${state.board.pages.find((x) => x.id === p.page)?.name}”`);
    if (still.length) toast(`Removed from this page. Still on ${still.join(', ')}`);
    undoLog.record({
      label: 'Remove',
      undo: async () => { await restoreItem(gone); },
      redo: async () => { gone = await removeItem(id); },
    });
  } catch (err) { toast(err.message); }
}
