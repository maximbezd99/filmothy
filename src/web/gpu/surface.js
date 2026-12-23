// The board's canvas and the graphics card that draws on it, which can be taken away at any time.

import { sleep } from '../core/api.js';
import { state } from '../core/state.js';
import { $ } from '../ui/dom.js';
import { boardRenderer } from './render.js';

export const surface = {
  gpu: null,         // see render.js
  lost: false,
  dpr: 1,            // pixels of the canvas per pixel of the page
  w: 0, h: 0,        // of the viewport, in pixels of the page
  canvas: $('#board-gl'),
};
let losses = 0, handlers = null;

// `lost()`: everything on the graphics card is gone. `back()`: there's one again.
export async function startSurface(h) {
  handlers = h;
  surface.gpu = await connect();
  return !!surface.gpu;
}

const connect = () => boardRenderer(surface.canvas, onLost).catch((err) => { console.debug('WebGPU:', err); return null; });

async function onLost() {
  surface.lost = true;
  handlers.lost();
  await sleep(Math.min(5000, 200 * 2 ** losses++));
  const fresh = surface.canvas.cloneNode();
  surface.canvas.replaceWith(fresh);
  surface.canvas = fresh;
  surface.gpu = await connect();
  if (!surface.gpu) return onLost();
  surface.lost = false;
  surface.w = 0;
  handlers.back();
}

export function fitSurface() {
  const { width, height } = state.vpRect, dpr = Math.min(window.devicePixelRatio || 1, 2), { canvas } = surface;
  if (dpr === surface.dpr && surface.w === width && surface.h === height) return;
  Object.assign(surface, { dpr, w: width, h: height });
  canvas.width = Math.ceil(width * dpr);
  canvas.height = Math.ceil(height * dpr);
  canvas.style.width = canvas.width / dpr + 'px';
  canvas.style.height = canvas.height / dpr + 'px';
}
