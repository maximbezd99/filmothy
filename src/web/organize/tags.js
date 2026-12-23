import { upsert } from '../board/draw.js';
import { changeItem } from '../board/edit.js';
import { api, onBoard } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { state } from '../core/state.js';

const COLOR_ORDER = ['blue', 'green', 'orange', 'purple', 'pink', 'yellow', 'red', 'gray'];

export const boardTags = () => state.board?.tags || [];
export const tagsOf = (it) => it?.tags || [];           // its own
export const zoneTagsOf = (it) => it?.zone_tags || [];  // from the zones it's in

export const tagNamed = (name) => boardTags().find((t) => t.name.toLowerCase() === name.toLowerCase());
export const tagsLike = (text) => boardTags().filter((t) => t.name.toLowerCase().includes(text.toLowerCase()));

export function nextTagColor() {
  const used = new Set(boardTags().map((t) => t.color));
  return COLOR_ORDER.find((c) => !used.has(c)) || COLOR_ORDER[boardTags().length % COLOR_ORDER.length];
}

export function addTag(id, tagId) {
  const it = state.items.get(id);
  if (it && !tagsOf(it).includes(tagId)) changeItem(id, 'Add tag', { tags: [...tagsOf(it), tagId] });
}

export function toggleTag(id, tagId) {
  const it = state.items.get(id);
  if (!it) return;
  if (tagsOf(it).includes(tagId)) changeItem(id, 'Remove tag', { tags: tagsOf(it).filter((t) => t !== tagId) });
  else addTag(id, tagId);
}

export async function createTag(name, color) {
  const t = await api('POST', onBoard('/tags'), { name, color });
  if (state.board && !boardTags().some((x) => x.id === t.id)) state.board.tags = [...boardTags(), t];
  return t;
}

const changed = () => { for (const f of hooks.tagsChanged) f(); };
const tagUrl = (id) => onBoard('/tags/' + encodeURIComponent(id));

export async function updateTag(tagId, patch) {
  const t = await api('PATCH', tagUrl(tagId), patch);
  const mine = boardTags().find((x) => x.id === tagId);
  if (mine) Object.assign(mine, t?.id ? t : patch);
  changed();
}

// Its zones go too.
export async function deleteTag(tagId) {
  await api('DELETE', tagUrl(tagId));
  const b = state.board;
  if (!b) return;
  b.tags = boardTags().filter((t) => t.id !== tagId);
  b.zones = (b.zones || []).filter((z) => z.tag !== tagId);
  changed();
  for (const it of state.items.values()) {
    if (tagsOf(it).includes(tagId)) { it.tags = it.tags.filter((t) => t !== tagId); upsert(it); }
  }
}
