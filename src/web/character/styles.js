// The styles a character can be drawn in: the pack's, and the user's own, which are kept with the board.

import { api, onBoard } from '../core/api.js';
import { state } from '../core/state.js';
import { undoLog } from '../core/undo.js';

const own = () => state.board?.styles || [];

// All alike: { id, name, description, own }.
const builtIn = (pack) => pack.styles.map(({ id, label, description }) => ({ id, name: label, description, own: false }));
const mine = (s) => ({ ...s, own: true });

// One that was removed is still there for the characters that have it. Undefined if there's no such style.
export const styleOf = (pack, id) => [...builtIn(pack), ...own().map(mine)].find((s) => s.id === id);

// `chosen`: the id of the one it has now.
export const stylesFor = (pack, chosen) => [...builtIn(pack), ...own().filter((s) => !s.removed || s.id === chosen).map(mine)];

const url = (id) => onBoard('/styles/' + encodeURIComponent(id));

function keep(style) {
  const all = own(), known = all.some((s) => s.id === style.id);
  if (state.board) state.board.styles = known ? all.map((s) => (s.id === style.id ? style : s)) : [...all, style];
  return style;
}

const send = async (id, patch) => keep(await api('PATCH', url(id), patch));

function record(label, id, before, after) {
  undoLog.record({ label, undo: () => send(id, before), redo: () => send(id, after) });
}

export async function addStyle(name, description) {
  const style = keep(await api('POST', onBoard('/styles'), { name, description }));
  record('Add style', style.id, { removed: true }, { removed: false });
  return style;
}

export async function changeStyle(id, name, description) {
  const before = own().find((s) => s.id === id), after = await send(id, { name, description });
  record('Change style', id, { name: before.name, description: before.description }, { name: after.name, description: after.description });
  return after;
}

export async function removeStyle(id) {
  await send(id, { removed: true });
  record('Delete style', id, { removed: false }, { removed: true });
}
