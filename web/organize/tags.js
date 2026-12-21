// Disabling and tagging items: toolbar buttons, the tag menu, and how disabled
// and tagged items look on the board.

import { upsert } from '../board/draw.js';
import { changeItem } from '../board/edit.js';
import { toolBtn } from '../board/select.js';
import { api } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { state } from '../core/state.js';
import { sentence } from '../lib/format.js';
import { el, toast } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { hoverMenu, lbClose, lbMenu, lbOpen, lbPlace, lbSoftRefresh } from '../ui/popover.js';
import { boardZones, renderZones, skipSwitch } from './zones.js';

const TAG_COLORS = ['gray', 'red', 'orange', 'yellow', 'green', 'blue', 'purple', 'pink'];

export const isDisabled = (it) => it?.priority === 'disabled';
const tagsOf = (it) => it?.tags || [];           // its own
const zoneTagsOf = (it) => it?.zone_tags || [];   // from the zones it's in
export const boardTags = () => state.board?.tags || [];

// ---------- tags ----------

export function nextTagColor() {
  const used = new Set(boardTags().map((t) => t.color));
  const order = ['blue', 'green', 'orange', 'purple', 'pink', 'yellow', 'red', 'gray'];
  return order.find((c) => !used.has(c)) || order[boardTags().length % order.length];
}

export function swatches(current, onPick) {
  const row = el('div', 'lb-swatches');
  for (const c of TAG_COLORS) {
    const s = el('button', 'lb-swatch lb-c-' + c + (c === current ? ' on' : ''), { type: 'button', title: sentence(c), onclick: () => onPick(c) });
    s.dataset.color = c;
    row.append(s);
  }
  return row;
}


function toggleTag(id, tagId) {
  const it = state.items.get(id);
  if (!it) return;
  const tags = tagsOf(it);
  if (tags.includes(tagId)) changeItem(id, 'Remove tag', { tags: tags.filter((t) => t !== tagId) });
  else changeItem(id, 'Add tag', { tags: [...tags, tagId] });
}

function refreshAllChips() {
  for (const [id, node] of state.nodes) {
    const it = state.items.get(id);
    if (it) renderChips(node, it);
  }
}

export async function createTag(name, color) {
  const t = await api('POST', '/api/tags', { name, color });
  if (!state.board) return t;
  state.board.tags = state.board.tags || [];
  if (!state.board.tags.some((x) => x.id === t.id)) state.board.tags.push(t);
  return t;
}

export async function updateTag(tagId, patch) {
  const t = await api('PATCH', '/api/tags/' + encodeURIComponent(tagId), patch);
  const cur = boardTags().find((x) => x.id === tagId);
  if (cur) Object.assign(cur, t && t.id ? t : patch);
  refreshAllChips();
  renderZones();
}

async function deleteTag(tagId) {
  await api('DELETE', '/api/tags/' + encodeURIComponent(tagId));
  if (state.board) state.board.tags = boardTags().filter((x) => x.id !== tagId);
  if (state.board) { state.board.zones = boardZones().filter((z) => z.tag !== tagId); renderZones(); }
  for (const it of state.items.values()) {
    if (tagsOf(it).includes(tagId)) { it.tags = it.tags.filter((t) => t !== tagId); upsert(it); }
  }
}
// A menu's search field (with an icon), its list, and the place for "Create …".
export function lbSearch(root, ic, placeholder, maxLength) {
  const field = el('div', 'lb-field', { innerHTML: icon(ic, 16) });
  const input = el('input', '', { placeholder, autocomplete: 'off', spellcheck: false, maxLength });
  field.append(input);
  const list = el('div', 'lb-list'), create = el('div', 'lb-create');
  root.append(field, list, create);
  return { field, input, list, create };
}

// "Create <name>" as a new tag of that color (unless `hidden`).
export function lbCreate(create, hidden, color, name, onclick) {
  create.replaceChildren();
  create.hidden = hidden;
  if (hidden) return;
  const b = el('button', 'lb-create-btn', { type: 'button', onclick });
  b.append(el('span', 'lb-dot lb-c-' + color), el('span', 'lb-tag-name'), el('span', 'lb-enter', '↵'));
  b.children[1].append('Create ', el('b', '', name));
  create.append(b);
}


function tagMenu(anchor, id) {
  lbOpen(anchor, id, 'lb-tags', (root, m) => {
    let editingId = null;     // tag whose settings are open
    let confirmDel = null;    // tag waiting for a second click to delete
    let newColor = nextTagColor();
    let colorPicked = false;
    let busy = false;

    const { input, list, create } = lbSearch(root, 'tag', 'Add or find a tag', 60);

    const query = () => input.value.trim();
    const exact = () => boardTags().find((t) => t.name.toLowerCase() === query().toLowerCase());

    async function doCreate() {
      const name = query();
      if (!name || busy) return;
      const found = exact();
      if (found) {
        if (!tagsOf(state.items.get(id)).includes(found.id)) toggleTag(id, found.id);
        input.value = '';
        return m.refresh();
      }
      busy = true;
      try {
        const t = await createTag(name, newColor);
        const it = state.items.get(id);
        if (it && !tagsOf(it).includes(t.id)) changeItem(id, 'Add tag', { tags: [...tagsOf(it), t.id] });
        input.value = '';
        colorPicked = false;
        newColor = nextTagColor();
      } catch (err) {
        toast(err.message);
      } finally {
        busy = false;
        if (lbMenu === m) { m.refresh(); input.focus(); }
      }
    }

    function editor(t) {
      const box = el('div', 'lb-edit'), name = el('input', 'lb-name', { value: t.name, maxLength: 60, spellcheck: false });
      const commit = async () => {
        const v = name.value.trim();
        if (!v || v === t.name) { name.value = t.name; return; }
        try { await updateTag(t.id, { name: v }); } catch (err) { toast(err.message); name.value = t.name; }
        if (lbMenu === m) m.refresh();
      };
      name.onkeydown = (e) => {
        if (e.key === 'Enter') { e.preventDefault(); commit(); input.focus(); }
      };
      name.onblur = commit;
      const sw = swatches(t.color, async (c) => {
        try { await updateTag(t.id, { color: c }); } catch (err) { toast(err.message); }
        if (lbMenu === m) m.refresh();
      });
      const uses = [...state.all.values()].filter((it) => tagsOf(it).includes(t.id) || zoneTagsOf(it).includes(t.id)).length;
      const zoned = boardZones().filter((z) => z.tag === t.id).length;
      const del = el('button', 'lb-del' + (confirmDel === t.id ? ' confirm' : ''), { type: 'button' });
      if (confirmDel === t.id) {
        del.innerHTML = icon('trash', 15) + `<span>Delete from ${uses === 1 ? '1 item' : uses + ' items'}${zoned ? ', with its zone' + (zoned > 1 ? 's' : '') : ''}?</span><small>Confirm</small>`;
      } else {
        del.innerHTML = icon('trash', 15) + '<span>Delete tag</span>' +
          (uses ? `<small>on ${uses === 1 ? '1 item' : uses + ' items'}</small>` : '');
      }
      del.onclick = async () => {
        if (!(uses || zoned) || confirmDel === t.id) {
          try { await deleteTag(t.id); } catch (err) { toast(err.message); }
          editingId = confirmDel = null;
        } else {
          confirmDel = t.id;
        }
        if (lbMenu === m) m.refresh();
      };
      box.append(name, sw, skipSwitch(t, () => { if (lbMenu === m) m.refresh(); }), del);
      return box;
    }

    m.refresh = () => {
      const it = state.items.get(id);
      if (!it) return lbClose();
      const on = new Set(tagsOf(it));
      const q = query().toLowerCase();
      const shown = boardTags().filter((t) => !q || t.name.toLowerCase().includes(q));
      list.replaceChildren();
      for (const t of shown) {
        const row = el('div', 'lb-row' + (on.has(t.id) ? ' on' : '') + (editingId === t.id ? ' open' : ''));
        row.dataset.tag = t.id;
        const tog = el('button', 'lb-toggle', { type: 'button', onclick: () => { toggleTag(id, t.id); input.focus({ preventScroll: true }); } });
        tog.append(el('span', 'lb-dot lb-c-' + t.color), el('span', 'lb-tag-name', t.name));
        if (zoneTagsOf(it).includes(t.id)) tog.append(el('span', 'lb-from', 'from its zone'));
        tog.append(el('span', 'lb-check', { innerHTML: on.has(t.id) ? icon('check', 16) : '' }));
        const more = el('button', 'lb-more', { type: 'button', title: 'Color, name, delete', innerHTML: icon('dots', 16), onclick: () => {
          editingId = editingId === t.id ? null : t.id;
          confirmDel = null;
          m.refresh();
        } });
        row.append(tog, more);
        list.append(row);
        if (editingId === t.id) list.append(editor(t));
      }
      if (!boardTags().length && !q) list.append(el('div', 'lb-empty', 'No tags yet. Type a name to make one.'));
      else if (!shown.length && !q) list.append(el('div', 'lb-empty', 'No tags yet.'));
      list.hidden = !list.children.length;

      if (!colorPicked && query() && !exact()) newColor = nextTagColor();
      lbCreate(create, !q || !!exact(), newColor, query(), doCreate);
      if (!create.hidden) create.append(swatches(newColor, (c) => { newColor = c; colorPicked = true; m.refresh(); input.focus(); }));
      lbPlace();
    };

    input.oninput = () => { editingId = confirmDel = null; m.refresh(); };
    input.onkeydown = (e) => {
      if (e.key === 'Enter') { e.preventDefault(); doCreate(); }
    };
    m.refresh();
    requestAnimationFrame(() => input.focus({ preventScroll: true }));
  });
}

// ---------- on the board ----------

// Only the item that's pointed at or selected shows its tags, so only that one
// has chips: with zones nearly every item has a tag, and hundreds of unseen
// chips would slow the board down.
let chipsFor = null;   // id of the item that's pointed at
export function showChipsOf(id) {
  if (id === chipsFor) return;
  const before = chipsFor;
  chipsFor = id;
  for (const i of [before, id]) if (i && state.nodes.has(i) && state.items.has(i)) renderChips(state.nodes.get(i), state.items.get(i));
}

export function renderChips(node, it) {
  const byId = new Map(boardTags().map((t) => [t.id, t]));
  const own = new Set(tagsOf(it));
  const tags = [...new Set([...own, ...zoneTagsOf(it)])].map((t) => byId.get(t)).filter(Boolean);
  // An invisible frame the size of the image (or the whole text item) holds the chips.
  let frame = node.querySelector(':scope > .lb-chips-frame');
  if (!tags.length || (it.id !== chipsFor && it.id !== state.selectedId)) { frame?.remove(); return; }
  if (!frame) {
    frame = el('div', 'lb-chips-frame');
    frame.append(el('div', 'lb-chips'));
    node.insertBefore(frame, node.querySelector(':scope > .tools'));
  }
  if (it.kind !== 'text') frame.style.aspectRatio = it.iw && it.ih ? `${it.iw} / ${it.ih}` : '1';
  const box = frame.firstChild;
  const key = tags.map((t) => t.id + ':' + own.has(t.id) + ':' + t.color + ':' + t.name).join('|');
  if (box.dataset.key === key) return;
  box.dataset.key = key;
  box.replaceChildren(...tags.map((t) => el('span', 'lb-chip lb-c-' + t.color + (own.has(t.id) ? '' : ' from-zone'), t.name)));
}

// The Disable and Tags buttons, and the chips.
export function install() {
  hooks.itemTools.push((inner, item, node) => {
    const off = toolBtn(icon('eyeOff', 17), 'Disable', () => {
      const now = isDisabled(state.items.get(item.id));
      changeItem(item.id, now ? 'Enable' : 'Disable', { priority: now ? 'default' : 'disabled' });
    }, 'lb-off-btn');
    const tag = toolBtn(icon('tag', 17), 'Tags', () => tagMenu(tag, item.id), 'lb-tag-btn');
    hoverMenu(tag, () => tagMenu(tag, item.id));
    inner.append(off, tag);
  });
  hooks.itemRender.push((node, it) => {
    const disabled = isDisabled(it);
    node.classList.toggle('lb-disabled', disabled);
    const btn = node.querySelector('.lb-off-btn');
    if (btn) {
      btn.classList.toggle('has', disabled);
      btn.title = disabled ? 'Disabled: assistants skip it. Click to enable' : 'Disable: stays on the board, but assistants skip it';
    }
    const tb = node.querySelector('.lb-tag-btn');
    if (tb) tb.classList.toggle('has', tagsOf(it).length + zoneTagsOf(it).length > 0);

    renderChips(node, it);
    if (lbMenu && lbMenu.itemId === it.id) lbSoftRefresh();
  });
  hooks.boardShown.push(() => {
    if (lbMenu && lbMenu.itemId != null && !state.items.has(lbMenu.itemId)) lbClose();
    refreshAllChips();
    lbSoftRefresh();
  });
}
