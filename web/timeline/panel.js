// A timeline's bar, ruler and tracks. Elements are kept between draws, so that a drag or an edit costs
// only the clips it moved.

import { filesUrl, imageUrl } from '../core/api.js';
import { el } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { addTrack, exportVideo, remove, renameTrack, split, toggleTrack, zoom, zoomToFit } from './actions.js';
import { goTo, help } from './keys.js';
import { scale, span } from './layout.js';
import { trackMenu } from './menus.js';
import { duration, lengthText, nameOf, timecode } from './model.js';
import { pick } from './picker.js';
import { qualityButton, showSize } from './quality.js';

export function renderPanel(ctl) {
  const tl = ctl.it.timeline;
  if (!ctl.inner) frame(ctl);
  const meta = `${tl.width}×${tl.height} · ${tl.fps} fps`;
  if (ctl.meta.textContent !== meta) ctl.meta.textContent = meta;
  const k = ctl.k = scale(ctl), width = Math.max(span(tl) * k, 10);
  if (ctl.width !== width) { ctl.width = width; ctl.inner.style.width = width + 'px'; }
  if (ctl.rulerAt !== k + '|' + width) { ctl.rulerAt = k + '|' + width; ctl.ruler.replaceChildren(...ticks(k, width)); }
  const used = new Set(), heads = new Map(), lanes = new Map();
  tl.tracks.forEach((t, i) => {
    const h = head(ctl, tl, t), l = lane(ctl, tl, t, k, used);
    heads.set(t.id, h);
    lanes.set(t.id, l);
    if (ctl.heads.children[i + 1] !== h) ctl.heads.insertBefore(h, ctl.heads.children[i + 1]);
    if (ctl.inner.children[i + 1] !== l) ctl.inner.insertBefore(l, ctl.inner.children[i + 1]);
  });
  for (const [id, n] of ctl.headNodes) if (heads.get(id) !== n) n.remove();
  for (const [id, n] of ctl.laneNodes) if (lanes.get(id) !== n) n.remove();
  ctl.headNodes = heads;
  ctl.laneNodes = lanes;
  for (const [id, n] of ctl.clipNodes) if (!used.has(id)) { n.remove(); ctl.clipNodes.delete(id); }
  showTime(ctl, ctl.player.t);
}

function btn(name, title, cls, onclick) {
  return el('button', 'tl-btn ' + cls, { type: 'button', title, innerHTML: icon(name, 15), onclick });
}

function frame(ctl) {
  const p = ctl.panel;
  p.replaceChildren(bar(ctl), body(ctl));
}

function bar(ctl) {
  const b = el('div', 'tl-bar');
  ctl.playBtn = btn(ctl.player.playing ? 'pause' : 'play', 'Play (Space)', 'tl-play', () => ctl.player.toggle());
  ctl.clock = el('button', 'tl-clock', {
    type: 'button',
    title: 'Go to a time (G): type it, as 1:02.10 (frames after the dot), 62.4 (seconds) or +2 / -10f',
    onclick: () => goTo(ctl)
  });
  ctl.meta = el('span', 'tl-meta');
  ctl.qual = qualityButton(ctl);
  showSize(ctl.qual, ctl.player.sizeReport());
  ctl.syncNote = el('span', 'tl-sync');
  b.append(
    ctl.playBtn, ctl.clock, ctl.meta, ctl.qual,
    el('span', 'tl-gap'), ctl.syncNote,
    btn('cut', 'Split the selected clips at the playhead (S)', 'tl-split', () => split(ctl)),
    btn('trash', 'Remove the selected clips (Delete; with Shift, closing the gaps)', 'tl-del', () => remove(ctl)),
    btn('minus', 'Zoom out (-)', 'tl-zoom', () => zoom(ctl, 0.5)),
    btn('plus', 'Zoom in (=)', 'tl-zoom', () => zoom(ctl, 2)),
    btn('expand', 'All of it in view (\\)', 'tl-fit', () => zoomToFit(ctl)),
    el('button', 'tl-btn tl-keys', { type: 'button', textContent: '?', title: 'Keys and mouse (?)', onclick: () => help(ctl) }),
    el('button', 'tl-btn tl-add', {
      type: 'button', textContent: 'Export',
      title: 'Make it into a video file, put on the board beside the timeline',
      onclick: () => exportVideo(ctl)
    }),
  );
  return b;
}

function body(ctl) {
  const heads = ctl.heads = el('div', 'tl-heads');
  heads.append(el('div', 'tl-corner'));
  const inner = ctl.inner = el('div', 'tl-inner');
  ctl.ruler = el('div', 'tl-ruler');
  inner.append(ctl.ruler);
  const more = el('div', 'tl-more');
  more.append(
    el('button', 'tl-btn tl-add', {
      type: 'button', textContent: '+ Video track',
      title: 'Add a track for videos, pictures and texts (the top one is seen in front)',
      onclick: () => addTrack(ctl, 'video')
    }),
    el('button', 'tl-btn tl-add', {
      type: 'button', textContent: '+ Audio track',
      title: 'Add a track for sounds (and videos\' sound alone)',
      onclick: () => addTrack(ctl, 'audio')
    }));
  heads.append(more);
  ctl.line = el('div', 'tl-line');
  inner.append(ctl.line);
  const scroll = ctl.scroll = el('div', 'tl-scroll');
  scroll.append(inner);
  const b = el('div', 'tl-body');
  b.append(heads, scroll);
  return b;
}

function ticks(k, width) {
  const out = [];
  const step = [0.1, 0.25, 0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600].find((s) => s * k >= 48) || 600;
  for (let t = 0; t * k < width; t += step) {
    const m = el('span', 'tl-tick', lengthText(t, 2, 's'));
    m.style.left = t * k + 'px';
    out.push(m);
  }
  return out;
}

function head(ctl, tl, t) {
  const looks = [t.name, t.kind, t.locked, t.solo, t.hidden, t.muted, outsoloed(tl, t), silent(tl, t)].join('|');
  const old = ctl.headNodes.get(t.id);
  if (old && old._looks === looks) { old._t = t; return old; }
  const h = el('div', 'tl-head tl-' + t.kind + (t.locked ? ' locked' : '') + (silent(tl, t) ? ' off' : ''));
  h._looks = looks;
  h._t = t;
  h.dataset.track = t.id;
  const now = () => h._t;   // `t` goes stale: the element outlives it
  const name = el('span', 'tl-name', t.name);
  name.title = `${t.name} (${t.kind} track). Double-click to rename` + (outsoloed(tl, t) ? '. Not playing: another track plays alone' : '');
  name.ondblclick = () => renameTrack(ctl, now());
  const toggle = (key, off, [on1, off1], [onTip, offTip]) => {
    const b = el('button', 'tl-tog tl-' + key + (off ? ' off' : ''), { type: 'button', innerHTML: icon(off ? off1 : on1, 13), title: off ? offTip : onTip });
    b.onclick = () => toggleTrack(ctl, now(), key);
    return b;
  };
  h.append(name);
  if (t.solo) {
    const b = el('button', 'tl-only', { type: 'button', textContent: 'only', title: 'Only this track plays. Click to play the others too' });
    b.onclick = () => toggleTrack(ctl, now(), 'solo');
    h.append(b);
  }
  h.append(
    t.kind === 'video'
      ? toggle('hidden', t.hidden, ['eye', 'eyeOff'], ['Its picture shows. Click to hide it', 'Its picture is hidden. Click to show it'])
      : el('span', 'tl-tog-none'),
    toggle('muted', t.muted, ['sound', 'mute'], ['Its sound is heard. Click to mute it', 'Muted. Click to hear it']),
    el('button', 'tl-tog tl-plus', {
      type: 'button', innerHTML: icon('plus', 13), disabled: !!t.locked,
      title: t.locked
        ? 'Locked'
        : `Add a ${t.kind === 'audio' ? 'sound or video' : 'video, picture or text'} from this page to this track, at the playhead`,
      onclick: (e) => pick(ctl, e.currentTarget, now())
    }),
    el('button', 'tl-tog', {
      type: 'button', innerHTML: icon('dots', 14),
      title: 'More: play only this track, rename, lock, move, volume, remove',
      onclick: (e) => trackMenu(ctl, now(), e.currentTarget)
    }));
  return h;
}

const outsoloed = (tl, t) => !t.solo && tl.tracks.some((o) => o.solo);
const silent = (tl, t) => outsoloed(tl, t) || t.muted && (t.hidden || t.kind === 'audio');

function lane(ctl, tl, t, k, used) {
  let l = ctl.laneNodes.get(t.id);
  if (!l) { l = el('div'); l.dataset.track = t.id; }
  const cls = 'tl-lane tl-' + t.kind + (t.locked ? ' locked' : '') + (silent(tl, t) ? ' off' : t.hidden ? ' dim' : '');
  if (l.className !== cls) l.className = cls;
  const hint = !t.clips.length && (t.locked ? 'Locked'
    : t.kind === 'audio'
      ? 'Drag a sound or a video here from the board, or press + on the left'
      : 'Drag a video, picture or text here from the board, or press + on the left');
  if (hint && !l._hint) l.prepend(l._hint = el('span', 'tl-hint'));
  if (!hint && l._hint) { l._hint.remove(); l._hint = null; }
  if (hint && l._hint.textContent !== hint) l._hint.textContent = hint;
  let prev = l._hint;
  for (const c of t.clips) {
    const n = clipNode(ctl, tl, c, k), at = prev ? prev.nextSibling : l.firstChild;
    used.add(c.id);
    if (n !== at) l.insertBefore(n, at);
    prev = n;
  }
  return l;
}

// Reused unless its looks change: a new element fetches its picture again, which flickers.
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
  const name = nameOf(it), said = [name, c.start, c.duration, tl.fps].join('|');
  if (n._said !== said) {
    n._said = said;
    n.title = `${name} — ${timecode(tl, c.start)} to ${timecode(tl, c.start + c.duration)}` + (it ? '' : ' (its item is gone)');
    n.firstChild.textContent = name;
  }
  return n;
}

function look(n, it, c) {
  if (!it) return;
  if (it.kind === 'video' && it.poster) n.style.backgroundImage = `url("${filesUrl(it.poster, 160)}")`;
  else if (it.kind === 'image') n.style.backgroundImage = `url("${imageUrl(it, 160)}")`;
  else if (it.kind === 'audio' && it.wave && it.seconds) {
    const w = it.wave, from = c.from || 0, a = Math.floor((from / it.seconds) * w.length), b = Math.ceil(((from + c.duration) / it.seconds) * w.length);
    const bars = w.slice(a, Math.max(a + 1, b));
    n.style.backgroundImage = `url("data:image/svg+xml,${barsSvg(bars)}")`;
  }
}

function barsSvg(bars) {
  const rects = bars.map((v, i) =>
    `<rect x='${i + 0.15}' y='${50 - v / 5.4}' width='0.7' height='${Math.max(2, v / 2.7)}' fill='%23ffffff' fill-opacity='.55'/>`);
  return `<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 ${bars.length} 100' preserveAspectRatio='none'>${rects.join('')}</svg>`;
}

export function showTime(ctl, t) {
  const tl = ctl.it?.timeline;
  if (!tl || !ctl.clock) return;
  const said = `${timecode(tl, t)} / ${timecode(tl, duration(tl))}`;
  if (ctl.clock.textContent !== said) ctl.clock.textContent = said;
  // Runs each frame while playing: `transform` and the kept `ctl.k` don't make the page lay out again.
  if (ctl.line) ctl.line.style.transform = `translateX(${t * (ctl.k ?? scale(ctl))}px)`;
  const playing = ctl.player.playing;
  if (ctl.playBtn._playing !== playing) {
    ctl.playBtn._playing = playing;
    ctl.playBtn.innerHTML = icon(playing ? 'pause' : 'play', 15);
    ctl.playBtn.title = playing ? 'Pause (Space)' : 'Play (Space)';
  }
}
