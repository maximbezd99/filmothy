// Between places in the window, places on the board, and what of it is seen.

import { state } from './state.js';

export function toWorld(clientX, clientY) {
  const r = state.vpRect;
  return { x: (clientX - r.left - state.view.x) / state.view.s, y: (clientY - r.top - state.view.y) / state.view.s };
}

export const viewCenter = () => toWorld(state.vpRect.width / 2, state.vpRect.height / 2);

export function seenArea() {
  const { x, y, s } = state.view;
  return { x0: -x / s, y0: -y / s, x1: (state.vpRect.width - x) / s, y1: (state.vpRect.height - y) / s };
}

// The view on whole pixels, so that text looks the same wherever it is.
export function placed() {
  const r = window.devicePixelRatio || 1;
  return { x: Math.round(state.view.x * r) / r, y: Math.round(state.view.y * r) / r };
}
