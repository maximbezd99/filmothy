// The home page: the boards, and making, renaming and deleting them.

import { showBoard } from '../board/open.js';
import { api } from '../core/api.js';
import { state } from '../core/state.js';
import { timeAgo } from '../lib/format.js';
import { $, button, el, toast } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { modal } from '../ui/modal.js';

export function pretty(p) {
  if (state.home && (p === state.home || p.startsWith(state.home + '/') || p.startsWith(state.home + '\\'))) {
    return '~' + p.slice(state.home.length);
  }
  return p;
}

// ---------- home ----------

export async function showHome() {
  state.board = null;
  $('#board').hidden = true;
  $('#home').hidden = false;
  document.title = 'Moodboard';
  try {
    const st = await api('GET', '/api/state');
    state.home = st.home || '';
    renderCards(st.boards);
  } catch (err) { toast(err.message); }
}

function renderCards(boards) {
  const wrap = $('#cards');
  wrap.replaceChildren();
  const any = boards.length > 0;
  $('#boards-section').hidden = !any;
  $('#home-empty').hidden = any;
  $('.home-actions').style.visibility = any ? '' : 'hidden';

  for (const r of boards) {
    const card = el('article', 'card');

    const thumb = el('div', 'thumb n' + Math.min(r.previews.length, 4));
    for (const f of r.previews) thumb.append(el('img', '', { loading: 'lazy', alt: '', src: `/preview?board=${encodeURIComponent(r.name)}&file=${encodeURIComponent(f)}&w=480` }));
    if (!r.previews.length) thumb.append(el('span', 'thumb-empty', 'Empty'));

    const acts = el('div', 'card-acts');
    const act = (ic, title, fn, cls = '') => acts.append(el('button', 'card-act ' + cls, { type: 'button', innerHTML: icon(ic, 15), title, onclick: (e) => { e.stopPropagation(); fn(); } }));
    act('pencil', 'Rename', () => renameBoardModal(r.name));
    act('trash', 'Delete board', () => deleteBoardModal(r), 'del');

    const info = el('div', 'card-info');
    info.append(
      el('div', 'card-name', r.name),
      el('div', 'card-meta', `${r.count} ${r.count === 1 ? 'item' : 'items'}` + (r.opened ? ` · ${timeAgo(r.opened)}` : '')),
    );
    card.append(thumb, acts, info);
    card.onclick = () => openBoard(r.name);
    wrap.append(card);
  }
}

async function openBoard(name) {
  try {
    showBoard(await api('POST', '/api/open', { name }));
  } catch (err) { toast(err.message); }
}

// A small form with one name field.
function nameModal({ title, sub, value = '', action, submit }) {
  modal((box, close) => {
    const form = el('form');
    const input = el('input', 'field', { placeholder: 'Name your board', value, maxLength: 80 });
    const foot = el('div', 'modal-foot');
    foot.append(el('span', 'grow'), button('Cancel', 'ghost', close), button(action, 'dark', null, 'submit'));
    form.append(input, foot);
    form.onsubmit = async (e) => {
      e.preventDefault();
      const name = input.value.trim();
      if (!name) return input.focus();
      try {
        await submit(name);
        close();
      } catch (err) { toast(err.message); }
    };
    box.append(el('h2', 'modal-title', title));
    if (sub) box.append(el('p', 'modal-sub', sub));
    box.append(form);
    setTimeout(() => { input.focus(); input.select(); }, 30);
  });
}

function newBoardModal() {
  nameModal({
    title: 'New board',
    action: 'Create board',
    submit: async (name) => showBoard(await api('POST', '/api/create', { name })),
  });
}

function renameBoardModal(name, after = showHome) {
  nameModal({
    title: 'Rename board',
    value: name,
    action: 'Rename',
    submit: async (to) => {
      if (to !== name) await api('PATCH', '/api/boards/' + encodeURIComponent(name), { name: to });
      after(to);
    },
  });
}

function deleteBoardModal(r) {
  modal((box, close) => {
    const foot = el('div', 'modal-foot');
    foot.append(el('span', 'grow'), button('Cancel', 'ghost', close), button('Delete board', 'danger-solid', async () => {
      try {
        await api('DELETE', '/api/boards/' + encodeURIComponent(r.name));
        close();
        showHome();
      } catch (err) { toast(err.message); }
    }));
    box.append(
      el('h2', 'modal-title', `Delete “${r.name}”?`),
      el('p', 'modal-sub', `The board and its ${r.count} ${r.count === 1 ? 'item' : 'items'} are moved to the library’s .trash folder, so the files can still be recovered from there.`),
      foot,
    );
  });
}

// The home page's buttons, and Back on the board.
export function install() {
  $('#new-board-btn').onclick = () => newBoardModal();
  $('#first-board-btn').onclick = () => newBoardModal();
  $('#back-btn').onclick = async () => {
    if (state.editing) state.editing.blur();
    await api('POST', '/api/close').catch(() => {});
    showHome();
  };
}
