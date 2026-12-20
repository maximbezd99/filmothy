// Images for a generation to work from (edit, restyle, combine, keep a
// character consistent, start a video…). They're always images on the board
// (any page): anything else has to be added to the board first. The server
// keeps a copy of each in the board's .refs folder, so a generation's record
// stays whole.
//
// One here: { item, thumb, label, role }

ICONS.paperclip = '<path d="m20 11.5-7.8 7.8a5 5 0 0 1-7.1-7.1l8.3-8.3a3.3 3.3 0 0 1 4.7 4.7l-8.3 8.3a1.7 1.7 0 0 1-2.4-2.4l7.6-7.6"/>';

const MAX_REFS = 16;
const refsRow = el('div', 'gen-refs');
refsRow.hidden = true;
$('#gen').insertBefore(refsRow, $('#gen-prompt'));

const attachBtn = el('button', 'icon-btn sm gen-attach');
attachBtn.type = 'button';
attachBtn.innerHTML = icon('paperclip', 16);
attachBtn.title = 'Attach reference images';
$('#gen .gen-model-wrap').before(attachBtn);

const filesUrl = (rel, w) => fileUrl(rel) + (w ? '?w=' + w : '');
const refKey = (r) => r.item;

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
const withRole = (role) => gen.refs.filter((r) => roleOf(r) === role);
const hasFrames = () => gen.refs.some((r) => roleOf(r) !== 'ref');
// The roles the chosen video model has.
const rolesFor = (m) => ['start', 'end', 'ref'].filter((r) => !m || { start: m.first_frame, end: m.last_frame, ref: m.max_references }[r]);

// Prompts point at references by number (@Image1). When `change` moves them
// around, the prompt keeps pointing at the same pictures.
function renumberRefs(change) {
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

function addRefs(list, role = 'ref') {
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
const refFromItem = (it) => ({ item: it.id, same: sameImage(it), thumb: imageUrl(it, 480), label: it.caption || 'Image from the board' });

// What's wrong with the attached images for the chosen model ('' if nothing).
function refsProblem() {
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
$('#gen-prompt').addEventListener('input', renderRefWarn);

function refChip(r, label) {
  const chip = el('div', 'ref-chip');
  const img = el('img');
  img.src = r.thumb;
  img.alt = '';
  img.draggable = false;
  chip.title = r.label || '';
  const x = el('button', 'ref-x');
  x.type = 'button';
  x.title = 'Remove';
  x.innerHTML = icon('x', 12);
  x.onclick = () => {
    renumberRefs(() => { gen.refs = gen.refs.filter((o) => o !== r); });
    renderGenControls();
    $('#gen-prompt').focus();
  };
  chip.append(img, x);
  if (gen.mode === 'video') {
    const b = el('button', 'ref-role', label);
    b.type = 'button';
    b.title = 'Change what this image is for';
    b.insertAdjacentHTML('beforeend', icon('chevron', 9));
    b.onclick = () => roleMenu(b, { current: roleOf(r), others: gen.refs.filter((x) => x !== r), roles: rolesFor(modelInfo(gen.model)) }, (role) => setRole(r, role));
    chip.append(b);
  } else {
    chip.append(el('span', 'ref-role', label));
  }
  return chip;
}

// An empty place for an image in a video.
function refSlot(role) {
  const b = el('button', 'ref-slot');
  b.type = 'button';
  b.dataset.role = role;
  b.innerHTML = icon('plus', 15);
  b.append(el('span', '', ROLES[role]));
  const blocked = role === 'ref' ? hasFrames() : withRole('ref').length > 0;
  const why = role === 'ref' ? 'Remove the start and end frames to use references instead' : 'Remove the references to use start and end frames instead';
  b.classList.toggle('blocked', blocked);
  b.title = blocked ? why : ROLE_HINTS[role];
  b.onclick = () => (blocked ? toast(why) : pickFromBoard(role));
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
hooks.genControls.push(renderRefs);

// ---------- attaching ----------

// Images come from the board only: to use another one, add it there first.
attachBtn.onclick = () => pickFromBoard('ref');

const MIX = 'A video takes either start/end frames or references, not both';

// What is this image for in the video? `others` are the rest of its images.
function roleMenu(anchor, { current, others, roles = Object.keys(ROLES) }, choose) {
  const frames = others.some((r) => (r.role || 'ref') !== 'ref'), refs = others.some((r) => (r.role || 'ref') === 'ref');
  lbOpen(anchor, null, 'ref-menu', (root) => {
    for (const role of roles) {
      const b = el('button', 'ref-opt');
      b.type = 'button';
      b.disabled = role !== current && (role === 'ref' ? frames : refs);
      const text = el('span', 'ref-opt-text', role === 'ref' ? 'Reference' : `${ROLES[role]} frame`);
      text.append(el('small', '', b.disabled ? MIX : ROLE_HINTS[role]));
      const check = el('i', 'lb-check');
      if (role === current) check.innerHTML = icon('check', 16);
      b.append(text, check);
      b.onclick = () => { lbClose(); if (role !== current) choose(role); $('#gen-prompt').focus(); };
      root.append(b);
    }
  });
}

// Files pasted into the description go on the board, like anywhere else.
$('#gen-prompt').addEventListener('paste', (e) => {
  const files = [...(e.clipboardData?.files || [])].filter(isMedia);
  if (!files.length) return;
  e.preventDefault();
  if (locked) return toast('Unlock to add things', 1600);
  uploadFiles(files, viewCenter());
});

// ---------- picking images on the board ----------

async function pickFromBoard(role = 'ref') {
  let b;
  try { b = await api('GET', '/api/board'); } catch (err) { return toast(err.message); }
  const byId = new Map(b.items.map((i) => [i.id, i]));
  // In order: the order is what the model gets.
  const chosen = withRole(role).filter((r) => byId.has(r.item)).map((r) => r.item);
  const before = new Set(chosen);
  const pages = b.pages
    .map((p) => ({ ...p, imgs: b.items.filter((i) => i.kind === 'image' && i.page === p.id).sort((a, c) => a.y - c.y || a.x - c.x) }))
    .filter((p) => p.imgs.length);
  let tab = pages.some((p) => p.id === currentPage) ? currentPage : pages[0]?.id;

  modal((box, close) => {
    const head = el('div', 'ref-head');
    head.append(el('h2', 'ref-title', role === 'ref' ? 'Reference images' : `${ROLES[role]} frame`));
    const tabs = el('div', 'ref-tabs');
    head.append(tabs);
    const body = el('div', 'ref-pick');
    const foot = el('div', 'ref-foot');
    const info = el('span', 'ref-info');
    const ok = button('', 'dark', () => {
      const keep = gen.refs.filter((r) => roleOf(r) !== 'ref');   // the frames
      renumberRefs(() => { gen.refs = [...chosen.map((id) => ({ ...refFromItem(byId.get(id)), role })), ...keep]; });
      renderGenControls();
      close();
      $('#gen-prompt').focus();
    });
    foot.append(info, el('span', 'grow'), button('Cancel', 'ghost', close));
    if (role === 'ref') foot.append(ok);   // (a frame is one image: clicking it is enough)

    const cells = new Map();   // id -> cell
    const mark = () => {
      for (const [id, cell] of cells) {
        const n = chosen.findIndex((c) => sameImage(byId.get(id)).includes(c));
        cell.classList.toggle('on', n >= 0);
        cell.querySelector('.ref-pick-check').textContent = n < 0 ? '' : role === 'ref' ? n + 1 : '✓';
      }
      const n = chosen.length;
      ok.textContent = n ? `Use ${n} image${n === 1 ? '' : 's'}` : before.size ? 'Use none' : 'Choose images';
      ok.disabled = !n && !before.size;
      info.textContent = role !== 'ref' ? `${ROLE_HINTS[role]}. Click one to use it.` : n ? 'In the description, call them @Image1, @Image2…' : 'Click images to choose them.';
    };
    const cell = (it) => {
      const c = el('button', 'ref-pick-cell');
      c.type = 'button';
      const r = it.iw && it.ih ? it.iw / it.ih : 1;
      // Justified rows: each picture keeps its shape, rows fill the width.
      c.style.setProperty('--r', r);
      const img = el('img');
      img.loading = 'lazy';
      img.alt = '';
      img.draggable = false;
      img.src = imageUrl(it, 480);
      c.append(img, el('span', 'ref-pick-check'));
      if (it.caption) c.title = it.caption;
      c.onclick = () => {
        if (role !== 'ref') {
          addRefs([refFromItem(it)], role);
          close();
          return $('#gen-prompt').focus();
        }
        const i = chosen.findIndex((c) => sameImage(it).includes(c));
        if (i >= 0) chosen.splice(i, 1); else chosen.push(it.id);
        mark();
      };
      cells.set(it.id, c);
      return c;
    };
    const show = () => {
      tabs.replaceChildren();
      for (const p of pages) {
        const t = el('button', 'ref-tab' + (p.id === tab ? ' on' : ''));
        t.type = 'button';
        t.append(el('span', '', p.name), el('small', '', String(p.imgs.length)));
        t.onclick = () => { tab = p.id; show(); body.scrollTop = 0; };
        tabs.append(t);
      }
      cells.clear();
      const grid = el('div', 'ref-pick-grid');
      for (const it of pages.find((p) => p.id === tab)?.imgs || []) grid.append(cell(it));
      grid.append(el('span', 'ref-pick-fill'));   // keeps the last row from stretching
      body.replaceChildren(grid);
      mark();
    };
    if (!pages.length) body.append(el('p', 'modal-sub', 'There are no images on this board yet. Add some to the board first, then use them here.'));
    else show();
    if (pages.length < 2) tabs.hidden = true;
    box.append(head, body, foot);
    mark();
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
    const root = el('div', 'menu at-menu');
    root.onpointerdown = (e) => e.preventDefault();   // keep typing in the description
    atMenu = { root, board: api('GET', '/api/board').catch(() => null), cells: [], at: 0 };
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
      .sort((x, y) => (y.page === currentPage) - (x.page === currentPage) || x.page.localeCompare(y.page) || x.y - y.y || x.x - y.x)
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
      const c = el('button', 'at-cell');
      c.type = 'button';
      c.tabIndex = -1;
      c.title = name;
      const img = el('img');
      img.loading = 'lazy';
      img.alt = name;
      img.draggable = false;
      img.src = r.thumb;
      c.append(img);
      if (name) c.append(el('span', '', name));
      c.onclick = () => pickAt(r);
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
function atMenuKey(e) {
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
$('#gen-prompt').addEventListener('input', renderAt);
$('#gen-prompt').addEventListener('click', () => { if (atMenu) renderAt(); });
$('#gen-prompt').addEventListener('blur', closeAt);

// On an image's toolbar: start a new generation from it.
hooks.itemTools.push((inner, item) => {
  if (item.kind !== 'image') return;
  const b = toolBtn(icon('paperclip', 17), 'Use as reference for a new image', () => {
    const it = items.get(item.id);
    if (!it) return;
    const refs = gen.refs.some((r) => r.item === it.id) ? gen.refs : [...gen.refs, { ...refFromItem(it), role: 'ref' }];
    openGen({ mode: 'image', refs, at: besideItem(it.id) || undefined });
  });
  inner.append(b);
});

// ---------- references of an earlier generation ----------

// To generate again: the same prompt and images, as far as they're still on
// the board. If some are gone, says so, and takes them out of the prompt.
async function remake(g) {
  const list = g.references || [];
  let prompt = g.prompt, missing = 0;
  const refs = [];
  if (list.length) {
    let b;
    try { b = await api('GET', '/api/board'); } catch (err) { toast(err.message); throw err; }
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
const recordRole = (g, r, i) => ({ first_frame: 'start', last_frame: 'end', reference: 'ref' })[r.role]
  || (g.media === 'video' ? ['start', 'end'][i] : 'ref');

// The references of a generation, for its details panel.
function refsSection(g, close) {
  const list = g?.references || [];
  if (!list.length) return null;
  const box = el('div', 'gd-refs');
  box.append(el('div', 'gd-label', recordRole(g, list[0], 0) !== 'ref' ? (list.length === 1 ? 'Start frame' : 'Start and end frame') : list.length === 1 ? 'Reference image' : `Reference images (${list.length})`));
  const row = el('div', 'gd-refs-row');
  for (const r of list) {
    const b = el('button', 'gd-ref');
    b.type = 'button';
    const img = el('img');
    img.alt = '';
    img.src = filesUrl(r.file, 480);
    b.append(img);
    b.title = r.item ? 'Show it on the board' : r.url ? r.url : 'Uploaded image';
    b.onclick = async () => {
      if (r.item) {
        // it may be on another page
        try {
          const all = (await api('GET', '/api/board')).items.filter((i) => sameImage(i).includes(r.item));
          const it = all.find((i) => i.page === currentPage) || all[0];   // (here, if it's here too)
          if (!it) return toast('That image is no longer on the board');
          close();
          if (it.page !== currentPage) await showPage(it.page);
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
