// Clips moved on this page, shown at once, before the server has made the move: on top of
// the timeline as the server last sent it (so an assistant's edits meanwhile still show),
// sent as one move_clips edit, and let go of when its answer is shown, or when it's
// refused (they go back, and it says why). Nudges (, and .) add up into one move, sent
// when the keys rest a moment or something else is done: one request and one step to
// undo for a burst of presses, however slow the link.

import { toast } from '../ui/dom.js';
import { edit } from './edit.js';
import { free, moved, room, upTo } from './group.js';
import { renderPanel } from './panel.js';

const REST = 350;   // ms without a nudge that sends them

// The timeline item as shown: as the server has it, with the moves it hasn't made yet.
export function shown(ctl) {
  const it = ctl.base;
  return ctl.moves.length && it.timeline ? { ...it, timeline: moved(it.timeline, ctl.moves) } : it;
}

// Shown again, as it is now (selected clips no longer there let go of). Not while a clip is
// dragged: then once it's let go.
export function redraw(ctl) {
  ctl.it = shown(ctl);
  const tl = ctl.it.timeline;
  if (!tl) return;
  if (ctl.sel.size) {
    const there = new Set(tl.tracks.flatMap((t) => t.clips.map((c) => c.id)));
    for (const id of ctl.sel) if (!there.has(id)) ctl.sel.delete(id);
  }
  if (!ctl.dragging) renderPanel(ctl);
}

const named = (ids) => (ids.size === 1 ? 'Move clip' : `Move ${ids.size} clips`);

// Move clips `ids` `frames` along and `tracks` down (up if negative): shown at once, and sent.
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
    // (made: the answer, shown next, has it; refused: back where they were)
    settle: (made) => { ctl.moves = ctl.moves.filter((x) => x !== m); if (!made) redraw(ctl); },
  });
}

// The selected clips moved `frames` along, or `tracks` down: at once on the page, and sent with the
// moves before and after it, once the keys rest. They stop at what's in the way (and say so).
export function nudge(ctl, frames, tracks = 0) {
  if (!ctl.sel.size || !ctl.base.timeline) return;
  let m = ctl.moves[ctl.moves.length - 1];
  if (!m || m.sent || m.ids.size !== ctl.sel.size || [...ctl.sel].some((id) => !m.ids.has(id))) {
    flush(ctl);
    m = { ids: new Set(ctl.sel), frames: 0, tracks: 0 };
    ctl.moves.push(m);
  }
  // (where they can go: around what's there once the moves before this one are made)
  const under = moved(ctl.base.timeline, ctl.moves.filter((x) => x !== m));
  if (tracks) {
    const r = room(under, m.ids, m.tracks + tracks);
    if (r.why || !free(r, m.frames)) toast(r.why ? `Can’t move them there: ${r.why}.` : 'There’s something in the way on that track.', 2000);
    else m.tracks += tracks;
  } else {
    const r = room(under, m.ids, m.tracks);
    const f = r.why ? m.frames : upTo(r, m.frames, m.frames + frames);
    if (f === m.frames) toast(r.why ? `Can’t move them: ${r.why}.` : frames < 0 && m.frames <= r.lo ? 'They’re at the start.' : 'Something’s in the way.', 1500);
    m.frames = f;
  }
  redraw(ctl);
  clearTimeout(ctl.resting);
  ctl.resting = setTimeout(() => flush(ctl), REST);
}

// The nudges not sent yet, sent now (before something else is done).
export function flush(ctl) {
  clearTimeout(ctl.resting);
  const m = ctl.moves[ctl.moves.length - 1];
  if (!m || m.sent) return;
  if (m.frames || m.tracks) return send(ctl, m);
  ctl.moves.pop();   // (back where they were: nothing to send)
}

// Whether some of the clips shown haven't got to the server yet.
export const unsent = (ctl) => ctl.moves.some((m) => !m.sent);
