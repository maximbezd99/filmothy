// Adding things: the dock's buttons, pasting, and dropping on the window.

import { api, dataBlob, onBoard, sendFile } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { toWorld, viewCenter } from '../core/screen.js';
import { state } from '../core/state.js';
import { $, hideToast, isTyping, toast } from '../ui/dom.js';
import { modalOpen } from '../ui/modal.js';
import { updateEmpty } from './draw.js';
import { createText, newText, showAdded } from './edit.js';

const SOUND_NAMES = /\.(mp3|wav|m4a|aac|ogg|oga|opus|flac)$/i;
const VIDEO_NAMES = /\.(mp4|m4v|mov)$/i;   // some systems don't know the type of a .mov
const SLOW = 8e6;   // bytes that take a while to send
const PATIENCE = 6 * 60e3;   // longer than a part may take
const LABELS = { image: 'Add image', video: 'Add video', audio: 'Add sound' };

function kindOf(f) {
  const name = f.name || '';
  if (/^image\//.test(f.type)) return 'image';
  if (/^audio\//.test(f.type) || SOUND_NAMES.test(name)) return 'audio';
  return /^video\/(mp4|quicktime)$/.test(f.type) || VIDEO_NAMES.test(name) ? 'video' : null;
}
const isMedia = (f) => kindOf(f) !== null;

let sending = 0;

async function uploadFiles(files, at) {
  const media = [...files].filter(isMedia);
  if (!media.length) return toast('Only images, videos and sounds can be added this way');
  const to = { board: state.boardId, page: state.currentPage || '' };   // whatever's shown by the time the last one is sent
  for (const [i, f] of media.entries()) await upload(f, { x: at.x + i * 36, y: at.y + i * 36 }, to);
  updateEmpty();
}

async function upload(f, at, { board, page }) {
  const kind = kindOf(f), slow = f.size > SLOW;
  const x = Math.round(at.x - { image: 150, video: 200, audio: 180 }[kind]), y = Math.round(at.y - (kind === 'audio' ? 44 : 100));
  const say = (done) => toast(`Adding ${f.name || 'it'}…${done}`, PATIENCE);
  if (slow) say('');
  sending++;
  try {
    const it = await sendFile(board, f, { name: f.name || 'pasted', x, y, page }, (share) => say(` ${Math.floor(share * 100)}%`));
    if (slow) hideToast();
    if (state.boardId === board) showAdded(it, LABELS[kind]);
  } catch (err) {
    toast(`Couldn’t add ${f.name || 'that image'}: ${err.message}`);
  } finally { sending--; }
}

// For a paste into a field: media files go on the board all the same.
export function addPasted(e) {
  const files = [...(e.clipboardData?.files || [])].filter(isMedia);
  if (!files.length) return false;
  e.preventDefault();
  if (state.locked) toast('Unlock to add things', 1600); else uploadFiles(files, viewCenter());
  return true;
}

async function addFromUrl(url, at) {
  if (/^data:image\//i.test(url)) {
    const blob = await dataBlob(url);
    const ext = (blob.type.split('/')[1] || 'png').replace('jpeg', 'jpg').replace(/\+.*/, '');
    return uploadFiles([new File([blob], 'pasted.' + ext, { type: blob.type })], at);
  }
  toast('Adding…', 60000);
  const it = await api('POST', onBoard('/images/url'), { url, x: Math.round(at.x - 150), y: Math.round(at.y - 100), page: state.currentPage });
  hideToast();
  showAdded(it, LABELS[it.kind] || 'Add image');
}

async function addLink(url, at) {
  try {
    await addFromUrl(url, at);
  } catch (err) {
    if (!/not an image/.test(err.message)) return toast('Couldn’t add that link: ' + err.message);
    toast('No image or video found at that link, so it was added as text');
    await createText(url, at);
  }
}

async function addTimeline() {
  const c = viewCenter();
  try {
    const at = { x: Math.round(c.x - 400), y: Math.round(c.y - 300) };
    showAdded(await api('POST', onBoard('/timelines'), { name: 'Timeline', ...at, page: state.currentPage }), 'Add timeline');
    toast('Drag images, videos, texts and sounds onto its tracks.', 4000);
  } catch (err) { toast('Couldn’t add a timeline: ' + err.message); }
}

const isUrl = (s) => /^(https?:\/\/|data:image\/)\S+$/i.test(s);

function pictureIn(html) {
  if (!html) return null;
  const src = new DOMParser().parseFromString(html, 'text/html').querySelector('img')?.getAttribute('src');
  return src && /^(https?:|data:image\/)/i.test(src) ? src : null;
}

const addWords = (text, at) => (isUrl(text) ? addLink(text, at) : createText(text, at));

function paste(e) {
  if (!state.board || isTyping(e) || modalOpen()) return;
  if (state.locked) return toast('Unlock to add things', 1600);
  const at = state.lastPointer || viewCenter(), data = e.clipboardData;
  const files = [...data.files].filter(isMedia);
  e.preventDefault();
  if (files.length) return uploadFiles(files, at);
  const text = data.getData('text/plain').trim(), src = pictureIn(data.getData('text/html'));
  if (text) addWords(text, at); else if (src) addLink(src, at);
}

function drop(e) {
  const data = e.dataTransfer;
  // On the generate panel: put it where it can be seen.
  const at = e.target.closest?.('#gen') ? viewCenter() : toWorld(e.clientX, e.clientY);
  if (data.files.length) return uploadFiles(data.files, at);
  const src = pictureIn(data.getData('text/html'));
  if (src) return addLink(src, at);
  const uri = data.getData('text/uri-list').split(/\r?\n/).find((l) => l && !l.startsWith('#'));
  if (uri) return addLink(uri.trim(), at);
  const text = data.getData('text/plain').trim();
  if (text) addWords(text, at);
}

function followDrops() {
  const overlay = $('#drop-overlay');
  let depth = 0;   // each element dragged over enters and leaves
  const end = () => { depth = 0; overlay.hidden = true; };
  window.addEventListener('dragenter', (e) => {
    if (!state.board || state.locked) return;
    e.preventDefault();
    depth++;
    overlay.hidden = false;
  });
  window.addEventListener('dragleave', () => { if (--depth <= 0) end(); });
  window.addEventListener('dragover', (e) => { if (state.board) e.preventDefault(); });
  window.addEventListener('drop', (e) => {
    if (!state.board) return;
    e.preventDefault();
    if (state.locked) return toast('Unlock to add things', 1600);
    end();
    drop(e);
  });
}

export function showLinkInput(show) {
  $('#link-form').hidden = !show;
  // In a row at the bottom, the field takes the buttons' place.
  $('.dock-buttons').hidden = show && matchMedia('(max-width: 640px), (max-height: 700px)').matches;
  if (!show) return;
  $('#link-input').value = '';
  $('#link-input').focus();
}

function followLinkInput() {
  const input = $('#link-input'), hide = () => showLinkInput(false);
  $('#add-url').onclick = () => showLinkInput(true);
  $('#link-form').onsubmit = (e) => {
    e.preventDefault();
    const url = input.value.trim();
    hide();
    if (url) addLink(url, viewCenter());
  };
  input.addEventListener('keydown', (e) => { if (e.key === 'Escape') { e.preventDefault(); hide(); } });
  input.addEventListener('blur', () => { setTimeout(() => { if (!input.value.trim()) hide(); }, 150); });
  hooks.pageCleared.push(hide);
  hooks.locked.push((locked) => { if (locked) hide(); });
  hooks.unfinished.push(() => !$('#link-form').hidden && input.value !== '');
}

export function install() {
  hooks.unfinished.push(() => sending > 0);
  $('#add-text').onclick = () => { const c = viewCenter(); newText({ x: c.x - 160, y: c.y - 20 }); };
  $('#add-image').onclick = () => $('#file-input').click();
  $('#add-sound').onclick = () => $('#sound-input').click();
  $('#add-timeline').onclick = addTimeline;
  for (const input of ['#file-input', '#sound-input']) {
    $(input).onchange = async (e) => {
      await uploadFiles(e.target.files, viewCenter());
      e.target.value = '';
    };
  }
  followLinkInput();
  document.addEventListener('paste', paste);
  followDrops();
}
