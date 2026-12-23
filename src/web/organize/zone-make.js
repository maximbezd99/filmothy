import { select } from '../board/select.js';
import { toWorld } from '../core/screen.js';
import { state } from '../core/state.js';
import { undoLog } from '../core/undo.js';
import { plural } from '../lib/format.js';
import { $, el, stopEvent, toast, viewport } from '../ui/dom.js';
import * as popover from '../ui/popover.js';
import { offerCreate, searchField, tagMark } from './tag-parts.js';
import { createTag, nextTagColor, tagNamed, tagsLike } from './tags.js';
import { boxOf, dropZone, inZone, postZone, zoning } from './zone-data.js';
import { labelOf, placeZone, renderZones, selectZone, showCaught } from './zone-layer.js';

const SMALLEST = 24;   // px on screen

let sheet = null;   // over the whole board, while one can be drawn
export const drawing = () => !!sheet;

export function drawZone(on) {
  sheet?.remove();
  sheet = null;
  $('#add-zone').classList.toggle('on', on);
  if (!on) return;
  select(null);
  selectZone(null);
  popover.close();
  toast('Drag a rectangle around what belongs together', 2600);
  sheet = el('div', '', { id: 'zone-sheet', ondblclick: stopEvent, onpointerdown: start });
  viewport.append(sheet);
}

export function forgetDraft() {
  drawZone(false);
  zoning.draft = null;
  showCaught(null);
  renderZones();
}

function start(e) {
  e.stopPropagation();
  if (e.button !== 0 || zoning.draft) return;
  e.preventDefault();
  sheet.setPointerCapture(e.pointerId);
  const a = toWorld(e.clientX, e.clientY);
  const z = zoning.draft = { id: 'new', page: state.currentPage, tag: null, color: nextTagColor(), drawing: true, x: a.x, y: a.y, w: 0, h: 0 };
  renderZones();
  sheet.onpointermove = (m) => {
    const b = toWorld(m.clientX, m.clientY);
    z.x = Math.round(Math.min(a.x, b.x));
    z.y = Math.round(Math.min(a.y, b.y));
    z.w = Math.round(Math.abs(a.x - b.x));
    z.h = Math.round(Math.abs(a.y - b.y));
    placeZone(z);
    showCaught(z);
  };
  sheet.onpointerup = sheet.onpointercancel = (u) => {
    if (u.type === 'pointercancel' || Math.min(z.w, z.h) * state.view.s < SMALLEST) return forgetDraft();
    drawZone(false);
    showCaught(null);
    z.drawing = false;
    renderZones();
    nameZone(z);
  };
}

function nameZone(z) {
  popover.open(labelOf('new'), { cls: 'lb-pop lb-tags zone-new' }, (root, panel) => {
    const { field, input, list, create } = searchField(root, 'zone', 'Name this zone', 40);
    field.append(el('small', 'lb-from', plural(inZone(z).length, 'item')));
    let done = false;
    const finish = (name, tag) => {
      if (done) return;
      done = true;
      popover.close();
      make(z, name, tag);
    };
    const typed = () => {
      const name = input.value.trim();
      if (name) finish(name, tagNamed(name));
      return !!name;
    };
    panel.refresh = () => {
      const q = input.value.trim(), tags = tagsLike(q);
      list.replaceChildren(...tags.map((t) => {
        const row = el('div', 'lb-row'), pick = el('button', 'lb-toggle', { type: 'button', onclick: () => finish(t.name, t) });
        pick.append(...tagMark(t));
        row.append(pick);
        return row;
      }));
      list.hidden = !tags.length;
      offerCreate(create, !q || !!tagNamed(q), z.color, q, typed);
      popover.place();
    };
    input.oninput = panel.refresh;
    input.onkeydown = (e) => { if (e.key === 'Enter') { e.preventDefault(); typed(); } };
    // Closed some other way than with Escape: it's kept if it has a name by now.
    panel.onClose = () => { if (!done && (panel.cancelled || !typed())) { done = true; zoning.draft = null; renderZones(); } };
    panel.refresh();
  });
}

async function make(z, name, tag) {
  let made = null;
  try {
    const at = { tag: (tag || await createTag(name, z.color)).id, page: z.page, ...boxOf(z) };
    made = await postZone(at);
    undoLog.record({ label: 'Add zone', undo: () => dropZone(made.id), redo: () => postZone({ ...at, id: made.id }) });
  } catch (err) { toast(err.message); }
  zoning.draft = null;
  if (made) selectZone(made.id); else renderZones();
}
