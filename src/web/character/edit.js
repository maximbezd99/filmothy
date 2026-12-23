// The catalogue characters are made from, and changing what's chosen for one.

import { upsert } from '../board/draw.js';
import { saving } from '../board/sync.js';
import { api, onBoard } from '../core/api.js';
import { state } from '../core/state.js';
import { undoLog } from '../core/undo.js';
import { toast } from '../ui/dom.js';

const characterUrl = (id) => onBoard('/characters/' + encodeURIComponent(id));

const packs = new Map();   // id -> a promise of it

export function packOf(id) {
  if (!packs.has(id)) {
    const p = api('GET', '/api/packs/' + encodeURIComponent(id)).then(indexed);
    p.catch(() => packs.delete(id));   // asked for again next time
    packs.set(id, p);
  }
  return packs.get(id);
}

function indexed(pack) {
  for (const c of pack.categories) c.byId = new Map(c.items.map((i) => [i.id, i]));
  pack.hex = new Map(pack.colors.map((c) => [c.name, c.hex]));
  pack.byId = new Map(pack.categories.map((c) => [c.id, c]));
  return pack;
}

// Undefined if the pack doesn't have it (any more).
export const formatOf = (pack, c) => pack.formats.find((f) => f.id === c.format);

export const thumbUrl = (pack, item) => `/api/packs/${pack.id}/thumbs/${encodeURIComponent(item)}?v=${pack.version}`;

// In the pack's order: [{ category, item, trait }].
export const chosen = (pack, c) => pack.categories.flatMap((category) => {
  const trait = c.traits[category.id], item = trait && category.byId.get(trait.item);
  return item ? [{ category, item, trait }] : [];
});

const turns = new Map();   // id -> its last change (a promise): they're made one at a time

function turn(id, run) {
  const p = (turns.get(id) || Promise.resolve()).then(run);
  turns.set(id, p.catch(() => {}));
  return p;
}

async function send(id, body) {
  const out = await saving(id, () => api('PATCH', characterUrl(id), body)), it = state.all.get(id);
  if (it) { it.character = out.character; upsert(it); }
  return out;
}

// A change that puts back exactly this.
const back = (c) => ({ clear: true, style: c.style, format: c.format, note: c.note || '', traits: structuredClone(c.traits) });

// `label`: its name in the undo list. -> the character as it is then (with its prompt), or null
// if it couldn't be changed.
export const change = (id, body, label) => turn(id, async () => {
  const before = back(state.all.get(id).character), out = await send(id, body), after = back(out.character);
  undoLog.record({ label, undo: () => turn(id, () => send(id, before)), redo: () => turn(id, () => send(id, after)) });
  if (out.did?.length) toast(out.did.join('. ').replace(/^./, (c) => c.toUpperCase()), 4500);
  return out;
}).catch((err) => {
  toast('Couldn’t change the character: ' + err.message);
  return null;
});

export const viewOf = async (id) => { await turns.get(id); return api('GET', characterUrl(id)); };
