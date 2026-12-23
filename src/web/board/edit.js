// Changing items: each change is shown, saved and made undoable.

import { api, itemUrl, onBoard } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { maxZ } from '../core/space.js';
import { state } from '../core/state.js';
import { undoLog } from '../core/undo.js';
import { scene } from '../gpu/scene.js';
import { clamp } from '../lib/geometry.js';
import { el, toast, world } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { draw, drawItem, queueDraw, removeNode, updateEmpty, upsert } from './draw.js';
import { kinds } from './kinds.js';
import { select, toolBtn } from './select.js';
import { saving } from './sync.js';

// Send a change to the server and show the item as it is then: replaced, not merged, as fields
// back at their default are left out of the reply.
const patchItem = (id, patch) => saving(id, () => api('PATCH', itemUrl(id), patch));

const standInOf = (id) => kinds[state.items.get(id)?.kind]?.standIn;

export async function save(id, patch) {
  const standIn = standInOf(id);
  if (standIn) return standIn.save(id, patch);
  try {
    const updated = await patchItem(id, patch);
    if (state.items.has(id)) upsert(updated);
  } catch (err) { toast('Couldn’t save that change: ' + err.message); }
}

async function applyPatch(id, patch) {
  upsert(await patchItem(id, patch));
  updateEmpty();
}

const DEFAULTS = { caption: '', font: 0, priority: 'default', tags: [] };

function valuesBefore(it, patch) {
  const before = {};
  for (const k of Object.keys(patch)) {
    const v = it[k];
    before[k] = v === undefined || v === null ? DEFAULTS[k] : Array.isArray(v) ? [...v] : v;
  }
  return before;
}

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
  const apply = standInOf(id)?.save || applyPatch;
  undoLog.record({ label, undo: () => apply(id, before), redo: () => apply(id, after) });
}

// -> { item, trashed }: what's needed to restore it
export async function removeItem(id) {
  const gone = await api('DELETE', itemUrl(id));
  state.all.delete(id);
  removeNode(id);
  return gone;
}

export async function restoreItem(gone) {
  const it = await api('POST', onBoard('/items/restore'), { item: gone.item, trashed: gone.trashed });
  upsert(it);
  updateEmpty();
  return it;
}

export function showAdded(it, label) {
  upsert(it);
  select(it.id);
  updateEmpty();
  recordAdded(it, label);
}

export function recordAdded(it, label) {
  let gone;
  undoLog.record({
    label,
    undo: async () => { gone = await removeItem(it.id); },
    redo: async () => { await restoreItem(gone); },
  });
}

export async function deleteItem(id) {
  const standIn = standInOf(id);
  if (standIn) return standIn.remove(id);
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

function setFont(id, factor) {
  const it = state.items.get(id);
  if (it) changeItem(id, 'Text size', { font: Math.round(clamp((it.font || 28) * factor, 10, 240)) });
}

export function editWords(id) {
  if (standInOf(id)) return;
  const node = state.nodes.get(id) || drawItem(id);
  const target = node.querySelector(state.items.get(id).kind === 'text' ? '.text' : '.caption');
  startEdit(target, (value) => commitWords(id, value, target));
}

function startEdit(target, done) {
  if (state.editing && state.editing !== target) state.editing.blur();
  state.editing = target;
  draw(true);
  target.contentEditable = 'plaintext-only';
  if (target.contentEditable !== 'plaintext-only') target.contentEditable = 'true';
  target.focus();
  getSelection().selectAllChildren(target);

  const isCaption = target.classList.contains('caption');
  const finish = () => {
    target.removeEventListener('blur', finish);
    target.removeEventListener('keydown', onKey);
    target.removeAttribute('contenteditable');
    state.editing = null;
    queueDraw();
    done(target.innerText.replace(/\n$/, ''));
  };
  const onKey = (e) => {
    e.stopPropagation();
    const ends = e.key === 'Escape' || (e.key === 'Enter' && (e.metaKey || e.ctrlKey || (isCaption && !e.shiftKey)));
    if (ends) { e.preventDefault(); target.blur(); }
  };
  target.addEventListener('blur', finish);
  target.addEventListener('keydown', onKey);
}

function commitWords(id, value, target) {
  const it = state.items.get(id);
  if (!it) return;
  if (it.kind !== 'text') {
    target.textContent = value.trim();
    if (value.trim() !== (it.caption || '')) changeWords(it, 'Edit caption', { caption: value.trim() });
  } else if (!value.trim()) deleteItem(id);
  else if (value !== it.text) changeWords(it, 'Edit text', { text: value });
}

function changeWords(it, label, patch) {
  recordPatch(it.id, label, valuesBefore(it, patch), patch);
  Object.assign(it, patch);
  scene.changed();
  save(it.id, patch);
}

// A text item that only exists in the page until something is typed.
export function newText(at) {
  select(null);
  const node = el('div', 'item text'), t = el('div', 'text');
  Object.assign(node.style, { left: at.x + 'px', top: at.y + 'px', width: '320px', zIndex: maxZ() + 1 });
  t.style.fontSize = '28px';
  node.append(t);
  world.append(node);
  updateEmpty();
  startEdit(t, (value) => {
    node.remove();
    updateEmpty();
    if (value.trim()) createText(value, at, 320);
  });
}

export async function createText(text, at, w) {
  try {
    const it = await api('POST', onBoard('/texts'), { text, x: Math.round(at.x), y: Math.round(at.y), w, page: state.currentPage });
    showAdded(it, 'Add text');
  } catch (err) {
    toast(err.message);
    updateEmpty();
  }
}

function wordTools(inner, it) {
  if (it.kind !== 'text') return inner.append(toolBtn(icon('caption', 17), 'Caption', () => editWords(it.id)));
  inner.append(
    toolBtn('<span class="aa sm">A</span>', 'Smaller text', () => setFont(it.id, 1 / 1.2)),
    toolBtn('<span class="aa lg">A</span>', 'Larger text', () => setFont(it.id, 1.2)),
    el('span', 'divider'),
    toolBtn(icon('pencil', 16), 'Edit text', () => editWords(it.id)),
  );
}

export function installWordTools() {
  hooks.itemTools.push(wordTools);
}

export function installRemoveTool() {
  hooks.itemTools.push((inner, it) => inner.append(toolBtn(icon('trash', 16), 'Remove', () => deleteItem(it.id), 'del')));
}
