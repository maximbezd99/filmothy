// Generated images and videos: the list of every generation on the board
// (#gens-btn), and a details dialog for one of them (from its toolbar).

import { besideItem } from '../board/draw.js';
import { toolBtn } from '../board/select.js';
import { focusItem } from '../board/view.js';
import { api, imageUrl } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { state } from '../core/state.js';
import { fmtDate, fmtDuration, fmtUsd, sentence, timeAgo } from '../lib/format.js';
import { nameParts, splitName } from '../lib/models.js';
import { $, button, copyButton, el, toast } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { modal } from '../ui/modal.js';
import { modelInfo, modelLabel, openGen } from './panel.js';
import { recordRole, refsSection, remake } from './refs.js';

const genFailed = (g) => String(g.status).toLowerCase() === 'failed';

// "Google: Nano Banana 2 (Gemini 3.1 Flash Image)" -> ["Nano Banana 2", "Google", full name]
export function genModel(g) {
  const m = g.model_name ? { name: g.model_name, id: g.model } : modelInfo(g.model);
  if (!m) return [modelLabel(g.model), (g.model || '').split('/')[0], ''];
  const [full, by] = splitName(m);
  return [nameParts(full)[0], by, full];
}

// ---------- the list ----------

function openGenerations() {
  modal((box, close) => {
    const head = el('div', 'gens-head'), titles = el('div', 'gens-titles'), summary = el('div', 'gens-summary');
    titles.append(el('h2', 'modal-title', 'Generated'), summary);
    head.append(titles, el('button', 'icon-btn gens-close', { type: 'button', title: 'Close', innerHTML: icon('x', 18), onclick: close }));

    const list = el('div', 'gens-list');
    list.append(el('div', 'gens-loading', 'Loading…'));
    box.append(head, list);

    // Load now, and again whenever the board changes while the list is open
    // (e.g. generations that were still running, or made by an AI assistant).
    let shownKey = null;
    const load = () => api('GET', '/api/generations').then((d) => {
      if (!box.isConnected) return;
      const key = JSON.stringify(d.generations.map((g) => [g.id, g.on_board, g.status, g.poster_url]));
      if (key === shownKey) return;
      shownKey = key;
      renderSummary(summary, d);
      const scroll = list.scrollTop;
      list.replaceChildren();
      list.classList.remove('empty');
      if (!d.generations.length) {
        list.classList.add('empty');
        const empty = el('div', 'gens-empty');
        empty.append(el('div', 'gens-empty-ic', { innerHTML: icon('sparkle', 26) }), el('h3', '', 'Nothing generated yet'),
          el('p', '', 'Images and videos you generate on this board are listed here, with their prompt, model and cost.'),
          button('Generate something', 'dark', () => { close(); openGen(); }));
        list.append(empty);
        return;
      }
      for (const g of d.generations) list.append(genRow(g, close));
      list.scrollTop = scroll;
    }).catch((err) => {
      if (!box.isConnected || shownKey) return;
      list.replaceChildren(el('div', 'gens-loading', 'Couldn’t load the list: ' + err.message));
    });
    load();
    // Reload whenever the board changes while the list is open.
    const refresh = () => {
      if (box.isConnected) return load();
      setTimeout(() => { const i = hooks.boardShown.indexOf(refresh); if (i >= 0) hooks.boardShown.splice(i, 1); });
    };
    hooks.boardShown.push(refresh);
  }, 'gens-modal');
}

function renderSummary(summary, d) {
  summary.replaceChildren();
  if (!d.generations.length) return;
  const made = d.generations.filter((g) => g.status === 'ok');
  const videos = made.filter((g) => g.media === 'video').length, ok = made.length - videos;
  const stat = (value, label) => {
    const s = el('div', 'gens-stat');
    s.append(el('strong', '', value), el('span', '', label));
    return s;
  };
  summary.append(
    stat(fmtUsd(d.total_cost || 0), 'spent'),
    ...(ok || !videos ? [stat(String(ok), ok === 1 ? 'image' : 'images')] : []),
    ...(videos ? [stat(String(videos), videos === 1 ? 'video' : 'videos')] : []),
  );
  if (d.running) summary.append(stat(String(d.running), 'being made'));
  if (d.failed) summary.append(stat(String(d.failed), 'failed'));
}

function genRow(g, close) {
  const failed = genFailed(g), running = g.status === 'running', video = g.media === 'video';
  const live = !failed && g.on_board && g.item && state.items.has(g.item);
  const row = el('div', 'gen-row-item' + (live ? ' live' : '') + (failed ? ' failed' : ''));

  const thumb = el('div', 'gen-thumb');
  if (running) {
    thumb.classList.add('placeholder');
    thumb.append(el('span', 'spin'), el('span', '', 'Being made'));
  } else if (g.url && video && !g.poster_url) {
    thumb.append(el('video', '', { muted: true, preload: 'metadata', src: g.url + '#t=0.1' }));
  } else if (g.url && !failed) {
    thumb.append(el('img', '', { alt: '', loading: 'lazy', src: video ? g.poster_url + '?w=480' : g.url + (g.url.includes('?') ? '&' : '?') + 'w=480' }));
  } else {
    thumb.classList.add('placeholder');
    thumb.innerHTML = icon(failed ? 'x' : video ? 'video' : 'image', 18);
    thumb.append(el('span', '', failed ? 'Failed' : 'Removed from board'));
  }

  const body = el('div', 'gen-body'), meta = el('div', 'gen-meta');
  const [name, , full] = genModel(g);
  const bits = [el('span', '', { textContent: name, title: (full ? full + '\n' : '') + g.model })];
  if (video) bits.push(el('span', '', `${g.seconds ? g.seconds + ' s ' : ''}video${g.resolution ? ', ' + g.resolution : ''}`));
  if (g.aspect_ratio) bits.push(el('span', '', g.aspect_ratio));
  if (g.references?.length) bits.push(el('span', '', `${g.references.length} ${recordRole(g, g.references[0], 0) === 'ref' ? 'reference' : 'frame'}${g.references.length === 1 ? '' : 's'}`));
  if (g.cost != null) bits.push(el('span', '', fmtUsd(g.cost)));
  if (g.duration_ms) bits.push(el('span', '', fmtDuration(g.duration_ms)));
  bits.push(el('span', '', { textContent: timeAgo(g.started), title: fmtDate(g.started) }));
  bits.forEach((b, i) => { if (i) meta.append(el('i', 'dot')); meta.append(b); });
  body.append(el('div', 'gen-prompt-text', { textContent: g.prompt, title: g.prompt }), meta);
  if (failed && g.error) body.append(el('div', 'gen-error', sentence(g.error)));

  const actions = el('div', 'gen-actions');
  const again = button(failed ? 'Try again' : 'Use prompt', 'ghost sm gd-regen', async (e) => {
    e.stopPropagation();
    const job = await remake(g);
    close();
    openGen(job);
  });
  again.title = 'Open the prompt panel with this prompt and model';
  actions.append(again);
  if (live) actions.append(el('button', 'icon-btn sm', { type: 'button', title: 'Details', innerHTML: icon('genDetails', 17), onclick: (e) => { e.stopPropagation(); openGenDetails(g.item, g); } }));

  row.append(thumb, body, actions);
  if (live) {
    row.tabIndex = 0;
    row.title = 'Show on the board';
    const go = () => { close(); focusItem(g.item); };
    row.onclick = go;
    row.onkeydown = (e) => { if (e.key === 'Enter' && e.target === row) { e.preventDefault(); go(); } };
  }
  return row;
}

// ---------- details for one image or video ----------

async function openGenDetails(id, fallback) {
  const it = state.items.get(id);
  let g = it?.generation || fallback;
  // The board leaves the full record out to stay small: fetch it now.
  if (!g && it?.generated) {
    try { g = (await api('GET', '/api/items/' + encodeURIComponent(id))).generation; } catch {}
  }
  if (!g) return toast('No generation details for this');
  const video = g.media === 'video';
  const url = video ? (it ? imageUrl(it) : fallback?.url) : it ? imageUrl(it, 960) : fallback?.url && fallback.url + (fallback.url.includes('?') ? '&' : '?') + 'w=960';

  modal((box, close) => {
    const layout = el('div', 'gd-layout');

    const pic = el('div', 'gd-image');
    if (url && video) pic.append(el('video', '', { controls: true, loop: true, playsInline: true, preload: 'metadata', src: url }));
    else if (url) pic.append(el('img', '', { alt: '', src: url }));

    const side = el('div', 'gd-side');
    const [name, by, full] = genModel(g);
    side.append(el('h2', 'modal-title', video ? 'Generated video' : 'Generated image'),
      el('p', 'modal-sub gd-sub', { textContent: `${name} · ${timeAgo(g.started)}`, title: fmtDate(g.started) }));

    // prompt
    const promptBox = el('div', 'gd-prompt');
    const copy = copyButton('icon-btn sm', 'Copy prompt', g.prompt, () => toast('Prompt copied', 1600));
    promptBox.append(el('div', 'gd-label', 'Prompt'), el('div', 'gd-prompt-text', g.prompt), copy);
    side.append(promptBox);
    const refsBox = refsSection(g, close);
    if (refsBox) side.append(refsBox);

    // facts
    const dl = el('dl', 'gd-facts');
    const fact = (label, value, extra, cls = '') => {
      if (value == null || value === '') return;
      const dt = el('dt', '', label);
      const dd = el('dd', cls);
      dd.append(el('span', '', value));
      if (extra) dd.append(el('small', '', extra));
      dl.append(dt, dd);
    };
    fact('Model', full || name, g.model);
    fact('Provider', g.provider);
    fact('Aspect ratio', g.aspect_ratio);
    if (video) {
      fact('Length', it?.seconds ? `${Math.round(it.seconds * 10) / 10} s` : g.seconds ? `${g.seconds} s` : null);
      fact('Resolution', g.resolution);
      if (g.audio != null) fact('Sound', g.audio ? 'Yes' : 'No');
    }
    fact('Size', g.width && g.height ? `${g.width} × ${g.height} px` : (it?.iw && it?.ih ? `${it.iw} × ${it.ih} px` : null));
    fact('Cost', g.cost != null ? fmtUsd(g.cost) : 'Not reported');
    fact('Time taken', g.duration_ms ? fmtDuration(g.duration_ms) : null);
    fact('Created', fmtDate(g.started));
    if (g.openrouter_id) {
      const dd = el('dd', 'mono');
      dd.append(el('span', '', { textContent: g.openrouter_id, title: g.openrouter_id }));
      dl.append(el('dt', '', 'OpenRouter id'), dd);
    }
    side.append(dl);

    layout.append(pic, side);
    if (!url) layout.classList.add('no-image');

    const foot = el('div', 'modal-foot');
    const copyBtn = button('', 'ghost', () => copy.onclick());
    copyBtn.innerHTML = icon('copy', 16) + 'Copy prompt';
    const again = button('', 'dark gd-regen', async () => {
      const job = await remake(g);
      close();
      openGen({ ...job, at: besideItem(id) || undefined });
    });
    again.innerHTML = icon('sparkle', 16) + 'Generate again';
    again.title = 'Open the prompt panel with this prompt; the new one goes next to this one';
    foot.append(copyBtn, el('span', 'grow'), button('Close', 'ghost', close), again);

    box.append(layout, foot);
  }, 'gd-modal');
}

// The list's button, and a Details button on generated items.
export function install() {
  $('#gens-btn').onclick = () => openGenerations();
  hooks.itemTools.push((inner, item, node) => {
    if (item.kind === 'text') return;
    const b = toolBtn(icon('genDetails', 17), 'Generation details', () => openGenDetails(item.id), 'gen-tool');
    b.hidden = !(item.generation || item.generated);
    inner.append(b);
  });
  // The record may arrive after the node was built (e.g. synced from elsewhere).
  hooks.itemRender.push((node, item) => {
    const b = node.querySelector('.gen-tool');
    if (b) b.hidden = !(item.generation || item.generated);
  });
}
