import { icon } from './icons.js';

export const $ = (sel) => document.querySelector(sel);
export const isMac = /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent);
export const MOD = isMac ? '⌘' : 'Ctrl';
export const coarse = matchMedia('(pointer: coarse)').matches;

export const viewport = $('#viewport');
export const world = $('#world');   // in the viewport: the elements that move with the view

// el('span', 'cls', 'text'), or with properties: el('img', 'cls', { alt: '', src }).
export function el(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text != null && typeof text === 'object') Object.assign(e, text);
  else if (text !== undefined) e.textContent = text;
  return e;
}

export async function copyText(text) {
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

export const stopEvent = (e) => e.stopPropagation();

export const isTyping = (e) => !!e.target.closest?.('input, textarea, [contenteditable]');

let toastTimer;
export function toast(msg, ms = 3200) {
  const t = $('#toast');
  t.textContent = msg;
  t.classList.add('show');
  clearTimeout(toastTimer);
  toastTimer = setTimeout(hideToast, ms);
}
export const hideToast = () => $('#toast').classList.remove('show');
