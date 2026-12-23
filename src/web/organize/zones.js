import { hooks } from '../core/hooks.js';
import { state } from '../core/state.js';
import { $, isTyping } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { modalOpen } from '../ui/modal.js';
import { keepBusyZones, pageZones, savedNow, zoning } from './zone-data.js';
import { pressZone } from './zone-drag.js';
import { layZones, pointZone, renderZones, selectZone, zoneAt, zoneLayer } from './zone-layer.js';
import { drawZone, drawing, forgetDraft } from './zone-make.js';
import { deleteZone, zoneMenu } from './zone-menu.js';

function onKey(e) {
  if (!state.board || state.editing || isTyping(e) || modalOpen()) return;
  if (e.key === 'Escape' && drawing()) { e.preventDefault(); forgetDraft(); }
  else if (e.key === 'Escape' && zoning.selected) selectZone(null);
  else if ((e.key === 'Delete' || e.key === 'Backspace') && zoning.selected && !state.selectedId && !state.locked) {
    e.preventDefault();
    deleteZone(zoning.selected);
  }
}

function followNames() {
  const at = (e) => {
    const grip = e.target.closest('.zone-label, .zone-grip');
    return grip && { grip, id: grip.parentElement.dataset.zone, how: grip.dataset.e || 'move' };
  };
  zoneLayer.addEventListener('pointerdown', (e) => {
    const on = at(e);
    if (on) pressZone(e, on.grip, on.id, on.how);
  });
  zoneLayer.addEventListener('keydown', (e) => {
    const on = at(e);
    if (e.key !== 'Enter' || !on) return;
    e.preventDefault();
    selectZone(on.id);
    zoneMenu(on.id);
  });
}

function followBoard() {
  hooks.received.push(keepBusyZones);
  hooks.busy.push(() => [...savedNow(), ...(zoning.drag?.ids || [])]);
  // They count as content: one that has nothing in it yet can be gone to.
  hooks.content.push(() => pageZones().map((z) => ({ x0: z.x, y0: z.y, x1: z.x + z.w, y1: z.y + z.h })));
  hooks.viewMoved.push((starts) => { if (starts) zoning.pointed = null; layZones(); });
  hooks.offItems.push((x, y) => {
    const id = x === undefined ? null : zoneAt(x, y);
    pointZone(id);
    return !!id;
  });
  hooks.boardShown.push(renderZones);
  hooks.tagsChanged.push(renderZones);
  hooks.pageShown.push(() => { drawZone(false); zoning.draft = zoning.selected = null; renderZones(); });
  hooks.locked.push((v) => { if (v) { drawZone(false); selectZone(null); } });
  matchMedia('(prefers-color-scheme: dark)').addEventListener('change', renderZones);
}

export function install() {
  hooks.screen.push((s) => { if (zoning.selected) s.zone = zoning.selected; });
  $('#add-zone').insertAdjacentHTML('afterbegin', icon('zone', 18));
  $('#add-zone').onclick = () => drawZone(!drawing());
  // A press anywhere but on the zone or its menu lets go of it.
  document.addEventListener('pointerdown', (e) => {
    if (zoning.selected && !e.target.closest?.('.zone, .lb-pop, .float')) selectZone(null);
  }, true);
  document.addEventListener('keydown', onKey);
  followNames();
  followBoard();
}
