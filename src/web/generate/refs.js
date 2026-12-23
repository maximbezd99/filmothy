// The images a generation works from (`gen.refs`), always from the board. In a video the user picks each one's role.

import { imageUrl } from '../core/api.js';
import { gen } from '../core/state.js';
import { plural } from '../lib/format.js';
import { toast } from '../ui/dom.js';
import { promptBox, renderGenControls } from './controls.js';
import { modelInfo, modelLabel } from './models.js';

export const MAX_REFS = 16;
export const ROLES = { start: 'Start', end: 'End', ref: 'Reference' };
export const ROLE_HINTS = {
  start: 'The video begins on exactly this image',
  end: 'The video finishes on exactly this image',
  ref: 'Guides the look: a character, an object, a style',
};
export const MIX = 'A video takes either start/end frames or references, not both';

export const roleOf = (r) => (gen.mode === 'video' && r.role) || 'ref';
export const withRole = (role) => gen.refs.filter((r) => roleOf(r) === role);
export const hasFrames = () => gen.refs.some((r) => roleOf(r) !== 'ref');
export const startKey = () => withRole('start')[0]?.item ?? null;

export const rolesFor = (m) => Object.keys(ROLES).filter((r) => !m || { start: m.first_frame, end: m.last_frame, ref: m.max_references }[r]);

// The same image may be on several pages: all its ids.
export const sameImage = (it) => [it.id, ...(it.also_on || []).map((p) => p.id)];
export const refFromItem = (it) => ({ item: it.id, same: sameImage(it), thumb: imageUrl(it, 480), label: it.caption || 'Image from the board' });

export const refInput = (r) => ({ item: r.item });

// Prompts point at references by number (@Image1): when `change` moves them around, the prompt
// keeps pointing at the same pictures.
export function renumberRefs(change) {
  const before = withRole('ref').map((r) => r.item);
  change();
  const after = withRole('ref').map((r) => r.item);
  if (before.every((k, i) => after[i] === k)) return;
  promptBox.value = promptBox.value.replace(/@image(\d+)( ?)/gi, (all, n, space) => {
    const key = before[n - 1];
    if (!key) return all;
    const at = after.indexOf(key);
    return at < 0 ? '' : `@Image${at + 1}${space}`;
  });
}

function change(fn) {
  renumberRefs(fn);
  renderGenControls();
}

// As a frame, an image takes the place of the one that was there.
export function addRefs(list, role = 'ref') {
  let full = false;
  change(() => {
    if (role !== 'ref') {
      gen.refs = [...gen.refs.filter((r) => roleOf(r) !== role), { ...list[0], role }];
      return;
    }
    for (const r of list) {
      if (withRole('ref').some((x) => x.item === r.item || r.same?.includes(x.item))) continue;
      if (withRole('ref').length >= MAX_REFS) { full = true; break; }
      gen.refs.push({ ...r, role });
    }
  });
  if (full) toast(`At most ${MAX_REFS} reference images`);
}

export const removeRef = (r) => change(() => { gen.refs = gen.refs.filter((o) => o !== r); });

// Images `list` instead of the references there were; the frames stay.
export const setRefs = (list) => change(() => { gen.refs = [...list.map((r) => ({ ...r, role: 'ref' })), ...gen.refs.filter((r) => roleOf(r) !== 'ref')]; });

// If another image has that frame already, the two trade places.
export function setRole(r, role) {
  const was = roleOf(r);
  const now = (x) => (x === r ? role : role !== 'ref' && roleOf(x) === role ? was : null);
  change(() => { gen.refs = gen.refs.map((x) => (now(x) ? { ...x, role: now(x) } : x)); });
}

export function refsProblem() {
  const m = modelInfo(gen.model);
  if (!m) return '';
  const name = modelLabel(gen.model), n = withRole('ref').length, max = m.max_references;
  const frames = gen.mode === 'video' ? framesProblem(m, name) : '';
  if (frames) return frames;
  if (n && !max) return `${name} doesn't take reference images`;
  if (n > max) return `${name} takes at most ${plural(max, 'reference image')}`;
  if (n < m.min_references) return `${name} needs ${plural(m.min_references, 'reference image')}`;
  const missing = [...promptBox.value.matchAll(/@image(\d+)/gi)].find((x) => +x[1] < 1 || +x[1] > n);
  return missing ? `${missing[0]} isn't attached` : '';
}

function framesProblem(m, name) {
  const n = withRole('ref').length, max = m.max_references, start = withRole('start').length, end = withRole('end').length;
  if (n && !max) return `${name} doesn't take references — use the image as a start frame, or pick another model`;
  if (n && hasFrames()) return MIX;
  if (start && !m.first_frame) return `${name} can't start from an image${max ? ' — use it as a reference' : ''}`;
  if (end && !m.last_frame) return `${name} can't end on a given image`;
  return end && !start ? 'An end frame needs a start frame too' : '';
}
