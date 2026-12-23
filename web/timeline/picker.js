// A track's "+": what's on this page that can go on it, put in at the playhead.

import { filesUrl, imageUrl } from '../core/api.js';
import { onPage, state } from '../core/state.js';
import { el } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import * as popover from '../ui/popover.js';
import { edit } from './edit.js';
import { scale } from './layout.js';
import { fits, lengthOf, lengthText, nameOf, placing } from './model.js';

const KINDS = ['video', 'image', 'text', 'audio'];
let ghost = null;

function outline(ctl, track, it) {
  ghost?.remove();
  ghost = null;
  const lane = it && ctl.panel.querySelector(`.tl-lane[data-track="${track.id}"]`);
  if (!lane) return;
  const plan = placing(ctl.it.timeline, track, it, ctl.player.t), k = scale(ctl);
  ghost = el('div', 'tl-ghost' + (plan.insert ? ' insert' : ''), plan.insert ? 'Insert: what’s later moves along' : '');
  Object.assign(ghost.style, { left: plan.start * k + 'px', width: Math.max(4, plan.duration * k) + 'px' });
  lane.append(ghost);
  const scroll = ctl.panel.querySelector('.tl-scroll'), x = plan.start * k;
  if (x < scroll.scrollLeft || x > scroll.scrollLeft + scroll.clientWidth - 40) scroll.scrollLeft = Math.max(0, x - 40);
}

export function pick(ctl, anchor, track) {
  if (!track || track.locked) return;
  popover.open(anchor, { cls: 'tl-pick float', gap: 4, margin: 8 }, (box, panel) => {
    panel.onClose = () => { ghost?.remove(); ghost = null; if (panel.cancelled) ctl.panel.focus({ preventScroll: true }); };
    fillPicker(ctl, box, track);
  });
}

function fillPicker(ctl, box, track) {
  const find = el('input', 'tl-pick-find', { placeholder: 'Find by name or text', spellcheck: false, autocomplete: 'off' });
  const list = el('div', 'tl-pick-list');
  const where = el('div', 'tl-pick-where');
  box.append(find, where, list);
  const all = [...state.all.values()].filter((it) => KINDS.includes(it.kind) && fits(it.kind, track.kind) && onPage(it)).reverse();
  let shown = [], at = 0;
  const fill = () => {
    const q = find.value.trim().toLowerCase();
    shown = all.filter((it) => !q || nameOf(it).toLowerCase().includes(q) || (it.text || '').toLowerCase().includes(q));
    at = Math.min(at, Math.max(0, shown.length - 1));
    list.replaceChildren(...shown.map((it, i) => {
      const r = row(it, i === at, () => put(ctl, it, track));
      r.onpointerenter = () => { at = i; for (const n of list.children) n.classList.toggle('on', n === r); outline(ctl, track, it); };
      return r;
    }));
    const can = track.kind === 'audio' ? 'sounds and videos' : 'videos, pictures and texts';
    if (!shown.length) list.append(el('div', 'tl-pick-none', all.length
      ? 'Nothing by that name here.'
      : `Nothing on this page can go on this track yet: ${can} can. Add some to the board first.`));
    outline(ctl, track, shown[at]);
  };
  where.append(
    el('b', '', `Add to ${track.name}`),
    ` at ${ctl.clock?.textContent.split(' / ')[0] || '0:00.00'} (the playhead), where the dashed outline shows.`
  );
  find.oninput = () => { at = 0; fill(); };
  find.onkeydown = (e) => {
    e.stopPropagation();
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      at = Math.max(0, Math.min(shown.length - 1, at + (e.key === 'ArrowDown' ? 1 : -1)));
      fill();
      list.children[at]?.scrollIntoView({ block: 'nearest' });
    } else if (e.key === 'Enter' && shown[at]) { e.preventDefault(); put(ctl, shown[at], track); }
  };
  fill();
  find.focus({ preventScroll: true });
}

function row(it, on, choose) {
  const r = el('button', 'tl-pick-row' + (on ? ' on' : ''), { type: 'button' });
  const pic = el('span', 'tl-pick-pic k-' + it.kind);
  if (it.kind === 'image') pic.style.backgroundImage = `url("${imageUrl(it, 160)}")`;
  else if (it.kind === 'video' && it.poster) pic.style.backgroundImage = `url("${filesUrl(it.poster, 160)}")`;
  else if (it.kind === 'audio') pic.innerHTML = icon('music', 16);
  else if (it.kind === 'text') pic.textContent = 'T';
  const len = lengthOf(it);
  const about = { video: 'video', image: 'picture', text: 'text', audio: 'sound' }[it.kind]
    + (it.kind === 'video' || it.kind === 'audio'
      ? ` · ${lengthText(len, 1, ' s')}`
      : ` · shown ${lengthText(len, 1, ' s')}`);
  r.append(pic, el('span', 'tl-pick-name', nameOf(it)), el('span', 'tl-pick-about', about));
  r.onclick = choose;
  return r;
}

// Leaves the playhead at its end, so that the next one picked goes after it.
async function put(ctl, it, track) {
  popover.close();
  const tl = ctl.it.timeline, plan = placing(tl, track, it, ctl.player.t);
  const did = await edit(ctl.id, [plan.op], 'Add clip');
  if (!did) return;
  ctl.player.seek(plan.start + plan.duration);
  ctl.panel.focus({ preventScroll: true });
}
