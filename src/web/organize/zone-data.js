// Zones: rectangles on a page that give their tag to everything in them (the server works out what: `zone_tags`).

import { catchUp } from '../board/sync.js';
import { api, onBoard } from '../core/api.js';
import { state } from '../core/state.js';
import { itemsIn } from '../lib/geometry.js';
import { boardTags } from './tags.js';

export const zoning = {
  selected: null,   // zone id
  pointed: null,    // zone id
  drag: null,       // { zone, ids } while one is moved or resized; `ids`: the items that move along
  draft: null,      // a new one, until it has a name: a zone with `color`, and `drawing` while it's drawn
  carries: false,   // moving a zone moves what's in it (Shift: the other way round)
};

export const boardZones = () => state.board?.zones || [];
export const pageZones = () => boardZones().filter((z) => z.page === state.currentPage);
export const zoneById = (id) => (zoning.draft?.id === id ? zoning.draft : boardZones().find((z) => z.id === id));
export const zoneTag = (z) => boardTags().find((t) => t.id === z.tag);
export const inZone = (z) => itemsIn(z, state.items.values());
export const boxOf = ({ x, y, w, h }) => ({ x, y, w, h });

const savingIds = new Map();   // zone or item id -> number of our saves in flight
export const savedNow = () => [...savingIds.keys()];

// Run a save; updates from outside leave zones and items `ids` alone meanwhile.
async function saving(ids, fn) {
  const at = state.board;
  for (const id of ids) savingIds.set(id, (savingIds.get(id) || 0) + 1);
  try { return await fn(); }
  finally {
    for (const id of ids) {
      const n = savingIds.get(id) - 1;
      if (n > 0) savingIds.set(id, n); else savingIds.delete(id);
    }
    // To learn which items have which tags now.
    if (state.board && state.board === at) await catchUp().catch((err) => console.debug('After saving a zone:', err));
  }
}

const zoneUrl = (id) => onBoard('/zones/' + encodeURIComponent(id));
export const saveZone = (id, patch) => saving([id, ...(patch.items || [])], () => api('PATCH', zoneUrl(id), patch));
export const postZone = (z) => saving([], () => api('POST', onBoard('/zones'), z));
export const dropZone = (id) => saving([], () => api('DELETE', zoneUrl(id)));

// Those dragged or being saved here are newer than what the server sent.
export function keepBusyZones(b) {
  const mine = new Map(boardZones().map((z) => [z.id, z]));
  b.zones = (b.zones || []).map((z) => ((zoning.drag?.zone.id === z.id || savingIds.has(z.id)) && mine.get(z.id)) || z);
}
