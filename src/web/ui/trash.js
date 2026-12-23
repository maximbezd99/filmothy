// The window that shows what's in a trash: the board's (its items), or the library's (whole boards).

import { hooks } from '../core/hooks.js';
import { state } from '../core/state.js';
import { fmtDate, plural, timeAgo, timeLeft } from '../lib/format.js';
import { button, el, toast } from './dom.js';
import { icon } from './icons.js';
import { modal } from './modal.js';

export const DAYS_KEPT = 7;   // as src/server/board/trash.rs has it

// `load()` -> [{ at, until, ... }], the last deleted first. `show(entry)` -> { picture, icon, title, about }: `picture`
// is an address, `icon` is shown without one. `restore(entry)` puts it back, `erase()` erases them all.
// `noun`: what one is called. `none`: what's said when there are none.
export function openTrash({ noun, none, load, show, restore, erase }) {
  modal((box, close) => {
    const list = el('div', 'trash-list'), { head, count } = header(noun, erase, close);
    list.append(el('div', 'trash-none', 'Loading…'));
    box.append(head, list);
    const rows = (entries) => entries.map((e) => row(e, show(e), restore));
    keepLoaded(box, close, load, (entries) => {
      const { scrollTop } = list;
      count(entries.length);
      list.replaceChildren(...(entries.length ? rows(entries) : [el('div', 'trash-none', none)]));
      list.scrollTop = scrollTop;
    }, (err) => list.replaceChildren(el('div', 'trash-none', 'Couldn’t load the trash: ' + err.message)));
  }, 'trash-modal');
}

// -> { head, count }: `count(n)` says how many there are now.
function header(noun, erase, close) {
  const head = el('div', 'trash-head'), top = el('div', 'trash-top'), note = el('div', 'trash-note');
  let n = 0, asking = false;
  const ask = (yes) => { asking = yes; render(); };
  const empty = button('Empty trash', 'ghost sm', () => ask(true));
  const go = button('Erase', 'danger-solid sm', async () => {
    go.disabled = true;
    try { await erase(); } catch (err) { toast(err.message); }
    go.disabled = false;
    ask(false);
  });
  const no = button('Cancel', 'ghost sm', () => ask(false));
  const render = () => {
    asking &&= n > 0;
    empty.hidden = asking || !n;
    if (asking) note.replaceChildren(el('span', '', `Erase ${plural(n, noun)} for good? This can’t be undone.`), no, go);
    else note.replaceChildren(el('span', '', `Erased ${DAYS_KEPT} days after it’s deleted.`));
  };
  render();
  top.append(
    el('h2', 'modal-title', 'Trash'), empty,
    el('button', 'icon-btn', { type: 'button', title: 'Close', innerHTML: icon('x', 18), onclick: close }),
  );
  head.append(top, note);
  return { head, count: (now) => { n = now; render(); } };
}

// Load it now, and again whenever something changed while it's open. It closes when another board is
// opened, or this one closed: it's not that one's trash.
function keepLoaded(box, close, load, show, failed) {
  const path = state.board?.path ?? null;
  let shown = null, rev = null;
  const reload = async () => {
    try {
      const entries = await load(), now = JSON.stringify(entries);
      if (!box.isConnected || now === shown) return;
      shown = now;
      show(entries);
    } catch (err) { if (box.isConnected && !shown) failed(err); }
  };
  const synced = (r) => {
    if (box.isConnected && path !== r.path) close();
    if (!box.isConnected) {
      hooks.synced = hooks.synced.filter((f) => f !== synced);
      return;
    }
    if (rev !== r.rev) reload();
    rev = r.rev;
  };
  hooks.synced.push(synced);
  reload();
}

function row(entry, { picture, icon: name, title, about }, restore) {
  const r = el('div', 'trash-row'), thumb = el('div', 'trash-thumb'), body = el('div', 'trash-body');
  if (picture) thumb.append(el('img', '', { alt: '', loading: 'lazy', src: picture }));
  else thumb.innerHTML = icon(name, 22);
  const when = [about, 'Deleted ' + timeAgo(entry.at), timeLeft(entry.until)].filter(Boolean).join(' · ');
  body.append(
    el('div', 'trash-title', { textContent: title, title }),
    el('div', 'trash-meta', { textContent: when, title: `Erased on ${fmtDate(entry.until)}` }),
  );
  const back = button('Restore', 'ghost sm', async () => {
    back.disabled = true;
    try { await restore(entry); } catch (err) { toast(err.message); }
    back.disabled = false;
  });
  r.append(thumb, body, back);
  return r;
}
