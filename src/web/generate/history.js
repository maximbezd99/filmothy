import { focusItem } from '../board/select.js';
import { api, atWidth, onBoard } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { state } from '../core/state.js';
import { fmtDate, fmtDuration, fmtUsd, plural, sentence, timeAgo } from '../lib/format.js';
import { $, button, el } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { modal } from '../ui/modal.js';
import { openDetails } from './details.js';
import { modelOf } from './models.js';
import { openGen } from './panel.js';
import { recordRole, remake } from './remake.js';

const INTRO = 'Images and videos you generate on this board are listed here, with their prompt, model and cost.';

function openList() {
  modal((box, close) => {
    const head = el('div', 'gens-head'), titles = el('div', 'gens-titles'), summary = el('div', 'gens-summary');
    const list = el('div', 'gens-list');
    titles.append(el('h2', 'modal-title', 'Generated'), summary);
    head.append(titles, el('button', 'icon-btn gens-close', { type: 'button', title: 'Close', innerHTML: icon('x', 18), onclick: close }));
    list.append(el('div', 'gens-loading', 'Loading…'));
    box.append(head, list);
    keepLoaded(box, (d) => {
      renderSummary(summary, d);
      renderList(list, d.generations, close);
    }, (err) => list.replaceChildren(el('div', 'gens-loading', 'Couldn’t load the list: ' + err.message)));
  }, 'gens-modal');
}

// Load it now, and again whenever the board changes while it's open. `failed(err)`: not even once.
function keepLoaded(box, show, failed) {
  let shown = null;
  const load = async () => {
    try {
      const d = await api('GET', onBoard('/generations'));
      const key = JSON.stringify(d.generations.map((g) => [g.id, g.on_board, g.status, g.poster_url]));
      if (!box.isConnected || key === shown) return;
      shown = key;
      show(d);
    } catch (err) { if (box.isConnected && !shown) failed(err); }
  };
  const refresh = () => {
    if (box.isConnected) return load();
    setTimeout(() => { const i = hooks.boardShown.indexOf(refresh); if (i >= 0) hooks.boardShown.splice(i, 1); });
  };
  hooks.boardShown.push(refresh);
  load();
}

function renderList(list, generations, close) {
  const { scrollTop } = list;
  list.classList.toggle('empty', !generations.length);
  if (generations.length) list.replaceChildren(...generations.map((g) => row(g, close)));
  else {
    const empty = el('div', 'gens-empty');
    empty.append(
      el('div', 'gens-empty-ic', { innerHTML: icon('sparkle', 26) }), el('h3', '', 'Nothing generated yet'), el('p', '', INTRO),
      button('Generate something', 'dark', () => { close(); openGen(); }),
    );
    list.replaceChildren(empty);
  }
  list.scrollTop = scrollTop;
}

function renderSummary(summary, d) {
  summary.replaceChildren();
  if (!d.generations.length) return;
  const made = d.generations.filter((g) => g.status === 'ok');
  const videos = made.filter((g) => g.media === 'video').length, images = made.length - videos;
  const stat = (value, label) => {
    const s = el('div', 'gens-stat');
    s.append(el('strong', '', value), el('span', '', label));
    summary.append(s);
  };
  stat(fmtUsd(d.total_cost || 0), 'spent');
  if (images || !videos) stat(String(images), images === 1 ? 'image' : 'images');
  if (videos) stat(String(videos), videos === 1 ? 'video' : 'videos');
  if (d.running) stat(String(d.running), 'being made');
  if (d.failed) stat(String(d.failed), 'failed');
}

const isFailed = (g) => String(g.status).toLowerCase() === 'failed';

function row(g, close) {
  const failed = isFailed(g), live = !failed && g.on_board && g.item && state.items.has(g.item);
  const r = el('div', 'gen-row-item' + (live ? ' live' : '') + (failed ? ' failed' : ''));
  const body = el('div', 'gen-body'), actions = el('div', 'gen-actions');
  body.append(el('div', 'gen-prompt-text', { textContent: g.prompt, title: g.prompt }), facts(g));
  if (failed && g.error) body.append(el('div', 'gen-error', sentence(g.error)));
  const again = button(failed ? 'Try again' : 'Use prompt', 'ghost sm gd-regen', async (e) => {
    e.stopPropagation();
    const job = await remake(g);
    close();
    openGen(job);
  });
  again.title = 'Open the prompt panel with this prompt and model';
  actions.append(again);
  r.append(thumb(g), body, actions);
  if (!live) return r;
  actions.append(el('button', 'icon-btn sm', {
    type: 'button', title: 'Details', innerHTML: icon('genDetails', 17), onclick: (e) => { e.stopPropagation(); openDetails(g.item, g); },
  }));
  const go = () => { close(); focusItem(g.item); };
  Object.assign(r, { tabIndex: 0, title: 'Show on the board', onclick: go });
  r.onkeydown = (e) => { if (e.key === 'Enter' && e.target === r) { e.preventDefault(); go(); } };
  return r;
}

function thumb(g) {
  const t = el('div', 'gen-thumb'), failed = isFailed(g), video = g.media === 'video';
  if (g.status !== 'running' && g.url && video && !g.poster_url) {
    t.append(el('video', '', { muted: true, preload: 'metadata', src: g.url + '#t=0.1' }));
  } else if (g.status !== 'running' && g.url && !failed) {
    t.append(el('img', '', { alt: '', loading: 'lazy', src: atWidth(video ? g.poster_url : g.url, 480) }));
  } else {
    t.classList.add('placeholder');
    if (g.status === 'running') t.append(el('span', 'spin'), el('span', '', 'Being made'));
    else {
      t.innerHTML = icon(failed ? 'x' : video ? 'video' : 'image', 18);
      t.append(el('span', '', failed ? 'Failed' : 'Removed from board'));
    }
  }
  return t;
}

function facts(g) {
  const [name, , full] = modelOf(g), first = g.references?.[0], line = el('div', 'gen-meta');
  const all = [
    [name, (full ? full + '\n' : '') + g.model],
    [g.media === 'video' && `${g.seconds ? g.seconds + ' s ' : ''}video${g.resolution ? ', ' + g.resolution : ''}`],
    [g.aspect_ratio],
    [first && plural(g.references.length, recordRole(g, first, 0) === 'ref' ? 'reference' : 'frame')],
    [g.cost != null && fmtUsd(g.cost)],
    [g.duration_ms && fmtDuration(g.duration_ms)],
    [timeAgo(g.started), fmtDate(g.started)],
  ].filter(([text]) => text);
  all.forEach(([textContent, title = ''], i) => {
    if (i) line.append(el('i', 'dot'));
    line.append(el('span', '', { textContent, title }));
  });
  return line;
}

export function install() {
  $('#gens-btn').onclick = openList;
}
