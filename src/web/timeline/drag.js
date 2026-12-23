// The pointer on the tracks: selecting, moving and trimming clips, and scrubbing.

import { toast } from '../ui/dom.js';
import { select } from './actions.js';
import { edit } from './edit.js';
import { after, nearest, room } from './group.js';
import { boardZoom, scale, SNAP_PX, timeAt } from './layout.js';
import { closest, edges, roomOf, snap, snapTo } from './model.js';
import { commit, flush, redraw } from './moves.js';

export const clipOf = (ctl, id) => {
  for (const t of ctl.it.timeline.tracks) for (const c of t.clips) if (c.id === id) return c;
  return null;
};

const cap = (s) => s.replace(/^./, (c) => c.toUpperCase()) + '.';

export function down(ctl, e) {
  e.stopPropagation();
  if (e.target.closest('button') || e.button !== 0) return;
  ctl.panel.focus({ preventScroll: true });
  if (!e.target.closest('.tl-inner')) return;
  flush(ctl);
  if (e.target.closest('.tl-ruler')) return scrub(ctl, e);
  const clipEl = e.target.closest('.tl-clip');
  if (!clipEl) return press(e, (m) => box(ctl, e, m), () => clickEmpty(ctl, e));
  const c = clipOf(ctl, clipEl.dataset.clip);
  if (!c) return;
  const end = e.target.classList.contains('tl-trim') && (e.target.classList.contains('l') ? 'left' : 'right');
  press(e, (m) => (end ? trim(ctl, e, c, clipEl, end, m) : drag(ctl, e, c, m)), () => click(ctl, e, c));
}

function press(e, drag, click) {
  const x0 = e.clientX, y0 = e.clientY;
  const move = (m) => { if (Math.abs(m.clientX - x0) + Math.abs(m.clientY - y0) < 3) return; end(); drag(m); };
  const up = () => { end(); click(); };
  const end = () => { removeEventListener('pointermove', move); removeEventListener('pointerup', up); removeEventListener('pointercancel', end); };
  addEventListener('pointermove', move);
  addEventListener('pointerup', up);
  addEventListener('pointercancel', end);
}

function follow(first, move, done) {
  const up = () => end(true);
  const esc = (k) => { if (k.key === 'Escape') { k.preventDefault(); k.stopPropagation(); end(false); } };
  const end = (kept) => {
    removeEventListener('pointermove', move);
    removeEventListener('pointerup', up);
    removeEventListener('pointercancel', cancel);
    removeEventListener('keydown', esc, true);
    done(kept);
  };
  const cancel = () => end(false);
  addEventListener('pointermove', move);
  addEventListener('pointerup', up);
  addEventListener('pointercancel', cancel);
  addEventListener('keydown', esc, true);
  move(first);
}

function click(ctl, e, c) {
  const tl = ctl.it.timeline, add = e.metaKey || e.ctrlKey;
  if (e.altKey) select(ctl, [...(add ? ctl.sel : []), ...after(tl, c, e.shiftKey)]);
  else if (e.shiftKey || add) {
    const s = new Set(ctl.sel);
    if (s.has(c.id)) s.delete(c.id); else s.add(c.id);
    select(ctl, s);
  } else select(ctl, [c.id]);
}

function clickEmpty(ctl, e) {
  ctl.player.seek(snap(ctl.it.timeline, timeAt(ctl, e.clientX)));
  if (!e.shiftKey && !e.metaKey && !e.ctrlKey && ctl.sel.size) select(ctl, []);
}

function box(ctl, e0, first) {
  const tl = ctl.it.timeline, k = scale(ctl), z = boardZoom(ctl);
  const keep = e0.shiftKey || e0.metaKey || e0.ctrlKey ? [...ctl.sel] : [];
  const rows = [...ctl.inner.querySelectorAll('.tl-lane')]
    .map((l) => [l.offsetTop, l.offsetTop + l.offsetHeight, tl.tracks.find((t) => t.id === l.dataset.track)]);
  const mark = document.createElement('div');
  mark.className = 'tl-marquee';
  ctl.inner.append(mark);
  const at = (ev) => { const r = ctl.inner.getBoundingClientRect(); return [(ev.clientX - r.left) / z, (ev.clientY - r.top) / z]; };
  const [x0, y0] = at(e0);
  follow(first, (m) => {
    const [x1, y1] = at(m), l = Math.max(0, Math.min(x0, x1)), r = Math.max(x0, x1), t = Math.min(y0, y1), b = Math.max(y0, y1);
    Object.assign(mark.style, { left: l + 'px', top: t + 'px', width: r - l + 'px', height: b - t + 'px' });
    const ids = new Set(keep);
    for (const [top, bottom, track] of rows) {
      if (!track || bottom < t || top > b) continue;
      for (const c of track.clips) if (c.start < r / k && c.start + c.duration > l / k) ids.add(c.id);
    }
    select(ctl, ids);
  }, () => mark.remove());
}

function scrub(ctl, e) {
  const go = (m) => ctl.player.seek(snap(ctl.it.timeline, timeAt(ctl, m.clientX)));
  follow(e, go, () => {});
}

function drag(ctl, e0, c, first) {
  const tl = ctl.it.timeline, fps = tl.fps, k = scale(ctl), z = boardZoom(ctl);
  const ids = e0.altKey ? after(tl, c, e0.shiftKey) : ctl.sel.has(c.id) ? new Set(ctl.sel) : new Set([c.id]);
  const rooms = new Map();
  const roomAt = (n) => { if (!rooms.has(n)) rooms.set(n, room(tl, ids, n)); return rooms.get(n); };
  if (roomAt(0).why) return toast(cap('Can’t move that: ' + roomAt(0).why), 2500);
  const lanes = [...ctl.inner.querySelectorAll('.tl-lane')], tops = lanes.map((l) => l.offsetTop);
  const from = tl.tracks.findIndex((t) => t.clips.includes(c));
  const nodes = [...ids].map((id) => ctl.clipNodes.get(id)).filter(Boolean);
  const to = edges(tl, ctl.player.t, ids), mine = [];
  for (const t of tl.tracks) for (const o of t.clips) if (ids.has(o.id)) mine.push(o.start, o.start + o.duration);
  let f = 0, n = 0;
  ctl.dragging = true;
  ctl.panel.classList.add('moving');
  for (const x of nodes) x.classList.add('lifted');
  follow(first, (m) => {
    const y = (m.clientY - ctl.inner.getBoundingClientRect().top) / z;
    const i = tops.findLastIndex((top) => y >= top);
    if (i >= 0 && y < tops[i] + lanes[i].offsetHeight && !roomAt(i - from).why) n = i - from;
    let dt = (m.clientX - e0.clientX) / z / k, at = null, best = SNAP_PX / k;
    for (const v of mine) {
      const t = closest(to, v + dt), d = Math.abs(t - v - dt);
      if (d < best) { best = d; at = [t, t - v]; }
    }
    if (at) dt = at[1];
    f = nearest(roomAt(n), Math.round(dt * fps));
    if (at && Math.abs(f / fps - dt) > 0.5 / fps) at = null;   // a clip in the way kept it off the edge
    const dx = (f / fps) * k, dy = tops[from + n] - tops[from];
    for (const x of nodes) x.style.transform = `translate(${dx}px, ${dy}px)`;
    snapLine(ctl, at && at[0], k);
  }, (kept) => {
    ctl.dragging = false;
    ctl.panel.classList.remove('moving');
    for (const x of nodes) { x.style.transform = ''; x.classList.remove('lifted'); }
    snapLine(ctl, null);
    if (kept && (f || n)) commit(ctl, ids, f, n, e0.altKey ? 'Move clips from there on' : null);
    else redraw(ctl);
  });
}

function snapLine(ctl, t, k) {
  if (t == null) { ctl.snapLine?.remove(); ctl.snapLine = null; return; }
  if (!ctl.snapLine) { ctl.snapLine = document.createElement('div'); ctl.snapLine.className = 'tl-snap'; }
  if (ctl.snapLine.parentNode !== ctl.inner) ctl.inner.append(ctl.snapLine);
  ctl.snapLine.style.left = t * k + 'px';
}

function trim(ctl, e0, c, clipEl, how, first) {
  const tl = ctl.it.timeline, k = scale(ctl), z = boardZoom(ctl);
  const track = tl.tracks.find((t) => t.clips.includes(c));
  if (track.locked) return toast(cap(`Can’t trim that: ${track.name} is locked`), 2500);
  const it = ctl.find(c);
  const timed = it && (it.kind === 'video' || it.kind === 'audio');
  const len = timed && it.seconds ? it.seconds : Infinity, from = c.from || 0;
  const frame = 1 / tl.fps, end = c.start + c.duration;
  const up1 = (t) => Math.ceil(t * tl.fps - 1e-6) / tl.fps, down1 = (t) => Math.floor(t * tl.fps + 1e-6) / tl.fps;
  const r = roomOf(track, c);
  const earliest = up1(Math.max(r.before, timed ? c.start - from : 0));
  const latest = down1(Math.min(r.after, timed ? c.start + len - from : Infinity));
  const to = { start: c.start, duration: c.duration, from };
  const near = (t) => snapTo(tl, t, SNAP_PX / k, ctl.player.t, c.id);
  ctl.dragging = true;
  follow(first, (m) => {
    const dt = (m.clientX - e0.clientX) / z / k;
    let at = null;
    if (how === 'left') {
      at = near(c.start + dt);
      to.start = Math.min(snap(tl, end - frame), Math.max(earliest, snap(tl, at ?? c.start + dt)));
      to.from = timed ? Math.max(0, from + (to.start - c.start)) : 0;
      to.duration = snap(tl, end - to.start);
      if (at != null && Math.abs(at - to.start) > 1e-6) at = null;
    } else {
      at = near(end + dt);
      to.duration = snap(tl, Math.min(latest, Math.max(c.start + frame, snap(tl, at ?? end + dt))) - c.start);
      if (at != null && Math.abs(at - c.start - to.duration) > 1e-6) at = null;
    }
    clipEl.style.left = to.start * k + 'px';
    clipEl.style.width = Math.max(2, to.duration * k) + 'px';
    snapLine(ctl, at, k);
  }, async (kept) => {
    snapLine(ctl, null);
    const op = { op: 'update_clip', clip: c.id };
    if (Math.abs(to.start - c.start) > 1e-6) op.start = to.start;
    if (Math.abs(to.duration - c.duration) > 1e-6) op.duration = to.duration;
    if (Math.abs(to.from - from) > 1e-6) op.from = to.from;
    clipEl._left = clipEl._w = null;   // styled by hand: makes the next draw write them
    // Dragging lasts until the server has it, so that no redraw puts the clip back meanwhile.
    if (kept && Object.keys(op).length > 2) await edit(ctl.id, [op], 'Trim clip');
    ctl.dragging = false;
    redraw(ctl);
  });
}
