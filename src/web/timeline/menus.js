import { closeGap, makeRoom, remove, renameTrack, select, selectAfterClip, selectFrom, split, toggleTrack } from './actions.js';
import { clipOf } from './drag.js';
import { edit } from './edit.js';
import { ALT } from './keys.js';
import { timeAt } from './layout.js';
import { LINE, menu } from './menu.js';
import { gapAt, snap } from './model.js';
import { flush } from './moves.js';

export function trackMenu(ctl, t, anchor) {
  const { tracks } = ctl.it.timeline, i = tracks.indexOf(t);
  const change = (op, label) => edit(ctl.id, [{ ...op, track: t.id }], label);
  menu(anchor, [
    {
      label: 'Play only this track', run: () => toggleTrack(ctl, t, 'solo'), checked: !!t.solo,
      note: 'The others go quiet and dark, to hear or see this one alone. Click again to undo.',
    },
    LINE,
    { label: 'Rename…', run: () => renameTrack(ctl, t) },
    { label: t.locked ? 'Unlock' : 'Lock (no changes to its clips)', run: () => toggleTrack(ctl, t, 'locked') },
    { label: 'Move up', run: () => change({ op: 'move_track', to: i - 1 }, 'Move track'), disabled: i === 0 },
    { label: 'Move down', run: () => change({ op: 'move_track', to: i + 1 }, 'Move track'), disabled: i === tracks.length - 1 },
    { volume: t.volume ?? 1, set: (volume) => change({ op: 'update_track', volume }, 'Track volume') },
    { label: 'Remove track', run: () => change({ op: 'remove_track' }, 'Remove track'), danger: true },
  ]);
}

export function contextMenu(ctl, e) {
  const lane = e.target.closest('.tl-lane'), clip = e.target.closest('.tl-clip'), at = { x: e.clientX, y: e.clientY };
  e.preventDefault();
  flush(ctl);
  const c = clip && clipOf(ctl, clip.dataset.clip), track = ctl.it.timeline.tracks.find((t) => t.id === lane.dataset.track);
  if (c) clipMenu(ctl, c, at);
  else if (track) gapMenu(ctl, track, timeAt(ctl, e.clientX), at);
}

function clipMenu(ctl, c, at) {
  if (!ctl.sel.has(c.id)) select(ctl, [c.id]);
  const { tracks } = ctl.it.timeline, track = tracks.find((t) => t.clips.includes(c));
  const it = ctl.find(c), n = ctl.sel.size, one = n === 1, t = ctl.player.t;
  const under = tracks.flatMap((k) => k.clips).some((o) => ctl.sel.has(o.id) && t > o.start && t < o.start + o.duration);
  const change = (fields, label) => edit(ctl.id, [{ op: 'update_clip', clip: c.id, ...fields }], label);
  const seen = it?.kind === 'image' || it?.kind === 'video', heard = it?.kind === 'video' || it?.kind === 'audio';
  menu(at, [
    { label: one ? 'Split at playhead' : `Split ${n} clips at the playhead`, run: () => split(ctl), disabled: !under },
    ...(one && track.kind === 'video' && seen ? fitChoices(ctl.it.timeline, c, it, change) : []),
    ...(one && heard ? [LINE, { volume: c.volume ?? 1, set: (volume) => change({ volume }, 'Clip volume') }] : []),
    LINE,
    {
      label: 'Select this and what’s after it', run: () => selectAfterClip(ctl, c, false),
      note: `On ${track.name}: then drag them, or move them with , and ., to move all of it (${ALT}-click does this)`,
    },
    { label: '… on every track', run: () => selectAfterClip(ctl, c, true), note: `${ALT}-Shift-click` },
    LINE,
    { label: one ? 'Remove' : `Remove ${n} clips`, run: () => remove(ctl), danger: true },
    { label: one ? 'Remove and close the gap' : `Remove ${n} clips and close the gaps`, run: () => remove(ctl, true), danger: true },
  ]);
}

function fitChoices(tl, c, it, change) {
  const shape = it.iw && it.ih ? it.iw / it.ih : 0, frame = tl.width / tl.height;
  if (!shape || Math.abs(shape / frame - 1) < 0.01) {
    return [LINE, { heading: 'Picture', note: shape ? 'Same shape as the frame: it fills it exactly.' : '' }];
  }
  const wide = shape > frame, set = (fit) => () => change({ fit }, 'Clip fit');
  return [
    LINE,
    { heading: `Picture (${wide ? 'wider' : 'taller'} than the frame)` },
    {
      label: 'Whole picture', run: set('contain'), checked: c.fit !== 'cover',
      note: `All of it seen; bars ${wide ? 'above and below' : 'at the sides'} (the track below shows there, else black)`,
    },
    {
      label: 'Fill the frame', run: set('cover'), checked: c.fit === 'cover',
      note: `No bars; its ${wide ? 'left and right' : 'top and bottom'} edges are cut off`,
    },
  ];
}

function gapMenu(ctl, track, t, at) {
  const g = gapAt(track, t), long = g ? ` (${(g[1] - g[0]).toFixed(2).replace(/\.?0+$/, '')} s)` : '';
  menu(at, [
    {
      label: 'Close this gap' + long, run: () => closeGap(ctl, track, t), disabled: !g || track.locked,
      note: `What follows on ${track.name} moves back to meet what's before (or double-click the gap)`,
    },
    { label: 'Close it on every track', run: () => closeGap(ctl, track, t, true), disabled: !g, note: 'Everything after it moves back as one' },
    LINE,
    { label: 'Select everything after here', run: () => selectFrom(ctl, t, track), note: `On ${track.name}` },
    { label: '… on every track', run: () => selectFrom(ctl, t) },
    LINE,
    {
      label: 'Make a second of room here', run: () => makeRoom(ctl, snap(ctl.it.timeline, t), 1),
      note: 'Everything after it, on every track, a second later',
    },
  ]);
}

export function gapClicked(ctl, e) {
  const lane = e.target.closest?.('.tl-lane');
  if (!lane || e.target.closest('.tl-clip')) return;
  const track = ctl.it.timeline.tracks.find((t) => t.id === lane.dataset.track), t = timeAt(ctl, e.clientX);
  if (track && !track.locked && gapAt(track, t)) closeGap(ctl, track, t);
}
