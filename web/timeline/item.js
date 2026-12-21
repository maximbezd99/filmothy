// A timeline on the board: its preview (player.js) over its tracks (panel.js), and
// what you do with them — playing, scrubbing, moving and trimming clips, dropping
// board items onto tracks — made into edits (edit.js).

import { api } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { state } from '../core/state.js';
import { el, toast } from '../ui/dom.js';
import { edit } from './edit.js';
import { closeMenu, menu } from './menu.js';
import { pick } from './picker.js';
import { fits, placeNear, placing, roomOf, snap, snapTo } from './model.js';
import { renderPanel, scale, showTime } from './panel.js';
import { Player } from './player.js';

const dragging = new Set();   // timelines whose clips are being dragged (sync leaves them alone)
const SNAP_PX = 8;

// The board item a clip shows (or another place of its file).
export function clipItem(c) {
  const it = state.all.get(c.item);
  if (it) return it;
  for (const o of state.all.values()) if (o.file === c.file) return o;
  return null;
}

export function buildTimeline(node, it) {
  const box = el('div', 'tl');
  const view = el('div', 'tl-view');   // (the preview: its layers are put in it by player.js)
  const panel = el('div', 'tl-panel', { tabIndex: 0 });
  const note = el('div', 'tl-note');
  box.append(view, note, panel);
  const ctl = { id: it.id, it, zoom: 1, sel: null, panel, note, find: clipItem };
  ctl.player = new Player(view, clipItem, (t) => showTime(ctl, t));
  ctl.act = (what, ...a) => act(ctl, what, ...a);
  box._ctl = ctl;
  panel.addEventListener('pointerdown', (e) => down(ctl, e));
  panel.addEventListener('keydown', (e) => key(ctl, e));
  panel.addEventListener('wheel', (e) => wheel(ctl, e), { passive: false });
  panel.addEventListener('dblclick', (e) => e.stopPropagation());
  view.addEventListener('dblclick', (e) => { e.stopPropagation(); ctl.player.toggle(); });
  return box;
}

export function updateTimeline(node, it) {
  const ctl = node.querySelector('.tl')._ctl;
  ctl.it = it;
  const tl = it.timeline;
  ctl.note.hidden = !!tl;
  ctl.panel.hidden = !tl;
  if (!tl) {
    ctl.note.textContent = it.timeline_error || 'This timeline can’t be read.';
    return;
  }
  ctl.player.set(it);
  if (!dragging.has(it.id)) renderPanel(ctl);
}

// ---------- what the buttons do ----------

async function act(ctl, what, ...a) {
  const tl = ctl.it.timeline, id = ctl.id;
  const sel = ctl.sel && tl.tracks.some((t) => t.clips.some((c) => c.id === ctl.sel)) ? ctl.sel : null;
  if (what === 'split') {
    if (!sel) return toast('Select a clip to split it at the playhead.');
    await edit(id, [{ op: 'split_clip', clip: sel, at: ctl.player.t }], 'Split clip');
  } else if (what === 'remove') {
    if (!sel) return toast('Select a clip to remove it.');
    ctl.sel = null;
    await edit(id, [{ op: 'remove_clip', clip: sel, ripple: !!a[0] }], 'Remove clip');
  } else if (what === 'track') {
    await edit(id, [{ op: 'add_track', kind: a[0] }], 'Add track');
  } else if (what === 'toggle') {
    const [t, k] = a;
    await edit(id, [{ op: 'update_track', track: t.id, [k]: !t[k] }], { hidden: t.hidden ? 'Show track' : 'Hide track', muted: t.muted ? 'Unmute track' : 'Mute track', solo: t.solo ? 'Play all tracks' : 'Play only one track', locked: t.locked ? 'Unlock track' : 'Lock track' }[k]);
  } else if (what === 'rename') {
    const name = prompt('Track name', a[0].name);
    if (name && name.trim() && name !== a[0].name) await edit(id, [{ op: 'update_track', track: a[0].id, name: name.trim() }], 'Rename track');
  } else if (what === 'trackMenu') trackMenu(ctl, ...a);
  else if (what === 'pick') pick(ctl, a[0], a[1]);
  else if (what === 'render') render(ctl);
}

function trackMenu(ctl, t, anchor) {
  const tl = ctl.it.timeline, i = tl.tracks.indexOf(t), id = ctl.id;
  menu(anchor, [
    ['Play only this track', () => act(ctl, 'toggle', t, 'solo'), false, false, !!t.solo, 'The others go quiet and dark, to hear or see this one alone. Click again to undo.'],
    ['-'],
    ['Rename…', () => act(ctl, 'rename', t)],
    [t.locked ? 'Unlock' : 'Lock (no changes to its clips)', () => act(ctl, 'toggle', t, 'locked')],
    ['Move up', () => edit(id, [{ op: 'move_track', track: t.id, to: i - 1 }], 'Move track'), i === 0],
    ['Move down', () => edit(id, [{ op: 'move_track', track: t.id, to: i + 1 }], 'Move track'), i === tl.tracks.length - 1],
    ['volume', t.volume ?? 1, (v) => edit(id, [{ op: 'update_track', track: t.id, volume: v }], 'Track volume')],
    ['Remove track', () => edit(id, [{ op: 'remove_track', track: t.id }], 'Remove track'), false, true],
  ]);
}

function clipMenu(ctl, c, anchor) {
  const id = ctl.id, track = ctl.it.timeline.tracks.find((t) => t.clips.includes(c));
  const it = clipItem(c);
  menu(anchor, [
    ['Split at playhead', () => act(ctl, 'split'), !(ctl.player.t > c.start && ctl.player.t < c.start + c.duration)],
    ...(track.kind === 'video' && (it?.kind === 'image' || it?.kind === 'video') ? fitChoices(ctl, c, it) : []),
    ...(it?.kind === 'video' || it?.kind === 'audio' ? [['-'], ['volume', c.volume ?? 1, (v) => edit(id, [{ op: 'update_clip', clip: c.id, volume: v }], 'Clip volume')]] : []),
    ['-'],
    ['Remove', () => act(ctl, 'remove'), false, true],
    ['Remove and close the gap', () => act(ctl, 'remove', true), false, true],
  ]);
}

// A picture of another shape than the frame: all of it with bars, or the frame filled and its edges cut.
function fitChoices(ctl, c, it) {
  const tl = ctl.it.timeline, a = it.iw && it.ih ? it.iw / it.ih : 0, f = tl.width / tl.height;
  if (!a || Math.abs(a / f - 1) < 0.01) return [['-'], ['heading', 'Picture', a ? 'Same shape as the frame: it fills it exactly.' : '']];
  const wide = a > f, set = (fit) => () => edit(ctl.id, [{ op: 'update_clip', clip: c.id, fit }], 'Clip fit');
  return [['-'], ['heading', `Picture (${wide ? 'wider' : 'taller'} than the frame)`],
    ['Whole picture', set('contain'), false, false, c.fit !== 'cover', `All of it seen; bars ${wide ? 'above and below' : 'at the sides'} (the track below shows there, else black)`],
    ['Fill the frame', set('cover'), false, false, c.fit === 'cover', `No bars; its ${wide ? 'left and right' : 'top and bottom'} edges are cut off`]];
}

async function render(ctl) {
  try {
    const r = await api('POST', `/api/timelines/${encodeURIComponent(ctl.id)}/render`, {});
    toast('Exporting… the video will appear beside the timeline.', 4000);
    for (;;) {
      await new Promise((ok) => setTimeout(ok, 1000));
      const s = await api('GET', '/api/renders/' + r.id);
      if (s.status === 'running') continue;
      if (s.status === 'done') toast(`Exported in ${s.took.toFixed(1)} s` + (s.warnings.length ? ` (${s.warnings.join('; ')})` : ''), 5000);
      else toast('The export ' + (s.status === 'stopped' ? 'was stopped' : 'failed: ' + s.error), 6000);
      return;
    }
  } catch (err) { toast('Couldn’t export: ' + err.message, 6000); }
}

// ---------- the pointer on the tracks ----------

// The time at clientX in the lanes.
function timeAt(ctl, x) {
  const r = ctl.panel.querySelector('.tl-inner').getBoundingClientRect();
  return Math.max(0, (x - r.left) / zoomOf(ctl) / scale(ctl));
}

const zoomOf = (ctl) => ctl.panel.getBoundingClientRect().width / ctl.panel.offsetWidth || 1;

// The wheel over the tracks: sideways (a trackpad swiped sideways, or Shift and a mouse wheel), it
// scrolls them along time, if they're longer than they show; up and down, it's the board's, as
// anywhere on it. Decided once a gesture (until the wheel rests a moment), by which way it starts:
// so the board and the tracks never take turns in one, and nothing goes on to the board when the
// tracks reach an end. Nothing needs selecting or clicking first.
const REST = 250;   // ms of no wheel that ends a gesture
function wheel(ctl, e) {
  if (e.ctrlKey || e.metaKey || state.spaceHeld) return;   // (zooming, or Space held: the board's)
  const now = performance.now(), along = ctl.panel.querySelector('.tl-scroll');
  if (!along) return;
  if (!ctl.gesture || now - ctl.gesture.at > REST) {
    const sideways = e.shiftKey || Math.abs(e.deltaX) > Math.abs(e.deltaY);
    ctl.gesture = { mine: sideways && along.scrollWidth - along.clientWidth > 1 };
  }
  ctl.gesture.at = now;
  if (!ctl.gesture.mine) return;
  e.preventDefault();
  e.stopPropagation();
  const unit = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? along.clientWidth : 1;
  along.scrollLeft += (e.shiftKey && !e.deltaX ? e.deltaY : e.deltaX) * unit;   // (Shift and a mouse wheel: its turns)
}

function down(ctl, e) {
  e.stopPropagation();
  closeMenu();
  if (e.target.closest('button') || e.button > 0 && e.button !== 2) return;
  ctl.panel.focus({ preventScroll: true });
  const clipEl = e.target.closest('.tl-clip');
  const inLanes = e.target.closest('.tl-inner');
  if (!inLanes) return;
  if (!clipEl) {
    if (ctl.sel) { ctl.sel = null; renderPanel(ctl); }
    return scrub(ctl, e);
  }
  const c = ctl.it.timeline.tracks.flatMap((t) => t.clips).find((x) => x.id === clipEl.dataset.clip);
  if (!c) return;
  if (ctl.sel !== c.id) { ctl.sel = c.id; for (const n of ctl.panel.querySelectorAll('.tl-clip.sel')) n.classList.remove('sel'); clipEl.classList.add('sel'); }
  if (e.button === 2) return;
  const how = e.target.classList.contains('tl-trim') ? (e.target.classList.contains('l') ? 'left' : 'right') : 'move';
  drag(ctl, e, c, clipEl, how);
}

function scrub(ctl, e) {
  const go = (x) => ctl.player.seek(snap(ctl.it.timeline, timeAt(ctl, x)));
  go(e.clientX);
  const move = (m) => go(m.clientX);
  const up = () => { removeEventListener('pointermove', move); removeEventListener('pointerup', up); };
  addEventListener('pointermove', move);
  addEventListener('pointerup', up);
}

// Moving a clip (along its track, or to another of its kind) or trimming one end. A clip never
// cuts into another: moved, it stops against its neighbour, or goes to the nearest free stretch
// it fits; trimmed, an end goes no further than the next clip (or than its video goes).
function drag(ctl, e, c, clipEl, how) {
  const tl = ctl.it.timeline, k = scale(ctl), z = zoomOf(ctl);
  const track = tl.tracks.find((t) => t.clips.includes(c));
  const it = clipItem(c);
  const timed = it && (it.kind === 'video' || it.kind === 'audio');
  const len = timed && it.seconds ? it.seconds : Infinity, from = c.from || 0;
  const frame = 1 / tl.fps, x0 = e.clientX, end = c.start + c.duration;
  const up1 = (t) => Math.ceil(t * tl.fps - 1e-6) / tl.fps, down1 = (t) => Math.floor(t * tl.fps + 1e-6) / tl.fps;
  const room = roomOf(track, c);
  const earliest = up1(Math.max(room.before, timed ? c.start - from : 0));      // where its start can go
  const latest = down1(Math.min(room.after, timed ? c.start + len - from : Infinity));   // and its end
  const to = { start: c.start, duration: c.duration, from, track: track.id };
  let moved = false;
  dragging.add(ctl.id);
  const near = (t) => snapTo(tl, t, SNAP_PX / k, ctl.player.t, c.id);
  const move = (m) => {
    const dt = (m.clientX - x0) / z / k;
    if (!moved && Math.abs(m.clientX - x0) < 3) return;
    moved = true;
    if (how === 'move') {
      const row = document.elementsFromPoint(m.clientX, m.clientY).find((n) => n.classList?.contains('tl-lane'));
      const t2 = row && tl.tracks.find((t) => t.id === row.dataset.track);
      if (t2 && t2.kind === track.kind && it && fits(it.kind, t2.kind) && !t2.locked) to.track = t2.id;
      let s = Math.max(0, c.start + dt);
      const a = near(s), b = near(s + c.duration);
      if (a != null) s = a; else if (b != null) s = b - c.duration;
      to.start = snap(tl, placeNear(tl.tracks.find((t) => t.id === to.track), snap(tl, s), c.duration, c.id));
      clipEl.style.transform = `translateY(${(tl.tracks.findIndex((t) => t.id === to.track) - tl.tracks.indexOf(track)) * clipEl.parentNode.offsetHeight}px)`;
    } else if (how === 'left') {
      const s = near(c.start + dt) ?? c.start + dt;
      to.start = Math.min(snap(tl, end - frame), Math.max(earliest, snap(tl, s)));
      to.from = timed ? Math.max(0, from + (to.start - c.start)) : 0;
      to.duration = snap(tl, end - to.start);
    } else {
      const e2 = near(end + dt) ?? end + dt;
      to.duration = snap(tl, Math.min(latest, Math.max(c.start + frame, snap(tl, e2))) - c.start);
    }
    clipEl.style.left = to.start * k + 'px';
    clipEl.style.width = Math.max(2, to.duration * k) + 'px';
  };
  const up = async () => {
    removeEventListener('pointermove', move);
    removeEventListener('pointerup', up);
    const op = { op: 'update_clip', clip: c.id };
    if (Math.abs(to.start - c.start) > 1e-6) op.start = to.start;
    if (to.track !== track.id) op.track = to.track;
    if (Math.abs(to.duration - c.duration) > 1e-6) op.duration = to.duration;
    if (Math.abs(to.from - from) > 1e-6) op.from = to.from;
    if (!moved || Object.keys(op).length === 2) { dragging.delete(ctl.id); renderPanel(ctl); return; }   // (back where it was)
    const done = await edit(ctl.id, [op], how === 'move' ? 'Move clip' : 'Trim clip');
    dragging.delete(ctl.id);
    if (!done) renderPanel(ctl);
  };
  addEventListener('pointermove', move);
  addEventListener('pointerup', up);
}

function key(ctl, e) {
  const tl = ctl.it.timeline;
  if (!tl || e.target.closest('input')) return;
  const frame = 1 / tl.fps, p = ctl.player;
  const keys = {
    ' ': () => p.toggle(),
    k: () => p.pause(),
    ArrowLeft: () => p.seek(p.t - (e.shiftKey ? 1 : frame)),
    ArrowRight: () => p.seek(p.t + (e.shiftKey ? 1 : frame)),
    Home: () => p.seek(0),
    End: () => p.seek(p.end()),
    s: () => act(ctl, 'split'),
    Delete: () => act(ctl, 'remove', e.shiftKey),
    Backspace: () => act(ctl, 'remove', e.shiftKey),
  };
  // (Esc: a clip let go of; with none, the board's own Esc, which lets go of the timeline)
  if (e.key === 'Escape' && !ctl.sel) { ctl.panel.blur(); return; }
  if (e.key === 'Escape') keys.Escape = () => { ctl.sel = null; renderPanel(ctl); };
  const f = !e.metaKey && !e.ctrlKey && !e.altKey && keys[e.key.length === 1 ? e.key.toLowerCase() : e.key];
  if (!f) return;
  e.preventDefault();
  e.stopPropagation();
  f();
}

// ---------- putting board items on tracks ----------


// The lane of a timeline at a point (not the dragged item's own), and its track if `it` can go on it
// (else the first one it can, or none: a new track is made).
function laneAt(x, y, it) {
  const lane = document.elementsFromPoint(x, y).find((n) => n.classList?.contains('tl-lane'));
  const box = lane?.closest('.tl');
  if (!lane || !box || box._ctl.id === it.id || !box._ctl.it.timeline) return null;
  const tl = box._ctl.it.timeline, here = tl.tracks.find((t) => t.id === lane.dataset.track);
  const ok = (t) => t && fits(it.kind, t.kind) && !t.locked;
  // (else one of the same kind as the lane it's over, else any it can go on)
  const track = ok(here) ? here : tl.tracks.find((t) => ok(t) && t.kind === here?.kind) || tl.tracks.find(ok) || null;
  return { ctl: box._ctl, lane, track };
}

function dropPlan(at, it, x) {
  const { ctl, track } = at, tl = ctl.it.timeline;
  let s = timeAt(ctl, x);
  s = snapTo(tl, s, SNAP_PX / scale(ctl), ctl.player.t) ?? s;
  if (!track) return { op: { op: 'add_clip', item: it.id, track: 'new', start: snap(tl, s) } };
  return placing(tl, track, it, s);
}

// While a board item is dragged over a track: the lane lit, and a ghost where it would go.
let lit = null, ghost = null;
function light(at, it, x) {
  const lane = at && at.track ? at.ctl.panel.querySelector(`.tl-lane[data-track="${at.track.id}"]`) : at?.lane || null;
  if (lit !== lane) { lit?.classList.remove('drop'); lit = lane; lit?.classList.add('drop'); }
  document.body.classList.toggle('over-tracks', !!lane);   // (its toolbar out of the way of the timeline's)
  if (!lane || !at.track) { ghost?.remove(); return; }
  const plan = dropPlan(at, it, x), k = scale(at.ctl);
  ghost ||= el('div', 'tl-ghost');
  ghost.classList.toggle('insert', plan.insert);
  ghost.style.left = plan.start * k + 'px';
  ghost.style.width = Math.max(4, plan.duration * k) + 'px';
  ghost.textContent = plan.insert ? 'Insert: what’s later moves along' : '';
  if (ghost.parentNode !== lane) lane.append(ghost);
}

const PUTTABLE = ['image', 'video', 'text', 'audio'];

export function install() {
  hooks.busy.push(() => dragging);
  // (zoomed in on: the preview's frame again, as sharp as it's now shown)
  hooks.viewSettled.push(() => { for (const n of document.querySelectorAll('.tl')) n._ctl?.player.sharpen(); });
  hooks.dragging.push((item, x, y) => {
    const at = PUTTABLE.includes(item.kind) && laneAt(x, y, item);
    light(at || null, item, x);
  });
  hooks.dropped.push((item, x, y) => {
    const at = PUTTABLE.includes(item.kind) && laneAt(x, y, item);
    light(null);
    if (!at) return false;
    edit(at.ctl.id, [dropPlan(at, item, x).op], 'Add clip');
    return true;
  });
  addEventListener('contextmenu', (e) => {
    const clipEl = e.target.closest?.('.tl-clip');
    const box = clipEl?.closest('.tl');
    if (!box) return;
    e.preventDefault();
    const c = box._ctl.it.timeline.tracks.flatMap((t) => t.clips).find((x) => x.id === clipEl.dataset.clip);
    if (c) clipMenu(box._ctl, c, { x: e.clientX, y: e.clientY });
  });
}
