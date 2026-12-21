// Adding images, videos, links and text: the dock's buttons, pasting, and dropping
// files on the window. What's added goes where the pointer was last, or in the middle.

import { api } from '../core/api.js';
import { state } from '../core/state.js';
import { $, isTyping, toast } from '../ui/dom.js';
import { updateEmpty, upsert } from './draw.js';
import { createText, newText, recordAdded } from './edit.js';
import { select } from './select.js';
import { toWorld, viewCenter } from './view.js';

// (some systems don't know the type of a .mov)
export const isMedia = (f) => /^(image|audio)\//.test(f.type) || /^video\/(mp4|quicktime)$/.test(f.type) || /\.(mp4|m4v|mov|mp3|wav|m4a|aac|ogg|oga|opus|flac)$/i.test(f.name || '');
const kindOf = (f) => (/^image\//.test(f.type) ? 'image' : /^audio\//.test(f.type) || /\.(mp3|wav|m4a|aac|ogg|oga|opus|flac)$/i.test(f.name || '') ? 'sound' : 'video');

const dropPoint = () => state.lastPointer || viewCenter();

export async function uploadFiles(files, at) {
  const media = [...files].filter(isMedia);
  if (!media.length) return toast('Only images, videos and sounds can be added this way');
  let i = 0;
  for (const f of media) {
    const kind = kindOf(f);
    const x = Math.round(at.x - (kind === 'image' ? 150 : kind === 'video' ? 200 : 180) + i * 36), y = Math.round(at.y - (kind === 'sound' ? 44 : 100) + i * 36);
    i++;
    if (f.size > 200 * 1024 * 1024) { toast(`${f.name} is too large (200 MB at most)`); continue; }
    if (f.size > 8e6) toast(`Adding ${f.name || 'it'}…`, 60000);
    try {
      const it = await api('POST', `/api/images?name=${encodeURIComponent(f.name || 'pasted')}&x=${x}&y=${y}&page=${encodeURIComponent(state.currentPage || '')}`, f);
      if (f.size > 8e6) $('#toast').classList.remove('show');
      upsert(it);
      select(it.id);
      recordAdded(it, { image: 'Add image', video: 'Add video', sound: 'Add sound' }[kind]);
    } catch (err) { toast(`Couldn’t add ${f.name || 'that image'}: ${err.message}`); }
  }
  updateEmpty();
}

async function addFromUrl(url, at) {
  if (/^data:image\//i.test(url)) {
    const blob = await (await fetch(url)).blob();
    const ext = (blob.type.split('/')[1] || 'png').replace('jpeg', 'jpg').replace(/\+.*/, '');
    return uploadFiles([new File([blob], 'pasted.' + ext, { type: blob.type })], at);
  }
  toast('Adding…', 60000);
  const it = await api('POST', '/api/images/url', { url, x: Math.round(at.x - 150), y: Math.round(at.y - 100), page: state.currentPage });
  $('#toast').classList.remove('show');
  upsert(it);
  select(it.id);
  updateEmpty();
  recordAdded(it, { video: 'Add video', audio: 'Add sound' }[it.kind] || 'Add image');
}

// Add a link as an image or video if it is one (or has a preview image), otherwise as text.
async function addLinkOrText(url, at) {
  try {
    await addFromUrl(url, at);
  } catch (err) {
    if (/not an image/.test(err.message)) {
      toast('No image or video found at that link, so it was added as text');
      await createText(url, at);
    } else {
      toast('Couldn’t add that link: ' + err.message);
    }
  }
}

function imgSrcFromHtml(html) {
  if (!html) return null;
  const src = new DOMParser().parseFromString(html, 'text/html').querySelector('img')?.getAttribute('src');
  return src && /^(https?:|data:image\/)/i.test(src) ? src : null;
}

const isUrl = (s) => /^(https?:\/\/|data:image\/)\S+$/i.test(s);

export function showLinkInput(show) {
  $('#link-form').hidden = !show;
  // (the field takes the place of the buttons in a row at the bottom; beside the column, it's next to them)
  $('.dock-buttons').hidden = show && matchMedia('(max-width: 640px), (max-height: 700px)').matches;
  if (show) {
    $('#link-input').value = '';
    $('#link-input').focus();
  }
}

// drag & drop
let dragDepth = 0;
const overlay = $('#drop-overlay');

// The dock's buttons, pasting, and dropping files on the window.
export function install() {
  $('#add-text').onclick = () => {
    const c = viewCenter();
    newText({ x: c.x - 160, y: c.y - 20 });
  };
  $('#add-image').onclick = () => $('#file-input').click();
  $('#add-sound').onclick = () => $('#sound-input').click();
  $('#add-timeline').onclick = async () => {
    const c = viewCenter();
    try {
      const it = await api('POST', '/api/timelines', { name: 'Timeline', x: Math.round(c.x - 400), y: Math.round(c.y - 300), page: state.currentPage });
      upsert(it);
      select(it.id);
      updateEmpty();
      recordAdded(it, 'Add timeline');
      toast('Drag images, videos, texts and sounds onto its tracks.', 4000);
    } catch (err) { toast('Couldn’t add a timeline: ' + err.message); }
  };
  for (const input of ['#file-input', '#sound-input']) {
    $(input).onchange = async (e) => {
      await uploadFiles(e.target.files, viewCenter());
      e.target.value = '';
    };
  }
  $('#add-url').onclick = () => showLinkInput(true);
  $('#link-form').onsubmit = (e) => {
    e.preventDefault();
    const url = $('#link-input').value.trim();
    showLinkInput(false);
    if (url) addLinkOrText(url, viewCenter());
  };
  $('#link-input').addEventListener('keydown', (e) => {
    if (e.key === 'Escape') { e.preventDefault(); showLinkInput(false); }
  });
  $('#link-input').addEventListener('blur', () => {
    setTimeout(() => { if (!$('#link-input').value.trim()) showLinkInput(false); }, 150);
  });
  // paste
  document.addEventListener('paste', (e) => {
    if (!state.board || isTyping(e) || !$('#modal-root').hidden) return;
    if (state.locked) return toast('Unlock to add things', 1600);
    const at = dropPoint();
    const files = [...e.clipboardData.files].filter(isMedia);
    e.preventDefault();
    if (files.length) return uploadFiles(files, at);
    const text = e.clipboardData.getData('text/plain').trim();
    const htmlSrc = imgSrcFromHtml(e.clipboardData.getData('text/html'));
    if (isUrl(text)) addLinkOrText(text, at);
    else if (!text && htmlSrc) addLinkOrText(htmlSrc, at);
    else if (text) createText(text, at);
  });
  window.addEventListener('dragenter', (e) => {
    if (!state.board || state.locked) return;
    e.preventDefault();
    dragDepth++;
    overlay.hidden = false;
  });
  window.addEventListener('dragleave', () => {
    if (--dragDepth <= 0) { dragDepth = 0; overlay.hidden = true; }
  });
  window.addEventListener('dragover', (e) => { if (state.board) e.preventDefault(); });
  window.addEventListener('drop', (e) => {
    if (!state.board) return;
    e.preventDefault();
    if (state.locked) return toast('Unlock to add things', 1600);
    dragDepth = 0;
    overlay.hidden = true;
    const dt = e.dataTransfer;
    // (dropped on the generate panel: put it where it can be seen)
    const at = e.target.closest?.('#gen') ? viewCenter() : toWorld(e.clientX, e.clientY);
    if (dt.files.length) return uploadFiles(dt.files, at);
    const htmlSrc = imgSrcFromHtml(dt.getData('text/html'));
    if (htmlSrc) return addLinkOrText(htmlSrc, at);
    const uri = dt.getData('text/uri-list').split(/\r?\n/).find((l) => l && !l.startsWith('#'));
    if (uri) return addLinkOrText(uri.trim(), at);
    const text = dt.getData('text/plain').trim();
    if (text) isUrl(text) ? addLinkOrText(text, at) : createText(text, at);
  });
}
