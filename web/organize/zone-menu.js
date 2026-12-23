import { undoLog } from '../core/undo.js';
import { plural } from '../lib/format.js';
import { coarse, el, isMac, toast } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import * as popover from '../ui/popover.js';
import { patchTag, skipSwitch, switchRow, tagColors } from './tag-parts.js';
import { tagNamed } from './tags.js';
import { boardZones, dropZone, inZone, postZone, saveZone, zoneTag, zoning } from './zone-data.js';
import { labelOf } from './zone-layer.js';

export const menuIsOf = (id) => popover.current?.zone === id;

export function zoneMenu(id) {
  const label = labelOf(id);
  if (!label) return;
  popover.close();
  popover.open(label, { cls: 'lb-pop zone-menu' }, (root, panel) => {
    panel.zone = id;
    panel.refresh = () => render(id, root, () => { if (popover.current === panel) panel.refresh(); });
    panel.refresh();
  });
}

function render(id, root, after) {
  const z = boardZones().find((x) => x.id === id), t = z && zoneTag(z);
  if (!t || !labelOf(id)) return popover.close();
  const body = el('div', 'zone-body');
  const hint = coarse ? '' : isMac ? 'Or hold ⇧ while dragging' : 'Or hold Shift while dragging';
  body.append(
    nameField(id, t, after),
    tagColors(t, after),
    skipSwitch(t, after),
    switchRow('Move items with it', hint, zoning.carries, (v) => { zoning.carries = v; after(); }),
    el('div', 'zone-about', plural(inZone(z).length, 'item') + ' in this zone'),
    el('button', 'lb-del', {
      type: 'button', innerHTML: icon('trash', 15) + '<span>Delete zone</span><small>items stay</small>', onclick: () => deleteZone(id),
    }),
  );
  root.replaceChildren(body);
  popover.place();
}

function nameField(id, t, after) {
  const name = el('input', 'lb-name', { value: t.name, maxLength: 40, spellcheck: false, title: 'The tag this zone gives' });
  name.onkeydown = (e) => { if (e.key === 'Enter') { e.preventDefault(); name.blur(); } };
  name.onblur = async () => {
    const v = name.value.trim(), other = tagNamed(v);
    if (!v || v === t.name) name.value = t.name;
    else if (other && other.id !== t.id) {   // another tag's name: from now on it gives that one
      await changeTag(id, t, other);
      after();
    } else patchTag(t, { name: v }, after);
  };
  return name;
}

async function changeTag(id, from, to) {
  try {
    await saveZone(id, { tag: to.id });
    undoLog.record({ label: 'Change zone', undo: () => saveZone(id, { tag: from.id }), redo: () => saveZone(id, { tag: to.id }) });
  } catch (err) { toast(err.message); }
}

export async function deleteZone(id) {
  const z = boardZones().find((x) => x.id === id);
  if (!z) return;
  popover.close();
  try {
    await dropZone(id);
    undoLog.record({ label: 'Remove zone', undo: () => postZone(z), redo: () => dropZone(id) });
  } catch (err) { toast(err.message); }
}
