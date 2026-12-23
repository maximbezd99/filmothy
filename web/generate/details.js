import { showPage, wholeBoard } from '../board/pages.js';
import { focusItem, toolBtn } from '../board/select.js';
import { api, atWidth, fileUrl, filesUrl, imageUrl, itemUrl } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { besideItem } from '../core/space.js';
import { state } from '../core/state.js';
import { fmtDate, fmtDuration, fmtUsd, timeAgo } from '../lib/format.js';
import { button, copyButton, el, toast } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { modal } from '../ui/modal.js';
import { modelOf } from './models.js';
import { openGen } from './panel.js';
import { sameImage } from './refs.js';
import { recordRole, remake } from './remake.js';

// `listed`: its record as the list has it.
export async function openDetails(id, listed) {
  const it = state.items.get(id);
  let g = it?.generation || listed;
  if (!g && it?.generated) {   // the board leaves the record out, to stay small
    try { g = (await api('GET', itemUrl(id))).generation; } catch (err) { return toast(err.message); }
  }
  if (!g) return toast('No generation details for this');
  const video = g.media === 'video', copy = copyButton('icon-btn sm', 'Copy prompt', g.prompt, () => toast('Prompt copied', 1600));
  const url = it ? imageUrl(it, video ? 0 : 960) : listed?.url && (video ? listed.url : atWidth(listed.url, 960));
  modal((box, close) => {
    const layout = el('div', 'gd-layout' + (url ? '' : ' no-image')), side = el('div', 'gd-side'), prompt = el('div', 'gd-prompt');
    prompt.append(el('div', 'gd-label', 'Prompt'), el('div', 'gd-prompt-text', g.prompt), copy);
    side.append(
      el('h2', 'modal-title', video ? 'Generated video' : 'Generated image'),
      el('p', 'modal-sub gd-sub', { textContent: `${modelOf(g)[0]} · ${timeAgo(g.started)}`, title: fmtDate(g.started) }),
      prompt, ...references(g, close), facts(g, it),
    );
    layout.append(picture(url, video), side);
    box.append(layout, foot(id, g, copy, close));
  }, 'gd-modal');
}

function picture(url, video) {
  const pic = el('div', 'gd-image');
  if (url) {
    pic.append(video ? el('video', '', { controls: true, loop: true, playsInline: true, preload: 'metadata', src: url })
      : el('img', '', { alt: '', src: url }));
  }
  return pic;
}

function facts(g, it) {
  const [name, , full] = modelOf(g), video = g.media === 'video', list = el('dl', 'gd-facts');
  const seconds = it?.seconds ? Math.round(it.seconds * 10) / 10 : g.seconds;
  const [w, h] = g.width && g.height ? [g.width, g.height] : [it?.iw, it?.ih];
  const all = [
    ['Model', full || name, g.model],
    ['Provider', g.provider],
    ['Aspect ratio', g.aspect_ratio],
    ['Length', video && seconds && `${seconds} s`],
    ['Resolution', video && g.resolution],
    ['Sound', video && g.audio != null && (g.audio ? 'Yes' : 'No')],
    ['Size', w && h && `${w} × ${h} px`],
    ['Cost', g.cost != null ? fmtUsd(g.cost) : 'Not reported'],
    ['Time taken', g.duration_ms && fmtDuration(g.duration_ms)],
    ['Created', fmtDate(g.started)],
  ];
  for (const [label, value, more] of all) {
    if (!value) continue;
    const dd = el('dd');
    dd.append(el('span', '', value));
    if (more) dd.append(el('small', '', more));
    list.append(el('dt', '', label), dd);
  }
  if (g.openrouter_id) {
    const dd = el('dd', 'mono');
    dd.append(el('span', '', { textContent: g.openrouter_id, title: g.openrouter_id }));
    list.append(el('dt', '', 'OpenRouter id'), dd);
  }
  return list;
}

function references(g, close) {
  const list = g.references || [], one = list.length === 1;
  if (!list.length) return [];
  const label = recordRole(g, list[0], 0) !== 'ref' ? (one ? 'Start frame' : 'Start and end frame')
    : one ? 'Reference image' : `Reference images (${list.length})`;
  const box = el('div', 'gd-refs'), row = el('div', 'gd-refs-row');
  for (const r of list) {
    const b = el('button', 'gd-ref', {
      type: 'button', title: r.item ? 'Show it on the board' : r.url || 'Uploaded image',
      onclick: () => (r.item ? showReference(r.item, close) : window.open(fileUrl(r.file), '_blank')),
    });
    b.append(el('img', '', { alt: '', src: filesUrl(r.file, 480) }));
    row.append(b);
  }
  box.append(el('div', 'gd-label', label), row);
  return [box];
}

// On this page if it's here, or else on another.
async function showReference(id, close) {
  try {
    const places = (await wholeBoard()).items.filter((i) => sameImage(i).includes(id));
    const it = places.find((i) => i.page === state.currentPage) || places[0];
    if (!it) return toast('That image is no longer on the board');
    close();
    if (it.page !== state.currentPage) await showPage(it.page);
    focusItem(it.id);
  } catch (err) { toast(err.message); }
}

function foot(id, g, copy, close) {
  const f = el('div', 'modal-foot'), copyToo = button('', 'ghost', () => copy.onclick());
  const again = button('', 'dark gd-regen', async () => {
    const job = await remake(g);
    close();
    openGen({ ...job, at: besideItem(id) || undefined });
  });
  copyToo.innerHTML = icon('copy', 16) + 'Copy prompt';
  again.innerHTML = icon('sparkle', 16) + 'Generate again';
  again.title = 'Open the prompt panel with this prompt; the new one goes next to this one';
  f.append(copyToo, el('span', 'grow'), button('Close', 'ghost', close), again);
  return f;
}

export function install() {
  const isMade = (it) => !!(it.generation || it.generated);
  hooks.itemTools.push((inner, item) => {
    if (item.kind === 'text') return;
    const b = toolBtn(icon('genDetails', 17), 'Generation details', () => openDetails(item.id), 'gen-tool');
    b.hidden = !isMade(item);
    inner.append(b);
  });
  // The record may come after the toolbar was made.
  hooks.itemRender.push((node, item) => {
    const b = node.querySelector('.gen-tool');
    if (b) b.hidden = !isMade(item);
  });
}
