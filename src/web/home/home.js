import { openBoard, showBoard, stayHere } from '../board/open.js';
import { followLibrary } from '../board/sync.js';
import { boardInAddress, onAddress, sayInAddress } from '../core/address.js';
import { api, boardUrl, fileOf } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { state } from '../core/state.js';
import { plural, timeAgo } from '../lib/format.js';
import { $, button, el, toast } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { modal } from '../ui/modal.js';
import { DAYS_KEPT } from '../ui/trash.js';

const REFRESH = 1500;   // ms between two looks at the boards, while they're being changed

let shown = '';   // the boards, as they're on the page

async function showHome() {
  stayHere();
  state.board = null;
  sayInAddress(null);
  $('#board').hidden = true;
  $('#home').hidden = false;
  document.title = 'Filmothy';
  followLibrary();
  await refresh().catch((err) => toast(err.message));
}

async function refresh() {
  const { boards, trashed } = await api('GET', '/api/state');
  const now = JSON.stringify([boards, trashed]);
  if (now === shown) return;
  shown = now;
  renderCards(boards, trashed);
}

let due = 0;
function refreshSoon() {
  due ||= setTimeout(() => {
    due = 0;
    if (!state.board) refresh().catch((err) => console.debug('The boards:', err));
  }, REFRESH);
}

// To a board, or home if it can't be shown.
export async function goTo(id) {
  if (!id) return showHome();
  try { await openBoard(id); } catch (err) {
    if (!err.status) throw err;
    toast(err.message);
    await showHome();
  }
}

function renderCards(boards, trashed) {
  const any = boards.length > 0;
  $('#boards-section').hidden = !any;
  $('#home-empty').hidden = any;
  $('.home-actions').style.visibility = any || trashed ? '' : 'hidden';
  $('#cards').replaceChildren(...boards.map(card));
}

function card(b) {
  const c = el('article', 'card', { onclick: () => goTo(b.id) });
  const thumb = el('div', 'thumb n' + Math.min(b.previews.length, 4)), acts = el('div', 'card-acts'), info = el('div', 'card-info');
  for (const file of b.previews) {
    thumb.append(el('img', '', { loading: 'lazy', alt: '', src: fileOf(b.id, file) + '?w=480' }));
  }
  if (!b.previews.length) thumb.append(el('span', 'thumb-empty', 'Empty'));
  const act = (name, title, fn, cls = '') => el('button', 'card-act ' + cls, {
    type: 'button', innerHTML: icon(name, 15), title, onclick: (e) => { e.stopPropagation(); fn(); },
  });
  acts.append(act('pencil', 'Rename', () => renameBoard(b)), act('trash', 'Delete board', () => deleteBoard(b), 'del'));
  const about = plural(b.count, 'item') + (b.opened ? ` · ${timeAgo(b.opened)}` : '');
  info.append(el('div', 'card-name', b.name), el('div', 'card-meta', about));
  c.append(thumb, acts, info);
  return c;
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
  submit: async (name) => showBoard(await api('POST', '/api/boards', { name })),
});

const renameBoard = ({ id, name }) => askName({
  title: 'Rename board', value: name, action: 'Rename',
  submit: async (to) => {
    if (to !== name) await api('PATCH', boardUrl(id), { name: to });
    showHome();
  },
});

function deleteBoard({ id, name, count }) {
  const about = `The board and its ${plural(count, 'item')} go to the trash. You can restore it from there for ${DAYS_KEPT} days, `
    + 'then it’s erased.';
  modal((box, close) => {
    const foot = el('div', 'modal-foot'), go = button('Delete board', 'danger-solid', async () => {
      try {
        await api('DELETE', boardUrl(id));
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
  $('#back-btn').onclick = () => { state.editing?.blur(); showHome(); };
  onAddress(() => { if (boardInAddress() !== (state.board?.id ?? null)) goTo(boardInAddress()).catch((err) => toast(err.message)); });
  hooks.boardGone.push((name) => { toast(`“${name}” was deleted`); showHome(); });
  hooks.boardsChanged.push(refreshSoon);
}
