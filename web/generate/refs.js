// Images for a generation to work from (edit, restyle, combine, keep a
// character consistent, start a video…). They're always images on the board
// (any page): anything else has to be added to the board first. The server
// keeps a copy of each in the board's .refs folder, so a generation's record
// stays whole.
//
// One here: { item, thumb, label, role }

import { isMedia, uploadFiles } from '../board/add.js';
import { besideItem } from '../board/draw.js';
import { showPage, wholeBoard } from '../board/open.js';
import { toolBtn } from '../board/select.js';
import { focusItem, viewCenter } from '../board/view.js';
import { fileUrl, filesUrl, imageUrl } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { gen, state } from '../core/state.js';
import { clamp } from '../lib/geometry.js';
import { $, button, el, toast } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { modal } from '../ui/modal.js';
import { lbClose, lbOpen } from '../ui/popover.js';
import { growPrompt, modelInfo, modelLabel, openGen, renderGenControls } from './panel.js';

const MAX_REFS = 16;
const refsRow = el('div', 'gen-refs');

// (images come from the board only: to use another one, add it there first)
const attachBtn = el('button', 'icon-btn sm gen-attach', { type: 'button', innerHTML: icon('paperclip', 16), title: 'Attach reference images', onclick: () => pickFromBoard('ref') });

export const refKey = (r) => r.item;

// ---------- what each image is for ----------
// In a video an image has a role: the frame it starts on, the frame it ends
// on, or a reference that only guides it. It's always picked by the user and
// shown on the image. For generated images they're all references.

const ROLES = { start: 'Start', end: 'End', ref: 'Reference' };
const ROLE_HINTS = {
  start: 'The video begins on exactly this image',
  end: 'The video finishes on exactly this image',
  ref: 'Guides the look: a character, an object, a style',
};
const roleOf = (r) => (gen.mode === 'video' && r.role) || 'ref';
export const withRole = (role) => gen.refs.filter((r) => roleOf(r) === role);
const hasFrames = () => gen.refs.some((r) => roleOf(r) !== 'ref');
// The roles the chosen video model has.
const rolesFor = (m) => ['start', 'end', 'ref'].filter((r) => !m || { start: m.first_frame, end: m.last_frame, ref: m.max_references }[r]);

// Prompts point at references by number (@Image1). When `change` moves them
// around, the prompt keeps pointing at the same pictures.
export function renumberRefs(change) {
  const before = withRole('ref').map(refKey);
  change();
  const after = withRole('ref').map(refKey);
  if (before.every((k, i) => after[i] === k)) return;
  const t = $('#gen-prompt');
  t.value = t.value.replace(/@image(\d+)( ?)/gi, (all, n, space) => {
    const key = before[n - 1];
    if (!key) return all;
    const at = after.indexOf(key);
    return at < 0 ? '' : `@Image${at + 1}${space}`;
  });
}

export function addRefs(list, role = 'ref') {
  let full = false;
  renumberRefs(() => {
    if (role !== 'ref') {
      // One image per frame: a new one takes the place of the old.
      gen.refs = [...gen.refs.filter((r) => roleOf(r) !== role), { ...list[0], role }];
      return;
    }
    for (const r of list) {
      if (withRole('ref').some((x) => refKey(x) === refKey(r) || r.same?.includes(x.item))) continue;
      if (withRole('ref').length >= MAX_REFS) { full = true; break; }
      gen.refs.push({ ...r, role });
    }
  });
  if (full) toast(`At most ${MAX_REFS} reference images`);
  renderGenControls();
}

// If another image has that frame already, the two trade places.
function setRole(r, role) {
  const was = roleOf(r);
  renumberRefs(() => {
    gen.refs = gen.refs.map((x) => x === r ? { ...x, role } : role !== 'ref' && roleOf(x) === role ? { ...x, role: was } : x);
  });
  renderGenControls();
}

// (the same image may be on several pages: all its ids)
const sameImage = (it) => [it.id, ...(it.also_on || []).map((p) => p.id)];
export const refFromItem = (it) => ({ item: it.id, same: sameImage(it), thumb: imageUrl(it, 480), label: it.caption || 'Image from the board' });

// What's wrong with the attached images for the chosen model ('' if nothing).
export function refsProblem() {
  const m = modelInfo(gen.model);
  if (!m) return '';
  const name = modelLabel(gen.model), n = withRole('ref').length, max = m.max_references;
  const images = (k) => `${k} reference image${k === 1 ? '' : 's'}`;
  if (gen.mode === 'video') {
    if (n && !max) return `${name} doesn't take references — use the image as a start frame, or pick another model`;
    if (n && hasFrames()) return MIX;
    if (withRole('start').length && !m.first_frame) return `${name} can't start from an image${max ? ' — use it as a reference' : ''}`;
    if (withRole('end').length && !m.last_frame) return `${name} can't end on a given image`;
    if (withRole('end').length && !withRole('start').length) return 'An end frame needs a start frame too';
  }
  if (n && !max) return `${name} doesn't take reference images`;
  if (n > max) return `${name} takes at most ${images(max)}`;
  if (n < m.min_references) return `${name} needs ${images(m.min_references)}`;
  const missing = [...$('#gen-prompt').value.matchAll(/@image(\d+)/gi)].find((x) => +x[1] < 1 || +x[1] > n);
  return missing ? `${missing[0]} isn't attached` : '';
}

const refWarn = el('span', 'ref-warn');
function renderRefWarn() {
  refWarn.textContent = refsProblem();
  refsRow.hidden = gen.mode !== 'video' && !gen.refs.length && !refWarn.textContent;
}

function refChip(r, label) {
  const chip = el('div', 'ref-chip', { title: r.label || '' });
  chip.append(el('img', '', { src: r.thumb, alt: '', draggable: false }), el('button', 'ref-x', { type: 'button', title: 'Remove', innerHTML: icon('x', 12), onclick: () => {
    renumberRefs(() => { gen.refs = gen.refs.filter((o) => o !== r); });
    renderGenControls();
    $('#gen-prompt').focus();
  } }));
  if (gen.mode === 'video') {
    const b = el('button', 'ref-role', { textContent: label, type: 'button', title: 'Change what this image is for',
      onclick: () => roleMenu(b, { current: roleOf(r), others: gen.refs.filter((x) => x !== r), roles: rolesFor(modelInfo(gen.model)) }, (role) => setRole(r, role)) });
    b.insertAdjacentHTML('beforeend', icon('chevron', 9));
    chip.append(b);
  } else {
    chip.append(el('span', 'ref-role', label));
  }
  return chip;
}

// An empty place for an image in a video.
function refSlot(role) {
  const blocked = role === 'ref' ? hasFrames() : withRole('ref').length > 0;
  const why = role === 'ref' ? 'Remove the start and end frames to use references instead' : 'Remove the references to use start and end frames instead';
  const b = el('button', 'ref-slot' + (blocked ? ' blocked' : ''), { type: 'button', innerHTML: icon('plus', 15), title: blocked ? why : ROLE_HINTS[role], onclick: () => (blocked ? toast(why) : pickFromBoard(role)) });
  b.dataset.role = role;
  b.append(el('span', '', ROLES[role]));
  return b;
}

function renderRefs() {
  const m = modelInfo(gen.model), video = gen.mode === 'video';
  const nodes = [];
  const refs = withRole('ref').map((r, i) => refChip(r, `Image ${i + 1}`));
  if (video) {
    const has = rolesFor(m);
    for (const role of ['start', 'end']) {
      const r = withRole(role)[0];
      if (r) nodes.push(refChip(r, ROLES[role]));
      else if (has.includes(role)) nodes.push(refSlot(role));
    }
    if (nodes.length && (refs.length || has.includes('ref'))) nodes.push(el('span', 'ref-or', 'or'));
    nodes.push(...refs);
    if (has.includes('ref') && refs.length < (m?.max_references ?? MAX_REFS)) nodes.push(refSlot('ref'));
  } else {
    nodes.push(...refs);
  }
  refsRow.classList.toggle('video', video);
  refsRow.replaceChildren(...nodes, refWarn);
  attachBtn.hidden = video;   // (a video has a place for each kind instead)
  attachBtn.classList.toggle('has', gen.refs.length > 0);
  attachBtn.title = m && !m.max_references
    ? 'Attach reference images (this model doesn\'t take them)'
    : m?.max_references ? `Attach reference images (up to ${m.max_references})` : 'Attach reference images';
  $('#gen-prompt').placeholder = `Describe ${video ? 'a video' : 'an image'}…${m?.max_references && !(video && hasFrames()) ? ' @ to use a picture' : ''}`;
  renderRefWarn();
}

// ---------- attaching ----------

const MIX = 'A video takes either start/end frames or references, not both';

// What is this image for in the video? `others` are the rest of its images.
export function roleMenu(anchor, { current, others, roles = Object.keys(ROLES) }, choose) {
  const frames = others.some((r) => (r.role || 'ref') !== 'ref'), refs = others.some((r) => (r.role || 'ref') === 'ref');
  lbOpen(anchor, null, 'ref-menu', (root) => {
    for (const role of roles) {
      const b = el('button', 'ref-opt', { type: 'button', disabled: role !== current && (role === 'ref' ? frames : refs),
        onclick: () => { lbClose(); if (role !== current) choose(role); $('#gen-prompt').focus(); } });
      const text = el('span', 'ref-opt-text', role === 'ref' ? 'Reference' : `${ROLES[role]} frame`);
      text.append(el('small', '', b.disabled ? MIX : ROLE_HINTS[role]));
      b.append(text, el('i', 'lb-check', { innerHTML: role === current ? icon('check', 16) : '' }));
      root.append(b);
    }
  });
}

// ---------- picking images on the board ----------
// A window's parts for picking things on the board, a page at a time (tabs). `pages`:
// [{ id, name, items }]; `cell(it)`: an item's button (see pickCell); `mark(cells)`:
// show which are picked. -> { tabs, foot, mark() }
export function picker(box, { title, pages, tab, cell, mark, empty, onTab }) {
  const head = el('div', 'ref-head'), tabs = el('div', 'ref-tabs'), body = el('div', 'ref-pick'), foot = el('div', 'ref-foot');
  head.append(el('h2', 'ref-title', title), tabs);
  const pk = { tabs, foot, mark: () => mark([...body.querySelectorAll('.ref-pick-cell:not(:disabled)')]) };
  const show = () => {
    tabs.replaceChildren(...pages.map((p) => {
      const t = el('button', 'ref-tab' + (p.id === tab ? ' on' : ''), { type: 'button', onclick: () => { tab = p.id; onTab?.(tab); show(); body.scrollTop = 0; } });
      t.append(el('span', '', p.name), el('small', '', String(p.items.length)));
      return t;
    }));
    const grid = el('div', 'ref-pick-grid');
    grid.append(...pages.find((p) => p.id === tab).items.map(cell), el('span', 'ref-pick-fill'));
    body.replaceChildren(grid);
    pk.mark();
  };
  if (pages.length) show(); else body.append(el('p', 'modal-sub', empty));
  box.append(head, body, foot);
  pk.mark();
  return pk;
}

// An item's button there: its picture (if `src`), at its shape (`r`: width / height).
export function pickCell(it, src, r) {
  const c = el('button', 'ref-pick-cell', { type: 'button' });
  c._it = it;
  // Justified rows: each picture keeps its shape, rows fill the width.
  c.style.setProperty('--r', r);
  if (src) c.append(el('img', '', { loading: 'lazy', alt: '', draggable: false, src }));
  if (it.caption) c.title = it.caption;
  return c;
}


async function pickFromBoard(role = 'ref') {
  let b;
  try { b = await wholeBoard(); } catch (err) { return toast(err.message); }
  const byId = new Map(b.items.map((i) => [i.id, i]));
  // In order: the order is what the model gets.
  const chosen = withRole(role).filter((r) => byId.has(r.item)).map((r) => r.item);
  const before = new Set(chosen);
  const pages = b.pages
    .map((p) => ({ ...p, items: b.items.filter((i) => i.kind === 'image' && i.page === p.id).sort((a, c) => a.y - c.y || a.x - c.x) }))
    .filter((p) => p.items.length);
  const tab = pages.some((p) => p.id === state.currentPage) ? state.currentPage : pages[0]?.id;

  modal((box, close) => {
    const info = el('span', 'ref-info');
    const ok = button('', 'dark', () => {
      const keep = gen.refs.filter((r) => roleOf(r) !== 'ref');   // the frames
      renumberRefs(() => { gen.refs = [...chosen.map((id) => ({ ...refFromItem(byId.get(id)), role })), ...keep]; });
      renderGenControls();
      close();
      $('#gen-prompt').focus();
    });

    const cell = (it) => {
      const c = pickCell(it, imageUrl(it, 480), it.iw && it.ih ? it.iw / it.ih : 1);
      c.append(el('span', 'ref-pick-check'));
      c.onclick = () => {
        if (role !== 'ref') {
          addRefs([refFromItem(it)], role);
          close();
          return $('#gen-prompt').focus();
        }
        const i = chosen.findIndex((c) => sameImage(it).includes(c));
        if (i >= 0) chosen.splice(i, 1); else chosen.push(it.id);
        pk.mark();
      };
      return c;
    };
    const pk = picker(box, {
      title: role === 'ref' ? 'Reference images' : `${ROLES[role]} frame`, pages, tab, cell,
      empty: 'There are no images on this board yet. Add some to the board first, then use them here.',
      mark: (cells) => {
        for (const c of cells) {
          const n = chosen.findIndex((x) => sameImage(c._it).includes(x));
          c.classList.toggle('on', n >= 0);
          c.querySelector('.ref-pick-check').textContent = n < 0 ? '' : role === 'ref' ? n + 1 : '✓';
        }
        const n = chosen.length;
        ok.textContent = n ? `Use ${n} image${n === 1 ? '' : 's'}` : before.size ? 'Use none' : 'Choose images';
        ok.disabled = !n && !before.size;
        info.textContent = role !== 'ref' ? `${ROLE_HINTS[role]}. Click one to use it.` : n ? 'In the description, call them @Image1, @Image2…' : 'Click images to choose them.';
      },
    });
    pk.tabs.hidden = pages.length < 2;
    pk.foot.append(info, el('span', 'grow'), button('Cancel', 'ghost', close));
    if (role === 'ref') pk.foot.append(ok);   // (a frame is one image: clicking it is enough)
  }, 'ref-modal');
}

// ---------- @ in the description ----------
// Typing @ shows the pictures to point at: the attached ones, then the rest of
// the board. Picking one attaches it and writes its name (@Image2). The server
// turns that into whatever the model calls it.

let atMenu = null;   // { root, board, cells, at }

// The "@…" being typed, if the caret is right after one.
function atQuery() {
  const t = $('#gen-prompt');
  if (t.selectionStart !== t.selectionEnd) return null;
  const m = /(?:^|[^\p{L}\p{N}_])@([\p{L}\p{N}_]{0,30})$/u.exec(t.value.slice(0, t.selectionStart));
  return m && { text: m[1].toLowerCase(), from: t.selectionStart - m[1].length - 1 };
}

function closeAt() {
  atMenu?.root.remove();
  atMenu = null;
}

async function renderAt() {
  const q = atQuery();
  if (!q || $('#gen').hidden) return closeAt();
  if (!atMenu) {
    const root = el('div', 'menu at-menu', { onpointerdown: (e) => e.preventDefault() });   // (keep typing in the description)
    atMenu = { root, board: wholeBoard().catch(() => null), cells: [], at: 0 };
    $('#gen').append(root);
    $('#gen-menu').hidden = true;
  }
  const menu = atMenu;
  const b = await menu.board;
  if (atMenu !== menu) return;
  const now = atQuery();   // (more may have been typed meanwhile)
  if (!now) return closeAt();

  const m = modelInfo(gen.model);
  const no = m && !m.max_references ? `${modelLabel(m.id)} doesn't take reference images`
    : gen.mode === 'video' && hasFrames() ? '@ is for references. Start and end frames are used as they are, so just describe what happens between them.' : '';
  menu.cells = [];
  menu.at = 0;
  if (no) return menu.root.replaceChildren(el('p', 'at-none', no));

  const attached = withRole('ref');
  const taken = new Set(attached.map((r) => r.item));
  const page = new Map((b?.pages || []).map((p) => [p.id, p.name]));
  const found = (...words) => words.some((w) => (w || '').toLowerCase().includes(now.text));
  const groups = [
    ['Attached', attached.map((r, i) => ({ r, name: `Image ${i + 1}` })).filter((c) => found(`image${c.name.slice(6)}`, c.r.label))],
    ['On this board', (b?.items || [])
      .filter((i) => i.kind === 'image' && !sameImage(i).some((id) => taken.has(id)) && !/\.svg$/i.test(i.file) && found(i.caption, page.get(i.page)))
      .sort((x, y) => (y.page === state.currentPage) - (x.page === state.currentPage) || x.page.localeCompare(y.page) || x.y - y.y || x.x - y.x)
      .filter((i, n, all) => all.findIndex((x) => x.file === i.file) === n)   // once, though on several pages
      .map((i) => ({ r: refFromItem(i), name: i.caption || '' }))],
  ];
  if (!groups.some((g) => g[1].length)) {
    // Nothing called that: it's just text with an @ in it.
    if (now.text) return closeAt();
    return menu.root.replaceChildren(el('p', 'at-none', 'There are no images on this board yet — add some first'));
  }
  const list = el('div', 'at-list');
  for (const [title, entries] of groups) {
    if (!entries.length) continue;
    const grid = el('div', 'at-grid');
    for (const { r, name } of entries) {
      const c = el('button', 'at-cell', { type: 'button', tabIndex: -1, title: name, onclick: () => pickAt(r) });
      c.append(el('img', '', { loading: 'lazy', alt: name, draggable: false, src: r.thumb }));
      if (name) c.append(el('span', '', name));
      menu.cells.push(c);
      grid.append(c);
    }
    list.append(el('div', 'at-title', title), grid);
  }
  menu.root.replaceChildren(list);
  menu.cells[0].classList.add('on');
}

function pickAt(r) {
  const q = atQuery();
  closeAt();
  if (!q) return;
  const index = () => withRole('ref').findIndex((x) => refKey(x) === refKey(r));
  if (index() < 0) {
    const max = modelInfo(gen.model)?.max_references ?? MAX_REFS;
    if (withRole('ref').length >= max) return toast(`${modelLabel(gen.model)} takes at most ${max} reference image${max === 1 ? '' : 's'}`);
    addRefs([r]);
  }
  const t = $('#gen-prompt');
  t.focus();
  t.setRangeText(`@Image${index() + 1} `, q.from, t.selectionStart, 'end');
  growPrompt();
  renderRefWarn();
}

// Keys while the menu is open; true if it was for the menu.
export function atMenuKey(e) {
  if (!atMenu || e.isComposing) return false;
  const { cells } = atMenu;
  if (e.key === 'Escape') {
    closeAt();
  } else if (!cells.length) {
    return false;
  } else if (e.key === 'Enter' || e.key === 'Tab') {
    cells[atMenu.at].click();
  } else if (/^Arrow/.test(e.key)) {
    const cur = cells[atMenu.at].getBoundingClientRect();
    let to = atMenu.at;
    if (e.key === 'ArrowRight') to++;
    else if (e.key === 'ArrowLeft') to--;
    else {
      // The nearest one in the row below or above.
      const down = e.key === 'ArrowDown' ? 1 : -1;
      let best = Infinity;
      cells.forEach((c, i) => {
        const r = c.getBoundingClientRect(), dy = (r.top - cur.top) * down;
        const d = dy * 1000 + Math.abs(r.left - cur.left);
        if (dy > 4 && d < best) { best = d; to = i; }
      });
    }
    cells[atMenu.at].classList.remove('on');
    atMenu.at = clamp(to, 0, cells.length - 1);
    cells[atMenu.at].classList.add('on');
    cells[atMenu.at].scrollIntoView({ block: 'nearest' });
  } else {
    return false;
  }
  e.preventDefault();
  e.stopPropagation();
  return true;
}

// ---------- references of an earlier generation ----------

// To generate again: the same prompt and images, as far as they're still on
// the board. If some are gone, says so, and takes them out of the prompt.
export async function remake(g) {
  const list = g.references || [];
  let prompt = g.prompt, missing = 0;
  const refs = [];
  if (list.length) {
    let b;
    try { b = await wholeBoard(); } catch (err) { toast(err.message); throw err; }
    const on = new Map(b.items.map((i) => [i.id, i]));
    const names = [null];   // old number -> new number (0: gone)
    let n = 0;
    list.forEach((r, i) => {
      const it = on.get(r.item), role = recordRole(g, r, i);
      if (it) refs.push({ ...refFromItem(it), role });
      else missing++;
      if (role === 'ref') names.push(it ? ++n : 0);
    });
    if (missing) {
      prompt = prompt.replace(/@image(\d+)( ?)/gi, (all, k, space) => names[k] == null ? all : names[k] ? `@Image${names[k]}${space}` : '');
      toast(`${missing === 1 ? 'One image is' : missing + ' images are'} no longer on the board, so left out`, 5000);
    }
  }
  return {
    mode: g.media || 'image', prompt, refs, missing, model: g.model, aspect: g.aspect_ratio || undefined,
    resolution: g.resolution, duration: g.seconds, audio: g.audio,
  };
}

// (the first videos were made without noting it: start frame, then end frame)
export const recordRole = (g, r, i) => ({ first_frame: 'start', last_frame: 'end', reference: 'ref' })[r.role]
  || (g.media === 'video' ? ['start', 'end'][i] : 'ref');

// The references of a generation, for its details panel.
export function refsSection(g, close) {
  const list = g?.references || [];
  if (!list.length) return null;
  const box = el('div', 'gd-refs');
  box.append(el('div', 'gd-label', recordRole(g, list[0], 0) !== 'ref' ? (list.length === 1 ? 'Start frame' : 'Start and end frame') : list.length === 1 ? 'Reference image' : `Reference images (${list.length})`));
  const row = el('div', 'gd-refs-row');
  for (const r of list) {
    const b = el('button', 'gd-ref', { type: 'button', title: r.item ? 'Show it on the board' : r.url ? r.url : 'Uploaded image' });
    b.append(el('img', '', { alt: '', src: filesUrl(r.file, 480) }));
    b.onclick = async () => {
      if (r.item) {
        // it may be on another page
        try {
          const places = (await wholeBoard()).items.filter((i) => sameImage(i).includes(r.item));
          const it = places.find((i) => i.page === state.currentPage) || places[0];   // (here, if it's here too)
          if (!it) return toast('That image is no longer on the board');
          close();
          if (it.page !== state.currentPage) await showPage(it.page);
          focusItem(it.id);
        } catch (err) { toast(err.message); }
      } else {
        window.open(fileUrl(r.file), '_blank');
      }
    };
    row.append(b);
  }
  box.append(row);
  return box;
}

// The attach button, and the prompt's @ menu.
export function install() {
  refsRow.hidden = true;
  $('#gen').insertBefore(refsRow, $('#gen-prompt'));
  $('#gen .gen-model-wrap').before(attachBtn);
  $('#gen-prompt').addEventListener('input', renderRefWarn);
  hooks.genControls.push(renderRefs);
  // Files pasted into the description go on the board, like anywhere else.
  $('#gen-prompt').addEventListener('paste', (e) => {
    const files = [...(e.clipboardData?.files || [])].filter(isMedia);
    if (!files.length) return;
    e.preventDefault();
    if (state.locked) return toast('Unlock to add things', 1600);
    uploadFiles(files, viewCenter());
  });
  $('#gen-prompt').addEventListener('input', renderAt);
  $('#gen-prompt').addEventListener('click', () => { if (atMenu) renderAt(); });
  $('#gen-prompt').addEventListener('blur', closeAt);
  // On an image's toolbar: start a new generation from it.
  hooks.itemTools.push((inner, item) => {
    if (item.kind !== 'image') return;
    inner.append(toolBtn(icon('paperclip', 17), 'Use as reference for a new image', () => {
      const it = state.items.get(item.id);
      if (!it) return;
      const refs = gen.refs.some((r) => r.item === it.id) ? gen.refs : [...gen.refs, { ...refFromItem(it), role: 'ref' }];
      openGen({ mode: 'image', refs, at: besideItem(it.id) || undefined });
    }));
  });
}
