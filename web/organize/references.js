// "Reference" in the dock: the same item on another page too (not a copy), with its own place and size there.

import { updateEmpty, upsert } from '../board/draw.js';
import { removeItem, restoreItem } from '../board/edit.js';
import { itemsByPage, wholeBoard } from '../board/pages.js';
import { select } from '../board/select.js';
import { api, filesUrl, imageUrl, itemUrl } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { viewCenter } from '../core/screen.js';
import { state } from '../core/state.js';
import { undoLog } from '../core/undo.js';
import { plural } from '../lib/format.js';
import { $, button, el, toast } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { modal } from '../ui/modal.js';
import { markCell, pickCell, picker } from '../ui/picker.js';
import { boardPages } from './pages.js';

const GAP = 40;   // board units

let lastTab = null;   // the page looked at last

async function choose() {
  let b;
  try { b = await wholeBoard(); } catch (err) { return toast(err.message); }
  const here = state.currentPage, at = viewCenter();
  const pages = itemsByPage(b, () => true).filter((p) => p.id !== here);
  const tab = pages.some((p) => p.id === lastTab) ? lastTab : pages[0]?.id;
  const chosen = new Map();   // file -> item: something on several pages is one thing

  modal((box, close) => {
    const ok = button('', 'dark', () => { close(); showHere([...chosen.values()], here, at); });
    const { foot, mark } = picker(box, {
      title: 'Add from another page', pages, tab, onTab: (t) => { lastTab = t; },
      empty: 'There’s nothing on the other pages yet.',
      cell: (it) => cell(it, here, () => { if (!chosen.delete(it.file)) chosen.set(it.file, it); mark(); }),
      mark: (cells) => {
        const order = [...chosen.keys()];
        for (const c of cells) markCell(c.cell, order.indexOf(c.it.file) + 1 || '');
        ok.textContent = order.length ? 'Add ' + plural(order.length, 'item') : 'Add';
        ok.disabled = !order.length;
      },
    });
    const about = el('span', 'ref-info', 'Shown here too, not copied. Changes to it show on every page.');
    foot.append(about, el('span', 'grow'), button('Cancel', 'ghost', close), ok);
  }, 'ref-modal');
}

function cell(it, here, pick) {
  const still = it.kind === 'image' ? imageUrl(it, 480) : it.poster ? filesUrl(it.poster, 480) : '';
  const c = pickCell(it, still, it.kind === 'text' ? 1.2 : it.iw && it.ih ? it.iw / it.ih : 1);
  if ((it.also_on || []).some((p) => p.page === here)) {
    c.disabled = true;
    c.append(el('span', 'ref-pick-here', 'On this page'));
  } else {
    c.append(el('span', 'ref-pick-check'));
    c.onclick = pick;
  }
  return c;
}

// In rows around `at`, at the size they have on their own page. -> [{ it, x, y }]
function laidOut(list, at) {
  const perRow = Math.min(4, Math.ceil(Math.sqrt(list.length))), rows = [], out = [];
  for (let i = 0; i < list.length; i += perRow) rows.push(list.slice(i, i + perRow));
  const tall = rows.map((row) => Math.max(...row.map((it) => (it.iw && it.ih ? it.w * it.ih / it.iw : 120))));
  let y = at.y - tall.reduce((sum, h) => sum + h + GAP, -GAP) / 2;
  rows.forEach((row, n) => {
    let x = at.x - row.reduce((sum, it) => sum + it.w + GAP, -GAP) / 2;
    for (const it of row) {
      out.push({ it, x: Math.round(x), y: Math.round(y) });
      x += it.w + GAP;
    }
    y += tall[n] + GAP;
  });
  return out;
}

async function showHere(list, page, at) {
  const added = [];
  try {
    for (const { it, x, y } of laidOut(list, at)) {
      added.push(await api('POST', itemUrl(it.id) + '/show', { page, x, y }));
      upsert(added.at(-1));
    }
  } catch (err) { toast(err.message); }
  if (!added.length) return;
  updateEmpty();
  if (added.length === 1) select(added[0].id);
  let gone = [];
  undoLog.record({
    label: 'Add reference',
    undo: async () => { gone = []; for (const it of added) gone.push(await removeItem(it.id)); },
    redo: async () => { for (const g of gone) await restoreItem(g); },
  });
}

export function install() {
  $('#add-ref').insertAdjacentHTML('afterbegin', icon('pages', 18));
  $('#add-ref').onclick = choose;
  const show = () => { $('#add-ref').hidden = boardPages().length < 2; };
  hooks.boardShown.push(show);
  hooks.pageShown.push(show);
}
