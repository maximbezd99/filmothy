import { api } from '../core/api.js';
import { toast } from '../ui/dom.js';
import { renderStatusUrl, renderUrl } from './api.js';
import { edit } from './edit.js';
import { after, from } from './group.js';
import { scale, scrollTo } from './layout.js';
import { flush } from './moves.js';

const many = (n, one) => (n === 1 ? one : `${n} ${one.split(' ').pop()}s`);

// Nudges not sent yet go first, so that edits are made in the order they were done.
function send(ctl, ops, label) {
  flush(ctl);
  return edit(ctl.id, ops, label);
}

const clips = (ctl) => ctl.it.timeline.tracks.flatMap((k) => k.clips);

export function select(ctl, ids) {
  ctl.sel = new Set(ids);
  for (const [id, n] of ctl.clipNodes) n.classList.toggle('sel', ctl.sel.has(id));
}

export const selectAfterClip = (ctl, clip, everyTrack) => select(ctl, after(ctl.it.timeline, clip, everyTrack));

export const selectFrom = (ctl, at, track) => select(ctl, from(ctl.it.timeline, at, track ? [track.id] : null));

export function split(ctl) {
  const t = ctl.player.t, on = clips(ctl).filter((c) => ctl.sel.has(c.id) && t > c.start + 1e-6 && t < c.start + c.duration - 1e-6);
  if (!on.length) return toast(ctl.sel.size ? 'The playhead isn’t over a selected clip.' : 'Select a clip to split it at the playhead.');
  return send(ctl, on.map((c) => ({ op: 'split_clip', clip: c.id, at: t })), on.length === 1 ? 'Split clip' : `Split ${on.length} clips`);
}

export function remove(ctl, ripple) {
  if (!ctl.sel.size) return toast('Select a clip to remove it.');
  const gone = [...ctl.sel];
  select(ctl, []);
  return send(ctl, [{ op: 'remove_clips', clips: gone, ripple: !!ripple }], `Remove ${many(gone.length, 'clip')}`);
}

export const closeGap = (ctl, track, at, everyTrack) =>
  send(ctl, [{ op: 'close_gap', track: track.id, at, all_tracks: !!everyTrack }], 'Close gap');

export const makeRoom = (ctl, at, seconds) => send(ctl, [{ op: 'shift', at, by: seconds }], 'Make room');

export const addTrack = (ctl, kind) => send(ctl, [{ op: 'add_track', kind }], 'Add track');

const TOGGLED = {
  hidden: (t) => (t.hidden ? 'Show track' : 'Hide track'),
  muted: (t) => (t.muted ? 'Unmute track' : 'Mute track'),
  solo: (t) => (t.solo ? 'Play all tracks' : 'Play only one track'),
  locked: (t) => (t.locked ? 'Unlock track' : 'Lock track'),
};

export const toggleTrack = (ctl, t, key) => send(ctl, [{ op: 'update_track', track: t.id, [key]: !t[key] }], TOGGLED[key](t));

export async function renameTrack(ctl, t) {
  flush(ctl);
  const name = prompt('Track name', t.name);
  if (name && name.trim() && name !== t.name) await edit(ctl.id, [{ op: 'update_track', track: t.id, name: name.trim() }], 'Rename track');
}

export function zoom(ctl, by) {
  const z = Math.max(1, Math.min(64, ctl.zoom * by));
  if (z === ctl.zoom) return;
  const sc = ctl.scroll, x = ctl.player.t * scale(ctl) - sc.scrollLeft, seen = x >= 0 && x <= sc.clientWidth;
  ctl.zoom = z;
  ctl.draw();
  if (seen) scrollTo(ctl, ctl.player.t * scale(ctl) - x);
}

export function zoomToFit(ctl) {
  ctl.zoom = 1;
  ctl.draw();
  scrollTo(ctl, 0);
}

export async function exportVideo(ctl) {
  flush(ctl);
  try {
    const r = await api('POST', renderUrl(ctl.id), {});
    toast('Exporting… the video will appear beside the timeline.', 4000);
    for (;;) {
      await new Promise((ok) => setTimeout(ok, 1000));
      const s = await api('GET', renderStatusUrl(r.id));
      if (s.status === 'running') continue;
      if (s.status === 'done') toast(`Exported in ${s.took.toFixed(1)} s` + (s.warnings.length ? ` (${s.warnings.join('; ')})` : ''), 5000);
      else toast('The export ' + (s.status === 'stopped' ? 'was stopped' : 'failed: ' + s.error), 6000);
      return;
    }
  } catch (err) { toast('Couldn’t export: ' + err.message, 6000); }
}
