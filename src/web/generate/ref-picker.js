import { itemsByPage, wholeBoard } from '../board/pages.js';
import { imageUrl } from '../core/api.js';
import { state } from '../core/state.js';
import { plural } from '../lib/format.js';
import { button, el, toast } from '../ui/dom.js';
import { modal } from '../ui/modal.js';
import { markCell, pickCell, picker } from '../ui/picker.js';
import { promptBox } from './controls.js';
import { ROLES, ROLE_HINTS, addRefs, refFromItem, sameImage, setRefs, withRole } from './refs.js';

const EMPTY = 'There are no images on this board yet. Add some to the board first, then use them here.';

export async function pickFromBoard(role = 'ref') {
  let b;
  try { b = await wholeBoard(); } catch (err) { return toast(err.message); }
  const pages = itemsByPage(b, (it) => it.kind === 'image');
  const tab = pages.some((p) => p.id === state.currentPage) ? state.currentPage : pages[0]?.id;
  const byId = new Map(b.items.map((i) => [i.id, i]));
  modal((box, close) => {
    const done = () => { close(); promptBox.focus(); };
    if (role === 'ref') pickRefs(box, { pages, tab, empty: EMPTY }, byId, close, done);
    else pickFrame(box, { pages, tab, empty: EMPTY }, role, close, done);
  }, 'ref-modal');
}

function cell(it, onclick) {
  const c = pickCell(it, imageUrl(it, 480), it.iw && it.ih ? it.iw / it.ih : 1);
  c.append(el('span', 'ref-pick-check'));
  c.onclick = onclick;
  return c;
}

function pickFrame(box, options, role, close, done) {
  const its = withRole(role).map((r) => r.item);
  const { tabs, foot } = picker(box, {
    ...options, title: `${ROLES[role]} frame`,
    cell: (it) => cell(it, () => { addRefs([refFromItem(it)], role); done(); }),
    mark: (cells) => { for (const c of cells) markCell(c.cell, sameImage(c.it).some((id) => its.includes(id)) ? '✓' : ''); },
  });
  tabs.hidden = options.pages.length < 2;
  foot.append(el('span', 'ref-info', `${ROLE_HINTS[role]}. Click one to use it.`), el('span', 'grow'), button('Cancel', 'ghost', close));
}

function pickRefs(box, options, byId, close, done) {
  const chosen = withRole('ref').map((r) => r.item).filter((id) => byId.has(id)), hadSome = chosen.length > 0;
  const indexOf = (it) => chosen.findIndex((id) => sameImage(it).includes(id));
  const info = el('span', 'ref-info');
  const ok = button('', 'dark', () => { setRefs(chosen.map((id) => refFromItem(byId.get(id)))); done(); });
  const toggle = (it) => {
    const i = indexOf(it);
    if (i >= 0) chosen.splice(i, 1); else chosen.push(it.id);
    mark();
  };
  const { tabs, foot, mark } = picker(box, {
    ...options, title: 'Reference images',
    cell: (it) => cell(it, () => toggle(it)),
    mark: (cells) => {
      for (const c of cells) markCell(c.cell, indexOf(c.it) + 1 || '');
      const n = chosen.length;
      ok.textContent = n ? `Use ${plural(n, 'image')}` : hadSome ? 'Use none' : 'Choose images';
      ok.disabled = !n && !hadSome;
      info.textContent = n ? 'In the description, call them @Image1, @Image2…' : 'Click images to choose them.';
    },
  });
  tabs.hidden = options.pages.length < 2;
  foot.append(info, el('span', 'grow'), button('Cancel', 'ghost', close), ok);
}
