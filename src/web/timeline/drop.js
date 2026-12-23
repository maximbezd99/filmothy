// Board items dragged onto a timeline's tracks.

import { hooks } from '../core/hooks.js';
import { el } from '../ui/dom.js';
import { edit } from './edit.js';
import { scale, SNAP_PX, timeAt } from './layout.js';
import { fits, placing, snap, snapTo } from './model.js';
import { ctlAt } from './registry.js';

const PUTTABLE = ['image', 'video', 'text', 'audio'];

export function installDrop() {
  hooks.dragging.push((item, x, y) => light(laneAt(x, y, item), item, x));
  hooks.dropped.push((item, x, y) => {
    const at = laneAt(x, y, item);
    light(null);
    if (!at) return false;
    edit(at.ctl.id, [plan(at, item, x).op], 'Add clip');
    return true;
  });
}

// `track` is null if it fits on none: a new one is made for it.
function laneAt(x, y, it) {
  if (!PUTTABLE.includes(it.kind)) return null;
  const lane = document.elementsFromPoint(x, y).find((n) => n.classList?.contains('tl-lane'));
  const ctl = lane && ctlAt(lane);
  if (!ctl || ctl.id === it.id || !ctl.it.timeline) return null;
  const tl = ctl.it.timeline, here = tl.tracks.find((t) => t.id === lane.dataset.track);
  const ok = (t) => t && fits(it.kind, t.kind) && !t.locked;
  const track = ok(here) ? here : tl.tracks.find((t) => ok(t) && t.kind === here?.kind) || tl.tracks.find(ok) || null;
  return { ctl, lane, track };
}

function plan(at, it, x) {
  const { ctl, track } = at, tl = ctl.it.timeline;
  let s = timeAt(ctl, x);
  s = snapTo(tl, s, SNAP_PX / scale(ctl), ctl.player.t) ?? s;
  if (!track) return { op: { op: 'add_clip', item: it.id, track: 'new', start: snap(tl, s) } };
  return placing(tl, track, it, s);
}

let lit = null, ghost = null;
function light(at, it, x) {
  const lane = at && at.track ? at.ctl.panel.querySelector(`.tl-lane[data-track="${at.track.id}"]`) : at?.lane || null;
  if (lit !== lane) { lit?.classList.remove('drop'); lit = lane; lit?.classList.add('drop'); }
  document.body.classList.toggle('over-tracks', !!lane);
  if (!lane || !at.track) { ghost?.remove(); return; }
  const p = plan(at, it, x), k = scale(at.ctl);
  ghost ||= el('div', 'tl-ghost');
  ghost.classList.toggle('insert', p.insert);
  ghost.style.left = p.start * k + 'px';
  ghost.style.width = Math.max(4, p.duration * k) + 'px';
  ghost.textContent = p.insert ? 'Insert: what’s later moves along' : '';
  if (ghost.parentNode !== lane) lane.append(ghost);
}
