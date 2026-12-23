import { el, isMac, MOD } from '../ui/dom.js';
import * as popover from '../ui/popover.js';
import { remove, select, split, zoom, zoomToFit } from './actions.js';
import { from } from './group.js';
import { edgeFrom, snap, timecode } from './model.js';
import { flush, nudge } from './moves.js';

export const ALT = isMac ? '⌥' : 'Alt';

const HELP = [
  ['Playing'],
  ['Space', 'Play or pause'],
  ['← →', 'A frame back or on, always; with Shift, a second'],
  [', .', 'The same, with nothing selected'],
  [`${ALT} ← →`, 'To the clip edge before or after'],
  ['Home End', 'To the start or the end'],
  ['G', 'Go to a time you type (or click the clock)'],
  ['Selecting'],
  ['Click', 'Select a clip (pressing alone selects nothing)'],
  [`Shift / ${MOD} click`, 'Add a clip, or take it away'],
  [`${ALT} click`, 'The clip and everything after it on its track (with Shift, on every track)'],
  ['Drag on a track', 'Select what the box touches'],
  ['A', 'Everything from the playhead on, every track (with Shift, the selected clips’ tracks)'],
  [`${MOD} A`, 'Select all'],
  ['Esc', 'Select nothing'],
  ['Changing'],
  [', .', 'Move the selected clips a frame (with Shift, a second); sent once the keys rest'],
  ['↑ ↓', 'Move them a track up or down'],
  ['Drag', 'Move the selection (or the clip); an end of a clip trims it'],
  [`${ALT} drag`, 'Move the clip and everything after it (with Shift, on every track)'],
  ['S', 'Split the selected clips at the playhead'],
  ['Delete', 'Remove the selected clips (with Shift, closing the gaps)'],
  ['Double-click a gap', 'Close it (right-click for more)'],
  [`${MOD} Z`, 'Undo (a burst of nudges is one step)'],
  ['View'],
  ['= -', 'Zoom in or out'],
  ['\\', 'All of it in view'],
  ['?', 'These keys'],
];

export function key(ctl, e) {
  const tl = ctl.it.timeline;
  if (!tl || e.target.closest('input')) return;
  const frame = 1 / tl.fps, p = ctl.player, mod = e.metaKey || e.ctrlKey, sel = ctl.sel.size > 0;
  const step = e.shiftKey ? tl.fps : 1;   // frames
  const seek = (t) => { flush(ctl); p.seek(snap(tl, Math.max(0, t))); };
  const nudging = (frames) => () => (sel ? nudge(ctl, frames) : seek(p.t + frames * frame));
  const keys = {
    ' ': () => p.toggle(),
    k: () => p.pause(),
    ArrowLeft: () => seek(p.t - step * frame),
    ArrowRight: () => seek(p.t + step * frame),
    ArrowUp: () => sel && nudge(ctl, 0, -1),
    ArrowDown: () => sel && nudge(ctl, 0, 1),
    ',': nudging(-1), '.': nudging(1),
    // Shift with , or .
    '<': nudging(-tl.fps), '>': nudging(tl.fps),
    Home: () => seek(0),
    End: () => seek(p.end()),
    s: () => split(ctl),
    Delete: () => remove(ctl, e.shiftKey),
    Backspace: () => remove(ctl, e.shiftKey),
    a: () => select(ctl, from(tl, p.t - 1e-6, e.shiftKey && sel ? tl.tracks.filter((t) => t.clips.some((c) => ctl.sel.has(c.id))).map((t) => t.id) : null)),
    g: () => goTo(ctl),
    '=': () => zoom(ctl, 2), '+': () => zoom(ctl, 2), '-': () => zoom(ctl, 0.5), _: () => zoom(ctl, 0.5),
    '\\': () => zoomToFit(ctl),
    '?': () => help(ctl),
  };
  let f = null;
  if (e.altKey && !mod && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) f = () => seek(edgeFrom(tl, p.t, e.key === 'ArrowRight' ? 1 : -1));
  else if (mod && !e.altKey && e.key.toLowerCase() === 'a') f = () => select(ctl, tl.tracks.flatMap((t) => t.clips.map((c) => c.id)));
  // With nothing selected, Esc is the board's: it lets go of the timeline.
  else if (e.key === 'Escape' && !sel) { ctl.panel.blur(); return; }
  else if (e.key === 'Escape') f = () => select(ctl, []);
  else if (!mod && !e.altKey) f = keys[e.key.length === 1 ? e.key.toLowerCase() : e.key] || keys[e.key];
  if (!f) return;
  e.preventDefault();
  e.stopPropagation();
  f();
}

// Reads 1:02.10 with frames after the dot, 62.4 seconds or 10f frames; + or - counts from `now`.
function readTime(tl, text, now) {
  const s = text.trim().toLowerCase().replace(/\s+/g, '');
  const m = /^([+-]?)(?:(\d+):(\d{1,2})(?:[.:](\d{1,3}))?|(\d*\.?\d+)(f|s)?)$/.exec(s);
  if (!m) return null;
  const [, sign, min, sec, fr, num, unit] = m;
  const t = min != null ? +min * 60 + +sec + (+fr || 0) / tl.fps : unit === 'f' ? +num / tl.fps : +num;
  return snap(tl, Math.max(0, sign === '+' ? now + t : sign === '-' ? now - t : t));
}

export function goTo(ctl) {
  const tl = ctl.it.timeline, clock = ctl.clock;
  if (!tl || !clock.isConnected || clock.hidden) return;
  const box = el('input', 'tl-goto', { value: timecode(tl, ctl.player.t), spellcheck: false, autocomplete: 'off', title: clock.title });
  clock.hidden = true;
  clock.after(box);
  box.select();
  let done = false;
  const close = () => { if (done) return; done = true; box.remove(); clock.hidden = false; ctl.panel.focus({ preventScroll: true }); };
  box.onkeydown = (e) => {
    e.stopPropagation();
    if (e.key === 'Escape') { e.preventDefault(); close(); }
    if (e.key !== 'Enter') return;
    e.preventDefault();
    const t = readTime(tl, box.value, ctl.player.t);
    if (t == null) { box.classList.add('bad'); return; }
    ctl.player.seek(t);
    close();
  };
  box.oninput = () => box.classList.remove('bad');
  box.onblur = close;
  box.addEventListener('pointerdown', (e) => e.stopPropagation());
  box.focus();
}

export function help(ctl) {
  popover.open(ctl.panel.querySelector('.tl-keys'), { cls: 'tl-help float', side: 'above', gap: 6, margin: 8 }, (box) => {
    const list = el('div', 'tl-help-list');
    for (const [k, what] of HELP) {
      if (what) list.append(el('kbd', '', k), el('span', '', what));
      else list.append(el('div', 'tl-help-head', k));
    }
    box.append(el('div', 'tl-help-title', 'Timeline keys and mouse'), list);
  });
}
