// The keys on a timeline's tracks (they're focused once clicked), what they are (? shows
// them), going to a time typed in, and the playhead kept in view as it plays.

import { el, isMac } from '../ui/dom.js';
import { select } from './drag.js';
import { from } from './group.js';
import { duration, snap, timecode } from './model.js';
import { flush, nudge } from './moves.js';
import { renderPanel, scale } from './panel.js';

const MOD = isMac ? '⌘' : 'Ctrl', ALT = isMac ? '⌥' : 'Alt';

// What's shown by ?: [keys, what they do], and headings.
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
  // (the arrows always move the playhead, as in other editors; , and . move what's selected, or,
  // with nothing selected, the playhead too. Shift: a second; with , and . that's < and >)
  const nudging = (frames) => () => (sel ? nudge(ctl, frames) : seek(p.t + frames * frame));
  const keys = {
    ' ': () => p.toggle(),
    k: () => p.pause(),
    ArrowLeft: () => seek(p.t - step * frame),
    ArrowRight: () => seek(p.t + step * frame),
    ArrowUp: () => sel && nudge(ctl, 0, -1),
    ArrowDown: () => sel && nudge(ctl, 0, 1),
    ',': nudging(-1), '.': nudging(1),
    '<': nudging(-tl.fps), '>': nudging(tl.fps),
    Home: () => seek(0),
    End: () => seek(p.end()),
    s: () => ctl.act('split'),
    Delete: () => ctl.act('remove', e.shiftKey),
    Backspace: () => ctl.act('remove', e.shiftKey),
    a: () => select(ctl, from(tl, p.t - 1e-6, e.shiftKey && sel ? tl.tracks.filter((t) => t.clips.some((c) => ctl.sel.has(c.id))).map((t) => t.id) : null)),
    g: () => ctl.act('goto'),
    '=': () => zoom(ctl, 2), '+': () => zoom(ctl, 2), '-': () => zoom(ctl, 0.5), _: () => zoom(ctl, 0.5),
    '\\': () => ctl.act('fit'),
    '?': () => ctl.act('help'),
  };
  let f = null;
  if (e.key === 'Escape' && open) f = closeHelp;
  else if (e.altKey && !mod && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) f = () => seek(edge(tl, p.t, e.key === 'ArrowRight' ? 1 : -1));
  else if (mod && !e.altKey && e.key.toLowerCase() === 'a') f = () => select(ctl, tl.tracks.flatMap((t) => t.clips.map((c) => c.id)));
  // (Esc: the selection let go of; with none, the board's own Esc, which lets go of the timeline)
  else if (e.key === 'Escape' && !sel) { ctl.panel.blur(); return; }
  else if (e.key === 'Escape') f = () => select(ctl, []);
  else if (!mod && !e.altKey) f = keys[e.key.length === 1 ? e.key.toLowerCase() : e.key] || keys[e.key];
  if (!f) return;
  e.preventDefault();
  e.stopPropagation();
  f();
}

// The clip edge (or 0, or the end) nearest before or after t (`d` -1 or 1).
function edge(tl, t, d) {
  let best = d > 0 ? duration(tl) : 0;
  for (const tr of tl.tracks) for (const c of tr.clips) for (const v of [c.start, c.start + c.duration]) {
    if (d > 0 ? v > t + 1e-6 && v < best : v < t - 1e-6 && v > best) best = v;
  }
  return best;
}

// Zoomed in or out, keeping the playhead where it is on the screen if it's in view.
export function zoom(ctl, by) {
  const z = Math.max(1, Math.min(64, ctl.zoom * by));
  if (z === ctl.zoom) return;
  const sc = ctl.scroll, x = ctl.player.t * scale(ctl) - sc.scrollLeft, seen = x >= 0 && x <= sc.clientWidth;
  ctl.zoom = z;
  renderPanel(ctl);
  if (seen) own(ctl, ctl.player.t * scale(ctl) - x);
}

// Scrolled along by the page (not the user).
export function own(ctl, left) {
  ctl.scroll.scrollLeft = left;
  ctl.ownScroll = ctl.scroll.scrollLeft;
}

// ---------- the playhead kept in view as it plays ----------

const LEFT_ALONE = 2000;   // ms after the user scrolls the tracks that they're left where they are

// Called as the playhead moves: playing, when it goes off the right of the tracks, having been in
// view, they turn the page, so it's on the left again. Not if the user just scrolled them, nor
// while it's out of view because they scrolled away to look at something else.
export function keepInView(ctl, t) {
  const sc = ctl.scroll;
  if (!sc) return;
  const x = t * scale(ctl), left = sc.scrollLeft, right = left + sc.clientWidth - 16;
  const was = ctl.headSeen;
  ctl.headSeen = x >= left && x <= right;
  if (ctl.headSeen || !was || x < left || !ctl.player.playing || performance.now() - (ctl.userScrolled || -1e9) < LEFT_ALONE) return;
  own(ctl, Math.max(0, x - 24));
  ctl.headSeen = true;
}

// The tracks scrolled: by the user, unless it's where the page put them.
export function scrolled(ctl) {
  if (ctl.scroll && ctl.scroll.scrollLeft !== (ctl.ownScroll ?? 0)) ctl.userScrolled = performance.now();
}

// ---------- going to a time ----------

// A typed time, on timeline tl: 1:02.10 (as the clock says: minutes, seconds, frames after the dot),
// 62.4 (seconds), 10f (frames); with + or -, from `now`. Null if it isn't one.
export function readTime(tl, text, now) {
  const s = text.trim().toLowerCase().replace(/\s+/g, '');
  const m = /^([+-]?)(?:(\d+):(\d{1,2})(?:[.:](\d{1,3}))?|(\d*\.?\d+)(f|s)?)$/.exec(s);
  if (!m) return null;
  const [, sign, min, sec, fr, num, unit] = m;
  const t = min != null ? +min * 60 + +sec + (+fr || 0) / tl.fps : unit === 'f' ? +num / tl.fps : +num;
  return snap(tl, Math.max(0, sign === '+' ? now + t : sign === '-' ? now - t : t));
}

// The clock as a box to type a time into; Enter goes there, Esc leaves it.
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

// ---------- the keys, shown ----------

let open = null;

export function closeHelp() {
  open?.remove();
  open = null;
}

export function help(ctl) {
  if (open) return closeHelp();
  const box = open = el('div', 'tl-help float');
  box.append(el('div', 'tl-help-title', 'Timeline keys and mouse'));
  const list = el('div', 'tl-help-list');
  for (const [k, what] of HELP) {
    if (!what) { list.append(el('div', 'tl-help-head', k)); continue; }
    list.append(el('kbd', '', k), el('span', '', what));
  }
  box.append(list);
  document.body.append(box);
  const r = ctl.panel.getBoundingClientRect(), w = box.offsetWidth, h = box.offsetHeight;
  box.style.left = Math.max(8, Math.min(innerWidth - w - 8, r.right - w)) + 'px';
  box.style.top = Math.max(8, Math.min(innerHeight - h - 8, r.top - h - 6 > 8 ? r.top - h - 6 : r.bottom + 6)) + 'px';
  box.addEventListener('pointerdown', (e) => e.stopPropagation());   // (a press anywhere else closes it: see item.js)
}
