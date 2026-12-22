// A timeline's tracks under its preview: the transport bar, the ruler, a row per
// track (its controls on the left, its clips along it) and the playhead. Drawn again
// whenever the timeline changes, changing only what did: the elements are kept, so
// that a drag, a nudge or an assistant's edit costs only the clips it moved. What you
// do here becomes edits (edit.js).

import { filesUrl, imageUrl } from '../core/api.js';
import { el } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { duration, timecode } from './model.js';
import { label as qualityLabel } from './quality.js';

export const HEAD = 164;   // px of a track's controls
export const ROW = 28;    // px a track
export const RULER = 18;

// Seconds shown across the lanes at zoom 1: some room after the end to add to, rounded up (to 5 s
// when it's 10–50, 50 s when it's 100–500…), so that the lanes don't rescale with every frame
// the end moves (nudging the last clip moves it, not everything else).
export function span(tl) {
  const s = duration(tl) * 1.15 + 1, q = 10 ** Math.floor(Math.log10(s)) / 2;
  return Math.max(10, Math.ceil(s / q) * q);
}

// px per second.
export const scale = (ctl) => ((ctl.panel.clientWidth || ctl.it.w) - HEAD) * ctl.zoom / span(ctl.it.timeline);

export function renderPanel(ctl) {
  const tl = ctl.it.timeline;
  if (!ctl.inner) frame(ctl);
  ctl.sel ||= new Set();
  ctl.clipNodes ||= new Map();
  const meta = `${tl.width}×${tl.height} · ${tl.fps} fps`;
  if (ctl.meta.textContent !== meta) ctl.meta.textContent = meta;
  const k = ctl.k = scale(ctl), width = Math.max(span(tl) * k, 10);   // (k kept for the playhead, moved each frame while it plays)
  if (ctl.width !== width) { ctl.width = width; ctl.inner.style.width = width + 'px'; }
  if (ctl.rulerAt !== k + '|' + width) { ctl.rulerAt = k + '|' + width; ctl.ruler.replaceChildren(...ticks(k, width)); }
  const used = new Set(), heads = new Map(), lanes = new Map();
  tl.tracks.forEach((t, i) => {
    const h = head(ctl, tl, t), l = lane(ctl, tl, t, k, used);
    heads.set(t.id, h);
    lanes.set(t.id, l);
    // (in order: heads after the corner, lanes after the ruler)
    if (ctl.heads.children[i + 1] !== h) ctl.heads.insertBefore(h, ctl.heads.children[i + 1]);
    if (ctl.inner.children[i + 1] !== l) ctl.inner.insertBefore(l, ctl.inner.children[i + 1]);
  });
  // (tracks no longer there taken away; clips no longer there let go of)
  for (const [id, n] of ctl.headNodes || []) if (heads.get(id) !== n) n.remove();
  for (const [id, n] of ctl.laneNodes || []) if (lanes.get(id) !== n) n.remove();
  ctl.headNodes = heads;
  ctl.laneNodes = lanes;
  for (const [id, n] of ctl.clipNodes) if (!used.has(id)) { n.remove(); ctl.clipNodes.delete(id); }
  showTime(ctl, ctl.player.t);
}

// The selection shown again (nothing else changed).
export function markSelection(ctl) {
  for (const [id, n] of ctl.clipNodes) n.classList.toggle('sel', ctl.sel.has(id));
}

function btn(name, title, cls, onclick) {
  return el('button', 'tl-btn ' + cls, { type: 'button', title, innerHTML: icon(name, 15), onclick });
}

// The parts that stay: the bar, and the body with the heads on the left and the lanes scrolling along.
function frame(ctl) {
  const p = ctl.panel;
  p.replaceChildren(bar(ctl), body(ctl));
}

function bar(ctl) {
  const b = el('div', 'tl-bar');
  ctl.playBtn = btn(ctl.player.playing ? 'pause' : 'play', 'Play (Space)', 'tl-play', () => ctl.player.toggle());
  ctl.clock = el('button', 'tl-clock', { type: 'button', title: 'Go to a time (G): type it, as 1:02.10 (frames after the dot), 62.4 (seconds) or +2 / -10f', onclick: () => ctl.act('goto') });
  ctl.meta = el('span', 'tl-meta');
  ctl.syncNote = el('span', 'tl-sync');
  b.append(
    ctl.playBtn, ctl.clock, ctl.meta, qualityLabel(ctl),
    el('span', 'tl-gap'), ctl.syncNote,
    btn('cut', 'Split the selected clips at the playhead (S)', 'tl-split', () => ctl.act('split')),
    btn('trash', 'Remove the selected clips (Delete; with Shift, closing the gaps)', 'tl-del', () => ctl.act('remove')),
    btn('minus', 'Zoom out (-)', 'tl-zoom', () => ctl.act('zoom', 0.5)),
    btn('plus', 'Zoom in (=)', 'tl-zoom', () => ctl.act('zoom', 2)),
    btn('expand', 'All of it in view (\\)', 'tl-fit', () => ctl.act('fit')),
    el('button', 'tl-btn tl-keys', { type: 'button', textContent: '?', title: 'Keys and mouse (?)', onclick: () => ctl.act('help') }),
    el('button', 'tl-btn tl-add', { type: 'button', textContent: 'Export', title: 'Make it into a video file, put on the board beside the timeline', onclick: () => ctl.act('render') }),
  );
  return b;
}

function body(ctl) {
  const heads = ctl.heads = el('div', 'tl-heads');
  heads.append(el('div', 'tl-corner'));
  const inner = ctl.inner = el('div', 'tl-inner');
  ctl.ruler = el('div', 'tl-ruler');
  inner.append(ctl.ruler);
  // (more tracks: under the last one)
  const more = el('div', 'tl-more');
  more.append(
    el('button', 'tl-btn tl-add', { type: 'button', textContent: '+ Video track', title: 'Add a track for videos, pictures and texts (the top one is seen in front)', onclick: () => ctl.act('track', 'video') }),
    el('button', 'tl-btn tl-add', { type: 'button', textContent: '+ Audio track', title: 'Add a track for sounds (and videos\' sound alone)', onclick: () => ctl.act('track', 'audio') }));
  heads.append(more);
  ctl.line = el('div', 'tl-line');
  inner.append(ctl.line);
  const scroll = ctl.scroll = el('div', 'tl-scroll');
  scroll.append(inner);
  const b = el('div', 'tl-body');
  b.append(heads, scroll);
  return b;
}

// Seconds marked along the top, at a step that leaves room for the numbers.
function ticks(k, width) {
  const out = [];
  const step = [0.1, 0.25, 0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600].find((s) => s * k >= 48) || 600;
  for (let t = 0; t * k < width; t += step) {
    const m = el('span', 'tl-tick', t >= 60 ? `${Math.floor(t / 60)}:${String(Math.round(t % 60)).padStart(2, '0')}` : `${+t.toFixed(2)}s`);
    m.style.left = t * k + 'px';
    out.push(m);
  }
  return out;
}

// A track's controls: its name, whether its picture shows (video tracks) and its sound is heard,
// and the rest in ⋯. A track set to play alone says so; the ones that then don't play are dimmed.
// (The one it had, if nothing it shows changed.)
function head(ctl, tl, t) {
  const looks = [t.name, t.kind, t.locked, t.solo, t.hidden, t.muted, benched(tl, t), silent(tl, t)].join('|');
  const old = ctl.headNodes?.get(t.id);
  if (old && old._looks === looks) { old._t = t; return old; }
  const h = el('div', 'tl-head tl-' + t.kind + (t.locked ? ' locked' : '') + (silent(tl, t) ? ' off' : ''));
  h._looks = looks;
  h._t = t;
  h.dataset.track = t.id;
  const now = () => h._t;   // (the track as it is when clicked)
  const name = el('span', 'tl-name', t.name);
  name.title = `${t.name} (${t.kind} track). Double-click to rename` + (benched(tl, t) ? '. Not playing: another track plays alone' : '');
  name.ondblclick = () => ctl.act('rename', now());
  const toggle = (key, off, [on1, off1], [onTip, offTip]) => {
    const b = el('button', 'tl-tog tl-' + key + (off ? ' off' : ''), { type: 'button', innerHTML: icon(off ? off1 : on1, 13), title: off ? offTip : onTip });
    b.onclick = () => ctl.act('toggle', now(), key);
    return b;
  };
  h.append(name);
  if (t.solo) {
    const b = el('button', 'tl-only', { type: 'button', textContent: 'only', title: 'Only this track plays. Click to play the others too' });
    b.onclick = () => ctl.act('toggle', now(), 'solo');
    h.append(b);
  }
  h.append(
    t.kind === 'video' ? toggle('hidden', t.hidden, ['eye', 'eyeOff'], ['Its picture shows. Click to hide it', 'Its picture is hidden. Click to show it']) : el('span', 'tl-tog-none'),
    toggle('muted', t.muted, ['sound', 'mute'], ['Its sound is heard. Click to mute it', 'Muted. Click to hear it']),
    el('button', 'tl-tog tl-plus', { type: 'button', innerHTML: icon('plus', 13), disabled: !!t.locked, title: t.locked ? 'Locked' : `Add a ${t.kind === 'audio' ? 'sound or video' : 'video, picture or text'} from this page to this track, at the playhead`, onclick: (e) => ctl.act('pick', e.currentTarget, now()) }),
    el('button', 'tl-tog', { type: 'button', innerHTML: icon('dots', 14), title: 'More: play only this track, rename, lock, move, volume, remove', onclick: (e) => ctl.act('trackMenu', now(), e.currentTarget) }));
  return h;
}

// (another track is set to play alone, so this one doesn't play)
const benched = (tl, t) => !t.solo && tl.tracks.some((o) => o.solo);
// (nothing of it is seen or heard)
const silent = (tl, t) => benched(tl, t) || t.muted && (t.hidden || t.kind === 'audio');

function lane(ctl, tl, t, k, used) {
  let l = ctl.laneNodes?.get(t.id);
  if (!l) { l = el('div'); l.dataset.track = t.id; }
  const cls = 'tl-lane tl-' + t.kind + (t.locked ? ' locked' : '') + (silent(tl, t) ? ' off' : t.hidden ? ' dim' : '');
  if (l.className !== cls) l.className = cls;
  // (empty: how to put something on it)
  const hint = !t.clips.length && (t.locked ? 'Locked' : t.kind === 'audio' ? 'Drag a sound or a video here from the board, or press + on the left' : 'Drag a video, picture or text here from the board, or press + on the left');
  if (hint && !l._hint) l.prepend(l._hint = el('span', 'tl-hint'));
  if (!hint && l._hint) { l._hint.remove(); l._hint = null; }
  if (hint && l._hint.textContent !== hint) l._hint.textContent = hint;
  // (in order along it, moving only those that aren't)
  let prev = l._hint;
  for (const c of t.clips) {
    const n = clipNode(ctl, tl, c, k), at = prev ? prev.nextSibling : l.firstChild;
    used.add(c.id);
    if (n !== at) l.insertBefore(n, at);
    prev = n;
  }
  return l;
}

// A clip's element: the one it had, if it looks the same (its picture isn't fetched and drawn
// again, which flickers), else a new one; only what changed is written.
function clipNode(ctl, tl, c, k) {
  const it = ctl.find(c);
  const looks = [it?.kind, it?.file, it?.poster, c.from || 0, c.duration].join('|');
  let n = ctl.clipNodes.get(c.id);
  if (!n || n._looks !== looks) {
    n?.remove();
    n = el('div');
    n._looks = looks;
    n.dataset.clip = c.id;
    look(n, it, c);
    n.append(el('span', 'tl-clip-name'), el('i', 'tl-trim l'), el('i', 'tl-trim r'));
    ctl.clipNodes.set(c.id, n);
  }
  const cls = 'tl-clip' + (it ? ' k-' + it.kind : ' missing') + (ctl.sel.has(c.id) ? ' sel' : '');
  if (n.className !== cls) n.className = cls;
  const left = c.start * k, w = Math.max(2, c.duration * k);
  if (n._left !== left) { n._left = left; n.style.left = left + 'px'; }
  if (n._w !== w) { n._w = w; n.style.width = w + 'px'; }
  const name = label(it), said = [name, c.start, c.duration, tl.fps].join('|');
  if (n._said !== said) {
    n._said = said;
    n.title = `${name} — ${timecode(tl, c.start)} to ${timecode(tl, c.start + c.duration)}` + (it ? '' : ' (its item is gone)');
    n.firstChild.textContent = name;
  }
  return n;
}

export function label(it) {
  if (!it) return 'missing';
  if (it.kind === 'text') return (it.text || '').trim().split(/\s+/).join(' ').slice(0, 40) || 'text';
  return it.caption || (it.file || '').split('/').pop().replace(/\.[^.]+$/, '');
}

// What a clip looks like: its picture, or its sound's shape.
function look(n, it, c) {
  if (!it) return;
  if (it.kind === 'video' && it.poster) n.style.backgroundImage = `url("${filesUrl(it.poster, 160)}")`;
  else if (it.kind === 'image') n.style.backgroundImage = `url("${imageUrl(it, 160)}")`;
  else if (it.kind === 'audio' && it.wave && it.seconds) {
    // (the part of the waveform the clip plays)
    const w = it.wave, from = c.from || 0, a = Math.floor((from / it.seconds) * w.length), b = Math.ceil(((from + c.duration) / it.seconds) * w.length);
    const bars = w.slice(a, Math.max(a + 1, b));
    const svg = `<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 ${bars.length} 100' preserveAspectRatio='none'>${bars.map((v, i) => `<rect x='${i + 0.15}' y='${50 - v / 5.4}' width='0.7' height='${Math.max(2, v / 2.7)}' fill='%23ffffff' fill-opacity='.55'/>`).join('')}</svg>`;
    n.style.backgroundImage = `url("data:image/svg+xml,${svg}")`;
  }
}

// The playhead and the clock at time t.
export function showTime(ctl, t) {
  const tl = ctl.it?.timeline;
  if (!tl || !ctl.clock) return;
  const said = `${timecode(tl, t)} / ${timecode(tl, duration(tl))}`;
  if (ctl.clock.textContent !== said) ctl.clock.textContent = said;
  // (each frame while it plays: the line moved without laying anything out again)
  if (ctl.line) ctl.line.style.transform = `translateX(${t * (ctl.k ?? scale(ctl))}px)`;
  const playing = ctl.player.playing;
  if (ctl.playBtn._playing !== playing) {
    ctl.playBtn._playing = playing;
    ctl.playBtn.innerHTML = icon(playing ? 'pause' : 'play', 15);
    ctl.playBtn.title = playing ? 'Pause (Space)' : 'Play (Space)';
  }
}
