// Moves of clips shown before the server has made them, on top of the timeline as it last sent it, so
// that others' edits still show. A burst of nudges is one edit: one request, one step to undo.

import { toast } from '../ui/dom.js';
import { edit } from './edit.js';
import { free, moved, room, upTo } from './group.js';

const REST = 350;   // ms after the last nudge before they're sent

function shown(ctl) {
  const it = ctl.base;
  return ctl.moves.length && it.timeline ? { ...it, timeline: moved(it.timeline, ctl.moves) } : it;
}

export function redraw(ctl) {
  ctl.it = shown(ctl);
  const tl = ctl.it.timeline;
  if (!tl) return;
  if (ctl.sel.size) {
    const there = new Set(tl.tracks.flatMap((t) => t.clips.map((c) => c.id)));
    for (const id of ctl.sel) if (!there.has(id)) ctl.sel.delete(id);
  }
  if (!ctl.dragging) ctl.draw();
}

const named = (ids) => (ids.size === 1 ? 'Move clip' : `Move ${ids.size} clips`);

export function commit(ctl, ids, frames, tracks, label) {
  flush(ctl);
  const m = { ids: new Set(ids), frames, tracks };
  ctl.moves.push(m);
  redraw(ctl);
  return send(ctl, m, label);
}

function send(ctl, m, label) {
  m.sent = true;
  const fps = ctl.base.timeline.fps;
  const op = { op: 'move_clips', clips: [...m.ids], by: m.frames / fps };
  if (m.tracks) op.tracks = m.tracks;
  return edit(ctl.id, [op], label || named(m.ids), {
    early: true,
    settle: (made) => { ctl.moves = ctl.moves.filter((x) => x !== m); if (!made) redraw(ctl); },
  });
}

export function nudge(ctl, frames, tracks = 0) {
  if (!ctl.sel.size || !ctl.base.timeline) return;
  let m = ctl.moves[ctl.moves.length - 1];
  if (!m || m.sent || m.ids.size !== ctl.sel.size || [...ctl.sel].some((id) => !m.ids.has(id))) {
    flush(ctl);
    m = { ids: new Set(ctl.sel), frames: 0, tracks: 0 };
    ctl.moves.push(m);
  }
  // Room is looked for as it'll be once the moves before this one are made.
  const under = moved(ctl.base.timeline, ctl.moves.filter((x) => x !== m));
  if (tracks) {
    const r = room(under, m.ids, m.tracks + tracks);
    if (r.why || !free(r, m.frames)) toast(r.why ? `Can’t move them there: ${r.why}.` : 'There’s something in the way on that track.', 2000);
    else m.tracks += tracks;
  } else {
    const r = room(under, m.ids, m.tracks);
    const f = r.why ? m.frames : upTo(r, m.frames, m.frames + frames);
    if (f === m.frames) toast(
      r.why ? `Can’t move them: ${r.why}.`
        : frames < 0 && m.frames <= r.lo ? 'They’re at the start.' : 'Something’s in the way.',
      1500);
    m.frames = f;
  }
  redraw(ctl);
  clearTimeout(ctl.resting);
  ctl.resting = setTimeout(() => flush(ctl), REST);
}

export function flush(ctl) {
  clearTimeout(ctl.resting);
  const m = ctl.moves[ctl.moves.length - 1];
  if (!m || m.sent) return;
  if (m.frames || m.tracks) return send(ctl, m);
  ctl.moves.pop();   // nudged back to where they were
}

export const unsent = (ctl) => ctl.moves.some((m) => !m.sent);
