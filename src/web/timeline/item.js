// A timeline on the board: its preview over its tracks.

import { hooks } from '../core/hooks.js';
import { state } from '../core/state.js';
import { el } from '../ui/dom.js';
import { down } from './drag.js';
import { installDrop } from './drop.js';
import { onStatus } from './edit.js';
import { key } from './keys.js';
import { boardZoom, keepInView, scale, scrolled } from './layout.js';
import { contextMenu, gapClicked } from './menus.js';
import { flush, redraw, unsent } from './moves.js';
import { renderPanel, showTime } from './panel.js';
import { Player } from './player.js';
import { onChosen, showSize } from './quality.js';
import { ctlAt, ctlIn, ctlOf, register, timelines } from './registry.js';

function clipItem(c) {
  const it = state.all.get(c.item);
  if (it) return it;
  for (const o of state.all.values()) if (o.file === c.file) return o;
  return null;
}

export function buildTimeline(node, it) {
  const box = el('div', 'tl');
  const view = el('div', 'tl-view');
  const panel = el('div', 'tl-panel', { tabIndex: 0 });
  const note = el('div', 'tl-note');
  box.append(view, note, panel);
  const ctl = newCtl(it, box, panel, note);
  ctl.player = new Player(view, {
    find: clipItem,
    onTime: (t) => { showTime(ctl, t); keepInView(ctl, t); },
    onSize: (size) => { if (ctl.qual) showSize(ctl.qual, size); },
  });
  register(ctl);
  panel.addEventListener('pointerdown', (e) => down(ctl, e));
  panel.addEventListener('keydown', (e) => key(ctl, e));
  panel.addEventListener('wheel', (e) => wheel(ctl, e), { passive: false });
  panel.addEventListener('scroll', () => scrolled(ctl), true);
  panel.addEventListener('focusout', (e) => { if (!panel.contains(e.relatedTarget)) flush(ctl); });
  panel.addEventListener('dblclick', (e) => { e.stopPropagation(); gapClicked(ctl, e); });
  view.addEventListener('dblclick', (e) => { e.stopPropagation(); ctl.player.toggle(); });
  return box;
}

function newCtl(it, box, panel, note) {
  const ctl = {
    id: it.id,
    base: it,        // the item as the server sent it
    it,              // as shown: with the moves the server hasn't made yet
    find: clipItem,
    player: null,
    draw: () => renderPanel(ctl),
    zoom: 1,
    sel: new Set(),
    moves: [], resting: null,
    dragging: false, gesture: null,
    box, panel, note, playBtn: null, clock: null, meta: null, qual: null, syncNote: null,
    heads: null, inner: null, ruler: null, line: null, scroll: null, snapLine: null,
    clipNodes: new Map(), headNodes: new Map(), laneNodes: new Map(),
    k: null, width: null, rulerAt: null,
    headSeen: false, ownScroll: 0, userScrolled: -Infinity,
    slow: null,
  };
  return ctl;
}

export function updateTimeline(node, it) {
  const ctl = ctlIn(node);
  ctl.base = it;
  const tl = it.timeline;
  ctl.note.hidden = !!tl;
  ctl.panel.hidden = !tl;
  if (!tl) {
    ctl.it = it;
    ctl.note.textContent = it.timeline_error || 'This timeline can’t be read.';
    return;
  }
  ctl.player.set(it);
  redraw(ctl);
}

// Which way a gesture starts decides whether the tracks or the board gets all of it, so that they
// never take turns.
const REST = 250;   // ms without a wheel event that end a gesture
function wheel(ctl, e) {
  if (e.ctrlKey || e.metaKey || state.spaceHeld) return;
  const now = performance.now(), along = ctl.scroll;
  if (!along) return;
  if (!ctl.gesture || now - ctl.gesture.at > REST) {
    const sideways = e.shiftKey || Math.abs(e.deltaX) > Math.abs(e.deltaY);
    ctl.gesture = { mine: sideways && along.scrollWidth - along.clientWidth > 1 };
  }
  ctl.gesture.at = now;
  if (!ctl.gesture.mine) return;
  e.preventDefault();
  e.stopPropagation();
  const unit = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? along.clientWidth : 1;
  along.scrollLeft += (e.shiftKey && !e.deltaX ? e.deltaY : e.deltaX) * unit;
}

const SLOW = 600;   // ms an edit waits before "Saving…" shows

function said(id, s) {
  const ctl = ctlOf(id), note = ctl?.syncNote;
  if (!note) return;
  clearTimeout(ctl.slow);
  const show = (text, cls) => { note.textContent = text; note.className = 'tl-sync' + (cls ? ' ' + cls : ''); };
  if (s.failing) show('Not getting through: trying again…', 'bad');
  else if (!s.waiting) show('', '');
  else if (note.classList.contains('bad')) show('Saving…', 'on');
  else if (!note.textContent) ctl.slow = setTimeout(() => show('Saving…', 'on'), SLOW);
  note.title = s.failing ? 'The server can’t be reached just now; your changes are being sent again.' : '';
}

const flushAll = () => { for (const c of timelines()) if (unsent(c)) flush(c); };

export function install() {
  hooks.screen.push((s) => {
    const ctl = ctlOf(state.selectedId);
    if (ctl) s.timeline = { at: Math.round(ctl.player.t * 1000) / 1000, clips: [...ctl.sel] };
  });
  onStatus(said);
  onChosen(() => { for (const c of timelines()) c.player.requality(); });
  // Captured, so that pending nudges are sent before anything else is done.
  addEventListener('pointerdown', flushAll, true);
  addEventListener('keydown', (e) => { if ((e.metaKey || e.ctrlKey) && /^[zy]$/i.test(e.key)) flushAll(); }, true);
  hooks.viewSettled.push(() => { for (const c of timelines()) c.player.sharpen(); });
  installDrop();
  addEventListener('contextmenu', (e) => {
    const lane = e.target.closest?.('.tl-lane'), ctl = lane && ctlAt(lane);
    if (ctl?.it.timeline) contextMenu(ctl, e);
  });
}

// For the browser tests and the console, as filmothy.timeline(id).
export function timelineHandle(id) {
  const ctl = ctlOf(id);
  if (!ctl) return null;
  const p = ctl.player;
  return {
    status: () => p.status(),
    view: () => ({ timeline: ctl.it.timeline, selected: [...ctl.sel], zoom: ctl.zoom, pxPerSecond: scale(ctl), onScreen: scale(ctl) * boardZoom(ctl) }),
    video: p.vid, stage: p.stage, frozenPicture: p.still.frozenPicture, client: p.host.client,
    seek: (t) => p.seek(t), play: () => p.play(), pause: () => p.pause(), stop: () => p.stop(),
    forgetFrames: () => p.still.forget(),
    dropBuffered: (from, to) => p.feed?.stream.drop(from, to),
  };
}
