// Reference images for generation: attach pictures the model should work from
// (edit, restyle, combine, keep a character consistent…). A reference is an
// image already on the board (any page), an uploaded file, or a copy kept from
// an earlier generation. The server keeps a copy of each in the board's .refs
// folder, so a generation's record stays whole.
//
// A reference here: { item | file | data | url, thumb, label }

ICONS.paperclip = '<path d="m20 11.5-7.8 7.8a5 5 0 0 1-7.1-7.1l8.3-8.3a3.3 3.3 0 0 1 4.7 4.7l-8.3 8.3a1.7 1.7 0 0 1-2.4-2.4l7.6-7.6"/>';

const MAX_REFS = 16;
// Uploads are shrunk in the browser first: the model doesn't need more, and
// it keeps uploads from a phone quick.
const REF_EDGE = 2048;

const refsRow = el('div', 'gen-refs');
refsRow.hidden = true;
$('#gen').insertBefore(refsRow, $('#gen-prompt'));

const attachBtn = el('button', 'icon-btn sm gen-attach');
attachBtn.type = 'button';
attachBtn.innerHTML = icon('paperclip', 16);
attachBtn.title = 'Attach reference images';
$('#gen .gen-model-wrap').before(attachBtn);

const fileInput = el('input');
fileInput.type = 'file';
fileInput.accept = 'image/*';
fileInput.multiple = true;
fileInput.hidden = true;
$('#gen').append(fileInput);

const filesUrl = (rel, w) => fileUrl(rel) + (w ? '?w=' + w : '');
const refKey = (r) => r.item ? 'i:' + r.item : r.file ? 'f:' + r.file : r.url ? 'u:' + r.url : 'd:' + r.data.length + r.data.slice(-64);

function addRefs(list) {
  let added = 0, full = false;
  for (const r of list) {
    if (gen.refs.some((x) => refKey(x) === refKey(r))) continue;
    if (gen.refs.length >= MAX_REFS) { full = true; break; }
    gen.refs.push(r);
    added++;
  }
  if (full) toast(`At most ${MAX_REFS} reference images`);
  renderRefs();
  return added;
}

const refFromItem = (it) => ({ item: it.id, thumb: imageUrl(it, 480), label: it.caption || 'Image from the board' });

function renderRefs() {
  const refs = gen.refs;
  const m = modelInfo(gen.model);
  refsRow.replaceChildren();
  refsRow.hidden = !refs.length;
  attachBtn.classList.toggle('has', refs.length > 0);
  attachBtn.title = m && !m.max_references
    ? 'Attach reference images (this model doesn\'t take them)'
    : m?.max_references ? `Attach reference images (up to ${m.max_references})` : 'Attach reference images';
  refs.forEach((r, i) => {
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
    x.onclick = () => { gen.refs.splice(i, 1); renderRefs(); $('#gen-prompt').focus(); };
    chip.append(img, x);
    refsRow.append(chip);
  });
  // Does the chosen model take this many?
  let warn = '';
  if (m) {
    const name = modelLabel(gen.model);
    if (refs.length && !m.max_references) warn = `${name} doesn't take reference images`;
    else if (refs.length > m.max_references) warn = `${name} takes at most ${m.max_references}`;
    else if (refs.length < m.min_references) warn = `${name} needs ${m.min_references} reference image${m.min_references === 1 ? '' : 's'}`;
  }
  if (warn) {
    refsRow.hidden = false;
    refsRow.append(el('span', 'ref-warn', warn));
  }
}
hooks.genControls.push(renderRefs);

// ---------- attaching ----------

attachBtn.onclick = () => lbOpen(attachBtn, null, 'ref-menu', (root) => {
  const row = (ic, label, fn) => {
    const b = el('button', 'ref-opt');
    b.type = 'button';
    b.innerHTML = icon(ic, 16);
    b.append(el('span', '', label));
    b.onclick = () => { lbClose(); fn(); };
    root.append(b);
  };
  row('pages', 'From this board…', pickFromBoard);
  row('image', 'Upload from device…', () => fileInput.click());
});

fileInput.onchange = async () => {
  const files = [...fileInput.files];
  fileInput.value = '';
  await addFiles(files);
};

async function addFiles(files) {
  const imgs = files.filter((f) => f.type.startsWith('image/'));
  if (!imgs.length) return false;
  const refs = [];
  for (const f of imgs) {
    if (f.type === 'image/svg+xml') { toast('SVG images can\'t be used as references'); continue; }
    try {
      const data = await shrinkFile(f);
      refs.push({ data, thumb: data, label: f.name });
    } catch { toast(`Couldn't read ${f.name}`); }
  }
  addRefs(refs);
  $('#gen-prompt').focus();
  return true;
}

// A data: URL of the picture, at most REF_EDGE px on its longer side.
async function shrinkFile(file) {
  const raw = await new Promise((ok, fail) => {
    const r = new FileReader();
    r.onload = () => ok(r.result);
    r.onerror = fail;
    r.readAsDataURL(file);
  });
  if (file.type === 'image/gif') return raw;   // may be animated: send as it is
  try {
    const bmp = await createImageBitmap(file);
    const k = REF_EDGE / Math.max(bmp.width, bmp.height);
    if (k >= 1 && file.size < 4e6) return raw;
    const w = Math.round(bmp.width * Math.min(k, 1)), h = Math.round(bmp.height * Math.min(k, 1));
    const c = document.createElement('canvas');
    c.width = w; c.height = h;
    c.getContext('2d').drawImage(bmp, 0, 0, w, h);
    const png = file.type === 'image/png';   // keep transparency
    return c.toDataURL(png ? 'image/png' : 'image/jpeg', 0.9);
  } catch {
    return raw;
  }
}

// Paste an image into the prompt: attach it.
$('#gen-prompt').addEventListener('paste', (e) => {
  const files = [...(e.clipboardData?.files || [])].filter((f) => f.type.startsWith('image/'));
  if (!files.length) return;
  e.preventDefault();
  addFiles(files);
});

// Drop images on the panel: attach them.
hooks.genDrop.push((e) => {
  const panel = $('#gen');
  if (panel.hidden) return false;
  const r = panel.getBoundingClientRect();
  if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top - 40 || e.clientY > r.bottom) return false;
  const files = [...(e.dataTransfer?.files || [])];
  if (!files.some((f) => f.type.startsWith('image/'))) return false;
  addFiles(files);
  return true;
});

// ---------- picking images on the board ----------

async function pickFromBoard() {
  let b;
  try { b = await api('GET', '/api/board'); } catch (err) { return toast(err.message); }
  const byId = new Map(b.items.map((i) => [i.id, i]));
  // In order: the order is what the model gets.
  const chosen = gen.refs.filter((r) => r.item && byId.has(r.item)).map((r) => r.item);
  const before = new Set(chosen);
  const pages = b.pages
    .map((p) => ({ ...p, imgs: b.items.filter((i) => i.kind === 'image' && i.page === p.id).sort((a, c) => a.y - c.y || a.x - c.x) }))
    .filter((p) => p.imgs.length);
  let tab = pages.some((p) => p.id === currentPage) ? currentPage : pages[0]?.id;

  modal((box, close) => {
    const head = el('div', 'ref-head');
    head.append(el('h2', 'ref-title', 'Reference images'));
    const tabs = el('div', 'ref-tabs');
    head.append(tabs);
    const body = el('div', 'ref-pick');
    const foot = el('div', 'ref-foot');
    const info = el('span', 'ref-info');
    const ok = button('', 'dark', () => {
      const keep = gen.refs.filter((r) => !r.item);   // uploads etc. stay, after the board images
      gen.refs = [...chosen.map((id) => refFromItem(byId.get(id))), ...keep];
      renderRefs();
      close();
      $('#gen-prompt').focus();
    });
    foot.append(info, el('span', 'grow'), button('Cancel', 'ghost', close), ok);

    const cells = new Map();   // id -> cell
    const mark = () => {
      for (const [id, cell] of cells) {
        const n = chosen.indexOf(id);
        cell.classList.toggle('on', n >= 0);
        cell.querySelector('.ref-pick-check').textContent = n >= 0 ? n + 1 : '';
      }
      const n = chosen.length;
      ok.textContent = n ? `Use ${n} image${n === 1 ? '' : 's'}` : before.size ? 'Use none' : 'Choose images';
      ok.disabled = !n && !before.size;
      info.textContent = n ? 'Numbers show the order the model gets them in.' : 'Click images to choose them.';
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
        const i = chosen.indexOf(it.id);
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
    if (!pages.length) body.append(el('p', 'modal-sub', 'There are no images on this board yet.'));
    else show();
    if (pages.length < 2) tabs.hidden = true;
    box.append(head, body, foot);
    mark();
  }, 'ref-modal');
}

// On an image's toolbar: start a new generation from it.
hooks.itemTools.push((inner, item) => {
  if (item.kind !== 'image') return;
  const b = toolBtn(icon('paperclip', 17), 'Use as reference for a new image', () => {
    const it = items.get(item.id);
    if (!it) return;
    const refs = gen.refs.some((r) => r.item === it.id) ? gen.refs : [...gen.refs, refFromItem(it)];
    openGen({ refs, at: besideItem(it.id) || undefined });
  });
  inner.append(b);
});

// ---------- references of an earlier generation ----------

// To generate again with the same references: the board images if they're
// still there, otherwise the copies kept in .refs.
async function refsFromRecord(g) {
  const list = g?.references || [];
  if (!list.length) return [];
  let present = new Map();
  try { present = new Map((await api('GET', '/api/board')).items.map((i) => [i.id, i])); } catch {}
  return list.map((r) => r.item && present.has(r.item)
    ? refFromItem(present.get(r.item))
    : { file: r.file, thumb: filesUrl(r.file, 480), label: 'Reference from an earlier generation' });
}

// The references of a generation, for its details panel.
function refsSection(g, close) {
  const list = g?.references || [];
  if (!list.length) return null;
  const box = el('div', 'gd-refs');
  box.append(el('div', 'gd-label', list.length === 1 ? 'Reference image' : `Reference images (${list.length})`));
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
          const it = (await api('GET', '/api/board')).items.find((i) => i.id === r.item);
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
