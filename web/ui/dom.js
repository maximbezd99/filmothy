// Small helpers for the page: finding and making elements, buttons, the toast, and
// facts about the device.

import { icon } from './icons.js';

export const $ = (sel) => document.querySelector(sel);
export const isMac = /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent);
export const MOD = isMac ? '⌘' : 'Ctrl';
// A finger rather than a mouse: phones and tablets.
export const coarse = matchMedia('(pointer: coarse)').matches;

// The board's two layers: the viewport, and the board's elements in it (they move with the view).
export const viewport = $('#viewport');
export const world = $('#world');

// el('span', 'cls', 'text'), or el('img', 'cls', { alt: '', src }): with properties set.
export function el(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text != null && typeof text === 'object') Object.assign(e, text);
  else if (text !== undefined) e.textContent = text;
  return e;
}

async function copyText(text) {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    const t = el('textarea', '', { value: text });
    t.style.cssText = 'position:fixed;opacity:0;pointer-events:none';
    document.body.append(t);
    t.select();
    document.execCommand('copy');
    t.remove();
  }
}
// A button that copies `text`, and shows that it did.
export function copyButton(cls, title, text, after) {
  const b = el('button', cls, { type: 'button', title, innerHTML: icon('copy', 16) });
  b.onclick = async () => {
    await copyText(text);
    b.innerHTML = icon('check', 16);
    setTimeout(() => { b.innerHTML = icon('copy', 16); }, 1200);
    after?.();
  };
  return b;
}

export function button(label, cls, onclick, type = 'button') {
  return el('button', 'btn ' + cls, { textContent: label, type, onclick });
}

// For an element's handlers: the board under it doesn't see the event.
export const stopEvent = (e) => e.stopPropagation();

export const isTyping = (e) => !!e.target.closest?.('input, textarea, [contenteditable]');

let toastTimer;
export function toast(msg, ms = 3200) {
  const t = $('#toast');
  t.textContent = msg;
  t.classList.add('show');
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => t.classList.remove('show'), ms);
}
