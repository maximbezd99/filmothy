// Which model characters are generated with.

import { request } from '../core/api.js';
import { gen } from '../core/state.js';
import { bestOf, loadModels } from '../generate/models.js';

export const SHAPE = '16:9';   // the reference sheet's: the server's `aspect_ratio`
const KEPT = 'character-model';

let loading = null;

// The image models and the settings, once.
export function load() {
  loading ||= Promise.all([
    gen.models || loadModels('image'),
    gen.settings || request('GET', '/api/settings').then((s) => { gen.settings = s; }),
  ]).finally(() => { loading = null; });
  return loading;
}

export const isLoaded = () => !!gen.models && !!gen.settings;

// Those that make a picture in that shape from words alone.
export const able = () => (gen.models || []).filter((m) => m.aspect_ratios.includes(SHAPE) && !m.min_references);

// The one chosen here before, else the one last used in the generate panel, else a good one.
export function current() {
  const list = able(), of = (id) => list.find((m) => m.id === id);
  let kept = null;
  try { kept = localStorage.getItem(KEPT); } catch {}
  return of(kept) || of(gen.settings?.model) || bestOf(list) || null;
}

export function choose(id) {
  try { localStorage.setItem(KEPT, id); } catch {}
}
