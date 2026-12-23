// Where moments are along the tracks, and which of them are in view.

import { duration } from './model.js';

const HEAD = 164;          // px: the width of .tl-heads in timeline.css
export const SNAP_PX = 8;  // how near an edge snaps, in the lanes' px
const LEFT_ALONE = 2000;   // ms after the user scrolls the tracks before the page may

// Rounded up to coarse steps, so that the lanes don't rescale with every frame the end moves.
export function span(tl) {
  const s = duration(tl) * 1.15 + 1, q = 10 ** Math.floor(Math.log10(s)) / 2;
  return Math.max(10, Math.ceil(s / q) * q);
}

// px per second, before the board's zoom.
export const scale = (ctl) => ((ctl.panel.clientWidth || ctl.it.w) - HEAD) * ctl.zoom / span(ctl.it.timeline);

export const boardZoom = (ctl) => ctl.panel.getBoundingClientRect().width / ctl.panel.offsetWidth || 1;

export function timeAt(ctl, x) {
  const r = ctl.inner.getBoundingClientRect();
  return Math.max(0, (x - r.left) / boardZoom(ctl) / scale(ctl));
}

export function scrollTo(ctl, left) {
  ctl.scroll.scrollLeft = left;
  ctl.ownScroll = ctl.scroll.scrollLeft;
}

export function scrolled(ctl) {
  if (ctl.scroll && ctl.scroll.scrollLeft !== ctl.ownScroll) ctl.userScrolled = performance.now();
}

// Turns the page as the playhead leaves it on the right, unless the user has scrolled away.
export function keepInView(ctl, t) {
  const sc = ctl.scroll;
  if (!sc) return;
  const x = t * scale(ctl), left = sc.scrollLeft, right = left + sc.clientWidth - 16;
  const was = ctl.headSeen;
  ctl.headSeen = x >= left && x <= right;
  if (ctl.headSeen || !was || x < left || !ctl.player.playing || performance.now() - ctl.userScrolled < LEFT_ALONE) return;
  scrollTo(ctl, Math.max(0, x - 24));
  ctl.headSeen = true;
}
