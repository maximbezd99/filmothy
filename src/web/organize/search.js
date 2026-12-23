// Search: finding images, videos and texts by what they show or say, in words.

import { api, onBoard } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { state } from '../core/state.js';
import { $, el, isTyping } from '../ui/dom.js';
import { modalOpen } from '../ui/modal.js';
import { signInModal } from '../ui/sign-in.js';
import * as indexing from './indexing.js';
import { found, pickNext, showOnBoard, showResults } from './search-results.js';

const EXAMPLES = 'Find images, videos and texts by what they show or say: “a rider falling in the snow”, “red and gold”, “the ballroom”.';

export const box = $('#search');
export const input = $('#search-input');
const note = $('#search-note');

let asked = '';      // the words the results are for
let searches = 0;    // answers to any but the last are dropped
let timer = 0;

const typed = () => input.value.trim();

function open() {
  if (!state.board) return;
  box.hidden = false;
  $('#search-btn').classList.add('on');
  input.focus();
  input.select();
  if (!typed()) askProgress();
}

function close() {
  box.hidden = true;
  $('#search-btn').classList.remove('on');
  if (document.activeElement === input) input.blur();
}

function say(text) {
  note.hidden = false;
  note.textContent = text;
}

// How much of the board can be searched, and what's in the way (no key…).
function showProgress(d) {
  if (d.problem) {
    const some = d.searchable ? `Only ${d.searchable} of ${d.items} items can be found` : 'Nothing can be found yet';
    note.hidden = false;
    note.replaceChildren(el('span', '', `${some}: ${d.problem}.`));
    if (/key/i.test(d.problem)) {
      const signIn = () => { close(); signInModal(open); };
      note.append(' ', el('button', 'link-btn', { textContent: 'Sign in', type: 'button', onclick: signIn }));
    }
  } else if (d.searchable < d.items && d.to_go) {
    say(`Getting the board ready to search: ${d.searchable} of ${d.items} items so far.`);
  } else if (!asked) say(EXAMPLES);
  else note.hidden = true;
}

async function askProgress() {
  const waiting = () => state.board && !box.hidden && !typed();
  try {
    const d = await api('GET', onBoard('/search'));
    if (!typed()) showProgress(d);
    if (d.to_go && !box.hidden) setTimeout(() => { if (waiting()) askProgress(); }, 3000);
  } catch (err) { say(err.message); }
}

async function run(q) {
  const n = ++searches;
  box.classList.add('busy');
  try {
    const d = await api('GET', onBoard('/search?' + new URLSearchParams({ q, limit: 30 })));
    if (n !== searches) return;
    asked = q;
    showProgress(d);
    showResults(d.pictures, d.texts);
    if (!found.results.length && !d.problem) {
      say(d.searchable ? 'Nothing found.' : 'Nothing can be found yet: the board is still getting ready to search.');
    }
  } catch (err) {
    if (n === searches) say(err.message);
  } finally {
    if (n === searches) box.classList.remove('busy');
  }
}

async function onEnter() {
  const q = typed();
  if (!q || q === asked) { if (found.results.length) showOnBoard(found.at); return; }
  clearTimeout(timer);
  await run(q);
  if (found.results.length) showOnBoard(0);
}

function onKey(e) {
  const act = {
    Escape: close, ArrowDown: () => pickNext(1), ArrowUp: () => pickNext(-1), Enter: onEnter,
  }[e.key];
  if (!act) return;
  e.preventDefault();
  act();
}

function onInput() {
  clearTimeout(timer);
  const q = typed();
  if (q) { timer = setTimeout(() => run(q), 300); return; }
  asked = '';
  showResults();
  askProgress();
}

// This search instead of the browser's, also while writing on the board; `/` when not typing.
function openByKey(e) {
  if (!state.board || $('#board').hidden || modalOpen()) return;
  const key = e.key.toLowerCase(), mod = (e.metaKey || e.ctrlKey) && !e.altKey && !e.shiftKey;
  if (!(mod && (key === 'f' || key === 'k')) && !(e.key === '/' && !isTyping(e) && !state.editing)) return;
  e.preventDefault();
  e.stopPropagation();
  open();
}

export function install() {
  $('#search-btn').onclick = () => (box.hidden ? open() : close());
  $('#search-close').onclick = close;
  document.addEventListener('keydown', openByKey, true);
  input.addEventListener('input', onInput);
  input.addEventListener('keydown', onKey);
  indexing.install((d) => { if (!box.hidden && !typed()) showProgress(d); });
  hooks.screen.push((s) => { if (!box.hidden && typed()) s.search = typed(); });
  hooks.boardOpened.push(() => {
    close();
    input.value = '';
    asked = '';
    showResults();
  });
}
