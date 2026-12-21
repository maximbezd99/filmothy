// A timeline's tracks under its preview: the transport bar, the ruler, a row per
// track (its controls on the left, its clips along it) and the playhead. Drawn again
// whenever the timeline changes; what you do here becomes edits (edit.js).

import { filesUrl, imageUrl } from '../core/api.js';
import { el } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { duration, timecode } from './model.js';

export const HEAD = 164;   // px of a track's controls
export const ROW = 28;    // px a track
export const RULER = 18;

// Seconds shown across the lanes at zoom 1 (some room after the end to add to).
export function span(tl) {
  return Math.max(10, duration(tl) * 1.15 + 1);
}

// px per second.
export const scale = (ctl) => ((ctl.panel.clientWidth || ctl.it.w) - HEAD) * ctl.zoom / span(ctl.it.timeline);

export function renderPanel(ctl) {
  const tl = ctl.it.timeline;
  const p = ctl.panel;
  const keep = p.querySelector('.tl-body')?.scrollTop || 0, left = p.querySelector('.tl-scroll')?.scrollLeft || 0;
  ctl.clipNodes ||= new Map();
  ctl.used = new Set();
  p.replaceChildren(bar(ctl, tl), body(ctl, tl));
  // (clips no longer there let go of; the rest kept, as they were: drawn again, nothing flickers)
  for (const id of [...ctl.clipNodes.keys()]) if (!ctl.used.has(id)) ctl.clipNodes.delete(id);
  p.querySelector('.tl-body').scrollTop = keep;
  p.querySelector('.tl-scroll').scrollLeft = left;
  showTime(ctl, ctl.player.t);
}

function btn(name, title, cls, onclick) {
  return el('button', 'tl-btn ' + cls, { type: 'button', title, innerHTML: icon(name, 15), onclick });
}

function bar(ctl, tl) {
  const b = el('div', 'tl-bar');
  ctl.playBtn = btn(ctl.player.playing ? 'pause' : 'play', 'Play (Space)', 'tl-play', () => ctl.player.toggle());
  ctl.clock = el('span', 'tl-clock');
  const zoom = (k) => () => { ctl.zoom = Math.max(1, Math.min(64, ctl.zoom * k)); renderPanel(ctl); };
  b.append(
    ctl.playBtn, ctl.clock,
    el('span', 'tl-meta', `${tl.width}×${tl.height} · ${tl.fps} fps`),
    el('span', 'tl-gap'),
    btn('cut', 'Split the selected clip at the playhead (S)', 'tl-split', () => ctl.act('split')),
    btn('trash', 'Remove the selected clip (Delete)', 'tl-del', () => ctl.act('remove')),
    btn('minus', 'Zoom out', 'tl-zoom', zoom(0.5)),
    btn('plus', 'Zoom in', 'tl-zoom', zoom(2)),
    el('button', 'tl-btn tl-add', { type: 'button', textContent: 'Export', title: 'Make it into a video file, put on the board beside the timeline', onclick: () => ctl.act('render') }),
  );
  return b;
}

function body(ctl, tl) {
  const k = scale(ctl);
  const width = Math.max(span(tl) * k, 10);
  const heads = el('div', 'tl-heads');
  heads.append(el('div', 'tl-corner'));
  const inner = el('div', 'tl-inner');
  inner.style.width = width + 'px';
  inner.append(ruler(tl, k, width));
  for (const t of tl.tracks) {
    heads.append(head(ctl, tl, t));
    inner.append(lane(ctl, tl, t, k));
  }
  // (more tracks: under the last one)
  const more = el('div', 'tl-more');
  more.append(
    el('button', 'tl-btn tl-add', { type: 'button', textContent: '+ Video track', title: 'Add a track for videos, pictures and texts (the top one is seen in front)', onclick: () => ctl.act('track', 'video') }),
    el('button', 'tl-btn tl-add', { type: 'button', textContent: '+ Audio track', title: 'Add a track for sounds (and videos\' sound alone)', onclick: () => ctl.act('track', 'audio') }));
  heads.append(more);
  ctl.line = el('div', 'tl-line');
  inner.append(ctl.line);
  const scroll = el('div', 'tl-scroll');
  scroll.append(inner);
  const b = el('div', 'tl-body');
  b.append(heads, scroll);
  return b;
}

// Seconds marked along the top, at a step that leaves room for the numbers.
function ruler(tl, k, width) {
  const r = el('div', 'tl-ruler');
  const step = [0.1, 0.25, 0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600].find((s) => s * k >= 48) || 600;
  for (let t = 0; t * k < width; t += step) {
    const m = el('span', 'tl-tick', t >= 60 ? `${Math.floor(t / 60)}:${String(Math.round(t % 60)).padStart(2, '0')}` : `${+t.toFixed(2)}s`);
    m.style.left = t * k + 'px';
    r.append(m);
  }
  return r;
}

// A track's controls: its name, whether its picture shows (video tracks) and its sound is heard,
// and the rest in ⋯. A track set to play alone says so; the ones that then don't play are dimmed.
function head(ctl, tl, t) {
  const h = el('div', 'tl-head tl-' + t.kind + (t.locked ? ' locked' : '') + (silent(tl, t) ? ' off' : ''));
  h.dataset.track = t.id;
  const name = el('span', 'tl-name', t.name);
  name.title = `${t.name} (${t.kind} track). Double-click to rename` + (benched(tl, t) ? '. Not playing: another track plays alone' : '');
  name.ondblclick = () => ctl.act('rename', t);
  const toggle = (key, off, [on1, off1], [onTip, offTip]) => {
    const b = el('button', 'tl-tog tl-' + key + (off ? ' off' : ''), { type: 'button', innerHTML: icon(off ? off1 : on1, 13), title: off ? offTip : onTip });
    b.onclick = () => ctl.act('toggle', t, key);
    return b;
  };
  h.append(name);
  if (t.solo) {
    const b = el('button', 'tl-only', { type: 'button', textContent: 'only', title: 'Only this track plays. Click to play the others too' });
    b.onclick = () => ctl.act('toggle', t, 'solo');
    h.append(b);
  }
  h.append(
    t.kind === 'video' ? toggle('hidden', t.hidden, ['eye', 'eyeOff'], ['Its picture shows. Click to hide it', 'Its picture is hidden. Click to show it']) : el('span', 'tl-tog-none'),
    toggle('muted', t.muted, ['sound', 'mute'], ['Its sound is heard. Click to mute it', 'Muted. Click to hear it']),
    el('button', 'tl-tog tl-plus', { type: 'button', innerHTML: icon('plus', 13), disabled: !!t.locked, title: t.locked ? 'Locked' : `Add a ${t.kind === 'audio' ? 'sound or video' : 'video, picture or text'} from this page to this track, at the playhead`, onclick: (e) => ctl.act('pick', e.currentTarget, t) }),
    el('button', 'tl-tog', { type: 'button', innerHTML: icon('dots', 14), title: 'More: play only this track, rename, lock, move, volume, remove', onclick: (e) => ctl.act('trackMenu', t, e.currentTarget) }));
  return h;
}

// (another track is set to play alone, so this one doesn't play)
const benched = (tl, t) => !t.solo && tl.tracks.some((o) => o.solo);
// (nothing of it is seen or heard)
const silent = (tl, t) => benched(tl, t) || t.muted && (t.hidden || t.kind === 'audio');

function lane(ctl, tl, t, k) {
  const l = el('div', 'tl-lane tl-' + t.kind + (t.locked ? ' locked' : '') + (silent(tl, t) ? ' off' : t.hidden ? ' dim' : ''));
  l.dataset.track = t.id;
  // (empty: how to put something on it)
  if (!t.clips.length) l.append(el('span', 'tl-hint', t.locked ? 'Locked' : t.kind === 'audio' ? 'Drag a sound or a video here from the board, or press + on the left' : 'Drag a video, picture or text here from the board, or press + on the left'));
  for (const c of t.clips) l.append(clipNode(ctl, tl, c, k));
  return l;
}

// A clip's element: the one it had, if it looks the same (its picture isn't fetched and drawn
// again, which flickers), else a new one.
function clipNode(ctl, tl, c, k) {
  const it = ctl.find(c);
  const looks = [it?.kind, it?.file, it?.poster, c.from || 0, c.duration].join('|');
  let n = ctl.clipNodes.get(c.id);
  if (!n || n._looks !== looks) {
    n = el('div');
    n._looks = looks;
    n.dataset.clip = c.id;
    look(n, it, c);
    n.append(el('span', 'tl-clip-name'), el('i', 'tl-trim l'), el('i', 'tl-trim r'));
    ctl.clipNodes.set(c.id, n);
  }
  ctl.used.add(c.id);
  n.className = 'tl-clip' + (it ? ' k-' + it.kind : ' missing') + (ctl.sel === c.id ? ' sel' : '');
  n.style.left = c.start * k + 'px';
  n.style.width = Math.max(2, c.duration * k) + 'px';
  n.title = `${label(it)} — ${timecode(tl, c.start)} to ${timecode(tl, c.start + c.duration)}` + (it ? '' : ' (its item is gone)');
  n.firstChild.textContent = label(it);
  return n;
  return l;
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
  ctl.clock.textContent = `${timecode(tl, t)} / ${timecode(tl, duration(tl))}`;
  if (ctl.line) ctl.line.style.left = t * scale(ctl) + 'px';
  const playing = ctl.player.playing;
  if (ctl.playBtn._playing !== playing) {
    ctl.playBtn._playing = playing;
    ctl.playBtn.innerHTML = icon(playing ? 'pause' : 'play', 15);
    ctl.playBtn.title = playing ? 'Pause (Space)' : 'Play (Space)';
  }
}
