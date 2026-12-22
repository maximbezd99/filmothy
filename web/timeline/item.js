// A timeline on the board: its preview (player.js) over its tracks (panel.js), and
// what you do with them — playing, selecting, moving and trimming clips (drag.js, keys.js),
// dropping board items onto tracks — made into edits (edit.js), shown before the server
// has made them where that's safe (moves.js).

import { api } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { state } from '../core/state.js';
import { el, toast } from '../ui/dom.js';
import { clipOf, down, select, timeAt } from './drag.js';
import { edit, onStatus } from './edit.js';
import { after, from } from './group.js';
import { menu } from './menu.js';
import { closeHelp, goTo, help, keepInView, key, own, scrolled, zoom } from './keys.js';
import { pick } from './picker.js';
import { clipAt, fits, placing, snap, snapTo } from './model.js';
import { flush, redraw, unsent } from './moves.js';
import { renderPanel, scale, showTime } from './panel.js';
import { show as showLook } from './quality.js';
import { Player } from './player.js';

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
  // (`base`: the item as the server sent it; `it`: as shown, with the moves it hasn't made yet)
  const ctl = { id: it.id, it, base: it, zoom: 1, sel: new Set(), moves: [], panel, note, find: clipItem };
  ctl.player = new Player(view, clipItem, (t) => { showTime(ctl, t); keepInView(ctl, t); });
  ctl.player.onLook = (look) => showLook(ctl, look);
  ctl.act = (what, ...a) => act(ctl, what, ...a);
  box._ctl = ctl;
  panel.addEventListener('pointerdown', (e) => down(ctl, e));
  panel.addEventListener('keydown', (e) => key(ctl, e));
  panel.addEventListener('wheel', (e) => wheel(ctl, e), { passive: false });
  panel.addEventListener('scroll', () => scrolled(ctl), true);
  panel.addEventListener('focusout', (e) => { if (!panel.contains(e.relatedTarget)) flush(ctl); });
  panel.addEventListener('dblclick', (e) => { e.stopPropagation(); gapClicked(ctl, e); });
  view.addEventListener('dblclick', (e) => { e.stopPropagation(); ctl.player.toggle(); });
  return box;
}

export function updateTimeline(node, it) {
  const ctl = node.querySelector('.tl')._ctl;
  ctl.base = it;
  const tl = it.timeline;
  ctl.note.hidden = !!tl;
  ctl.panel.hidden = !tl;
  if (!tl) {
    ctl.it = it;
    ctl.note.textContent = it.timeline_error || 'This timeline can’t be read.';
    return;
  }
  ctl.player.set(it);
  redraw(ctl);
}

// ---------- what the buttons do ----------

const many = (n, one) => (n === 1 ? one : `${n} ${one.split(' ').pop()}s`);
const ids = (ctl) => [...ctl.sel];

async function act(ctl, what, ...a) {
  flush(ctl);
  const tl = ctl.it.timeline, id = ctl.id;
  if (what === 'split') {
    const t = ctl.player.t, on = tl.tracks.flatMap((k) => k.clips).filter((c) => ctl.sel.has(c.id) && t > c.start + 1e-6 && t < c.start + c.duration - 1e-6);
    if (!on.length) return toast(ctl.sel.size ? 'The playhead isn’t over a selected clip.' : 'Select a clip to split it at the playhead.');
    await edit(id, on.map((c) => ({ op: 'split_clip', clip: c.id, at: t })), on.length === 1 ? 'Split clip' : `Split ${on.length} clips`);
  } else if (what === 'remove') {
    if (!ctl.sel.size) return toast('Select a clip to remove it.');
    const gone = ids(ctl);
    select(ctl, []);
    await edit(id, [{ op: 'remove_clips', clips: gone, ripple: !!a[0] }], `Remove ${many(gone.length, 'clip')}`);
  } else if (what === 'after') {
    select(ctl, a[0].id ? after(tl, a[0], a[1]) : from(tl, a[0].at, a[1] ? null : [a[0].track]));
  } else if (what === 'gap') {
    const [track, at, all] = a;
    await edit(id, [{ op: 'close_gap', track: track.id, at, all_tracks: !!all }], 'Close gap');
  } else if (what === 'space') {
    const [at, by, track] = a;
    await edit(id, [{ op: 'shift', at, by, ...(track ? { tracks: [track.id] } : {}) }], by > 0 ? 'Make room' : 'Take out room');
  } else if (what === 'track') {
    await edit(id, [{ op: 'add_track', kind: a[0] }], 'Add track');
  } else if (what === 'toggle') {
    const [t, k] = a;
    await edit(id, [{ op: 'update_track', track: t.id, [k]: !t[k] }], { hidden: t.hidden ? 'Show track' : 'Hide track', muted: t.muted ? 'Unmute track' : 'Mute track', solo: t.solo ? 'Play all tracks' : 'Play only one track', locked: t.locked ? 'Unlock track' : 'Lock track' }[k]);
  } else if (what === 'rename') {
    const name = prompt('Track name', a[0].name);
    if (name && name.trim() && name !== a[0].name) await edit(id, [{ op: 'update_track', track: a[0].id, name: name.trim() }], 'Rename track');
  } else if (what === 'fit') {
    ctl.zoom = 1;
    renderPanel(ctl);
    own(ctl, 0);
  } else if (what === 'trackMenu') trackMenu(ctl, ...a);
  else if (what === 'pick') pick(ctl, a[0], a[1]);
  else if (what === 'render') render(ctl);
  else if (what === 'help') help(ctl);
  else if (what === 'goto') goTo(ctl);
  else if (what === 'zoom') zoom(ctl, a[0]);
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

// A clip's menu (right-click): for it, or for the selection it's in.
function clipMenu(ctl, c, at) {
  if (!ctl.sel.has(c.id)) select(ctl, [c.id]);
  const id = ctl.id, track = ctl.it.timeline.tracks.find((t) => t.clips.includes(c));
  const it = clipItem(c), n = ctl.sel.size, t = ctl.player.t;
  const under = ctl.it.timeline.tracks.flatMap((k) => k.clips).some((o) => ctl.sel.has(o.id) && t > o.start && t < o.start + o.duration);
  menu({ ...at, of: ctl.panel }, [
    [n === 1 ? 'Split at playhead' : `Split ${n} clips at the playhead`, () => act(ctl, 'split'), !under],
    ...(n === 1 && track.kind === 'video' && (it?.kind === 'image' || it?.kind === 'video') ? fitChoices(ctl, c, it) : []),
    ...(n === 1 && (it?.kind === 'video' || it?.kind === 'audio') ? [['-'], ['volume', c.volume ?? 1, (v) => edit(id, [{ op: 'update_clip', clip: c.id, volume: v }], 'Clip volume')]] : []),
    ['-'],
    ['Select this and what’s after it', () => act(ctl, 'after', c, false), false, false, undefined, `On ${track.name}: then drag them, or move them with , and ., to move all of it (${altKey()}-click does this)`],
    ['… on every track', () => act(ctl, 'after', c, true), false, false, undefined, `${altKey()}-Shift-click`],
    ['-'],
    [n === 1 ? 'Remove' : `Remove ${n} clips`, () => act(ctl, 'remove'), false, true],
    [n === 1 ? 'Remove and close the gap' : `Remove ${n} clips and close the gaps`, () => act(ctl, 'remove', true), false, true],
  ]);
}

const altKey = () => (/Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent) ? '⌥' : 'Alt');

// The gap (or other empty part) of a track at time t: what to do with what's after it.
function gapMenu(ctl, track, t, at) {
  const g = gapAt(track, t);
  const gap = g ? ` (${(g[1] - g[0]).toFixed(2).replace(/\.?0+$/, '')} s)` : '';
  menu({ ...at, of: ctl.panel }, [
    ['Close this gap' + gap, () => act(ctl, 'gap', track, t), !g || track.locked, false, undefined, `What follows on ${track.name} moves back to meet what's before (or double-click the gap)`],
    ['Close it on every track', () => act(ctl, 'gap', track, t, true), !g, false, undefined, 'Everything after it moves back as one'],
    ['-'],
    ['Select everything after here', () => act(ctl, 'after', { at: t, track: track.id }, false), false, false, undefined, `On ${track.name}`],
    ['… on every track', () => act(ctl, 'after', { at: t }, true)],
    ['-'],
    ['Make a second of room here', () => act(ctl, 'space', snap(ctl.it.timeline, t), 1), false, false, undefined, 'Everything after it, on every track, a second later'],
  ]);
}

// The gap on a track around time t ([from, to]: between two clips, or from 0 to the first), if t is in one.
function gapAt(track, t) {
  if (clipAt(track, t)) return null;
  const next = track.clips.find((c) => c.start >= t);
  if (!next) return null;
  const before = track.clips.filter((c) => c.start + c.duration <= t + 1e-6).reduce((m, c) => Math.max(m, c.start + c.duration), 0);
  return next.start - before > 1e-6 ? [before, next.start] : null;
}

// A double-click on a gap closes it.
function gapClicked(ctl, e) {
  const lane = e.target.closest?.('.tl-lane');
  if (!lane || e.target.closest('.tl-clip')) return;
  const track = ctl.it.timeline.tracks.find((t) => t.id === lane.dataset.track), t = timeAt(ctl, e.clientX);
  if (track && !track.locked && gapAt(track, t)) act(ctl, 'gap', track, t);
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

// ---------- the wheel over the tracks ----------

// The wheel over the tracks: sideways (a trackpad swiped sideways, or Shift and a mouse wheel), it
// scrolls them along time, if they're longer than they show; up and down, it's the board's, as
// anywhere on it. Decided once a gesture (until the wheel rests a moment), by which way it starts:
// so the board and the tracks never take turns in one, and nothing goes on to the board when the
// tracks reach an end. Nothing needs selecting or clicking first.
const REST = 250;   // ms of no wheel that ends a gesture
function wheel(ctl, e) {
  if (e.ctrlKey || e.metaKey || state.spaceHeld) return;   // (zooming, or Space held: the board's)
  const now = performance.now(), along = ctl.scroll;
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

// ---------- how its edits are getting on ----------

const SLOW = 600;   // ms an edit waits for its answer before "Saving…" shows

// Said in the bar: nothing while edits get through quickly; "Saving…" when one takes a while;
// "Not getting through" while one is being sent again.
function said(id, s) {
  for (const n of document.querySelectorAll('.tl')) {
    const ctl = n._ctl;
    if (ctl?.id !== id || !ctl.syncNote) continue;
    clearTimeout(ctl.slow);
    const show = (text, cls) => { ctl.syncNote.textContent = text; ctl.syncNote.className = 'tl-sync' + (cls ? ' ' + cls : ''); };
    if (s.failing) show('Not getting through: trying again…', 'bad');
    else if (!s.waiting) show('', '');
    else if (ctl.syncNote.classList.contains('bad')) show('Saving…', 'on');
    else if (!ctl.syncNote.textContent) ctl.slow = setTimeout(() => show('Saving…', 'on'), SLOW);
    ctl.syncNote.title = s.failing ? 'The server can’t be reached just now; your changes are kept and sent again till they get there.' : '';
  }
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

// Every timeline's nudges not sent yet, sent now.
const flushAll = () => { for (const n of document.querySelectorAll('.tl')) if (n._ctl && unsent(n._ctl)) flush(n._ctl); };

export function install() {
  onStatus(said);
  // (anything else done first: undo, a click elsewhere… sends the nudges before it)
  addEventListener('pointerdown', flushAll, true);
  addEventListener('keydown', (e) => { if ((e.metaKey || e.ctrlKey) && /^[zy]$/i.test(e.key)) flushAll(); }, true);
  addEventListener('pointerdown', (e) => { if (!e.target.closest?.('.tl-help, .tl-keys')) closeHelp(); }, true);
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
    const lane = e.target.closest?.('.tl-lane'), box = lane?.closest('.tl'), ctl = box?._ctl;
    if (!ctl?.it.timeline) return;
    e.preventDefault();
    flush(ctl);
    const clipEl = e.target.closest('.tl-clip'), at = { x: e.clientX, y: e.clientY };
    const c = clipEl && clipOf(ctl, clipEl.dataset.clip), track = ctl.it.timeline.tracks.find((t) => t.id === lane.dataset.track);
    if (c) clipMenu(ctl, c, at);
    else if (track) gapMenu(ctl, track, timeAt(ctl, e.clientX), at);
  });
}

