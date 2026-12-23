import { showBoard } from '../board/open.js';
import { api } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { state } from '../core/state.js';
import { plural, timeAgo } from '../lib/format.js';
import { $, button, el, toast } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { modal } from '../ui/modal.js';
import { DAYS_KEPT } from '../ui/trash.js';

const boardUrl = (name) => '/api/boards/' + encodeURIComponent(name);

export async function showHome() {
  state.board = null;
  $('#board').hidden = true;
  $('#home').hidden = false;
  document.title = 'Filmothy';
  try {
    const st = await api('GET', '/api/state');
    state.home = st.home || '';
    renderCards(st.boards, st.trashed);
  } catch (err) { toast(err.message); }
}

function renderCards(boards, trashed) {
  const any = boards.length > 0;
  $('#boards-section').hidden = !any;
  $('#home-empty').hidden = any;
  $('.home-actions').style.visibility = any || trashed ? '' : 'hidden';
  $('#cards').replaceChildren(...boards.map(card));
}

function card(b) {
  const c = el('article', 'card', { onclick: () => openBoard(b.name) });
  const thumb = el('div', 'thumb n' + Math.min(b.previews.length, 4)), acts = el('div', 'card-acts'), info = el('div', 'card-info');
  for (const file of b.previews) {
    const src = '/preview?' + new URLSearchParams({ board: b.name, file, w: 480 });
    thumb.append(el('img', '', { loading: 'lazy', alt: '', src }));
  }
  if (!b.previews.length) thumb.append(el('span', 'thumb-empty', 'Empty'));
  const act = (name, title, fn, cls = '') => el('button', 'card-act ' + cls, {
    type: 'button', innerHTML: icon(name, 15), title, onclick: (e) => { e.stopPropagation(); fn(); },
  });
  acts.append(act('pencil', 'Rename', () => renameBoard(b.name)), act('trash', 'Delete board', () => deleteBoard(b), 'del'));
  const about = plural(b.count, 'item') + (b.opened ? ` · ${timeAgo(b.opened)}` : '');
  info.append(el('div', 'card-name', b.name), el('div', 'card-meta', about));
  c.append(thumb, acts, info);
  return c;
}

async function openBoard(name) {
  try { showBoard(await api('POST', '/api/open', { name })); } catch (err) { toast(err.message); }
}

// Ask for a board's name; `submit(name)` throws if it can't be that.
function askName({ title, value = '', action, submit }) {
  modal((box, close) => {
    const form = el('form'), foot = el('div', 'modal-foot');
    const input = el('input', 'field', { placeholder: 'Name your board', value, maxLength: 80 });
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
    box.append(el('h2', 'modal-title', title), form);
    setTimeout(() => { input.focus(); input.select(); }, 30);
  });
}

const newBoard = () => askName({
  title: 'New board', action: 'Create board',
  submit: async (name) => showBoard(await api('POST', '/api/create', { name })),
});

const renameBoard = (name) => askName({
  title: 'Rename board', value: name, action: 'Rename',
  submit: async (to) => {
    if (to !== name) await api('PATCH', boardUrl(name), { name: to });
    showHome();
  },
});

function deleteBoard({ name, count }) {
  const about = `The board and its ${plural(count, 'item')} go to the trash. You can restore it from there for ${DAYS_KEPT} days, `
    + 'then it’s erased.';
  modal((box, close) => {
    const foot = el('div', 'modal-foot'), go = button('Delete board', 'danger-solid', async () => {
      try {
        await api('DELETE', boardUrl(name));
        close();
        showHome();
      } catch (err) { toast(err.message); }
    });
    foot.append(el('span', 'grow'), button('Cancel', 'ghost', close), go);
    box.append(el('h2', 'modal-title', `Delete “${name}”?`), el('p', 'modal-sub', about), foot);
  });
}

export function install() {
  $('#new-board-btn').onclick = newBoard;
  $('#first-board-btn').onclick = newBoard;
  $('#back-btn').onclick = async () => {
    if (state.editing) state.editing.blur();
    await api('POST', '/api/close').catch(() => {});   // shown home either way
    showHome();
  };
  hooks.boardClosed.push(showHome);
}
