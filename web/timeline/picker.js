// A track's "+": what's on this page that can go on it (videos, pictures and texts; or sounds and
// videos), newest first, with a filter. Where the one picked will go is outlined on the track as
// it's pointed at: at the playhead (or, over a clip, at its nearer end, moving later ones along).
// Then the playhead moves to its end, so picking several puts them one after another.

import { filesUrl, imageUrl } from '../core/api.js';
import { state } from '../core/state.js';
import { onPage } from '../board/open.js';
import { el } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { edit } from './edit.js';
import { clipAt, fits, lengthOf, placing } from './model.js';
import { label, renderPanel, scale } from './panel.js';

const KINDS = ['video', 'image', 'text', 'audio'];
let open = null, ghost = null;

export function closePicker() {
  open?.remove();
  ghost?.remove();
  open = ghost = null;
}

// Where `it` would go on `track`: outlined there (and scrolled to).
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
  if (open) return closePicker();
  if (!track || track.locked) return;
  const box = open = el('div', 'tl-pick float');
  const find = el('input', 'tl-pick-find', { placeholder: 'Find by name or text', spellcheck: false, autocomplete: 'off' });
  const list = el('div', 'tl-pick-list');
  const where = el('div', 'tl-pick-where');
  box.append(find, where, list);
  const all = [...state.all.values()].filter((it) => KINDS.includes(it.kind) && fits(it.kind, track.kind) && onPage(it)).reverse();
  let shown = [], at = 0;
  const fill = () => {
    const q = find.value.trim().toLowerCase();
    shown = all.filter((it) => !q || label(it).toLowerCase().includes(q) || (it.text || '').toLowerCase().includes(q));
    at = Math.min(at, Math.max(0, shown.length - 1));
    list.replaceChildren(...shown.map((it, i) => {
      const r = row(it, i === at, () => put(ctl, it, track));
      r.onpointerenter = () => { at = i; for (const n of list.children) n.classList.toggle('on', n === r); outline(ctl, track, it); };
      return r;
    }));
    if (!shown.length) list.append(el('div', 'tl-pick-none', all.length ? 'Nothing by that name here.' : `Nothing on this page can go on this track yet: ${track.kind === 'audio' ? 'sounds and videos' : 'videos, pictures and texts'} can. Add some to the board first.`));
    outline(ctl, track, shown[at]);
  };
  where.innerHTML = '';
  where.append(el('b', '', `Add to ${track.name}`), ` at ${ctl.clock?.textContent.split(' / ')[0] || '0:00.00'} (the playhead), where the dashed outline shows.`);
  find.oninput = () => { at = 0; fill(); };
  find.onkeydown = (e) => {
    e.stopPropagation();
    if (e.key === 'Escape') { e.preventDefault(); closePicker(); ctl.panel.focus({ preventScroll: true }); }
    else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      at = Math.max(0, Math.min(shown.length - 1, at + (e.key === 'ArrowDown' ? 1 : -1)));
      fill();
      list.children[at]?.scrollIntoView({ block: 'nearest' });
    } else if (e.key === 'Enter' && shown[at]) { e.preventDefault(); put(ctl, shown[at], track); }
  };
  fill();
  document.body.append(box);
  const r = anchor.getBoundingClientRect(), w = box.offsetWidth, h = box.offsetHeight;
  box.style.left = Math.max(8, Math.min(innerWidth - w - 8, r.right - w)) + 'px';
  box.style.top = (r.bottom + h + 8 > innerHeight ? Math.max(8, r.top - h - 4) : r.bottom + 4) + 'px';
  box.addEventListener('pointerdown', (e) => e.stopPropagation());
  box.addEventListener('wheel', (e) => e.stopPropagation());
  setTimeout(() => addEventListener('pointerdown', closePicker, { once: true }), 0);
  find.focus();
}

function row(it, on, choose) {
  const r = el('button', 'tl-pick-row' + (on ? ' on' : ''), { type: 'button' });
  const pic = el('span', 'tl-pick-pic k-' + it.kind);
  if (it.kind === 'image') pic.style.backgroundImage = `url("${imageUrl(it, 160)}")`;
  else if (it.kind === 'video' && it.poster) pic.style.backgroundImage = `url("${filesUrl(it.poster, 160)}")`;
  else if (it.kind === 'audio') pic.innerHTML = icon('music', 16);
  else if (it.kind === 'text') pic.textContent = 'T';
  const len = lengthOf(it);
  const about = { video: 'video', image: 'picture', text: 'text', audio: 'sound' }[it.kind] + (it.kind === 'video' || it.kind === 'audio' ? ` · ${fmt(len)}` : ` · shown ${fmt(len)}`);
  r.append(pic, el('span', 'tl-pick-name', label(it)), el('span', 'tl-pick-about', about));
  r.onclick = choose;
  return r;
}

const fmt = (s) => (s >= 60 ? `${Math.floor(s / 60)}:${String(Math.round(s % 60)).padStart(2, '0')}` : `${+s.toFixed(1)} s`);

// Item `it` on a track at the playhead: the selected clip's track if it can go there, else the
// first of its kind, else a new one.
async function put(ctl, it, track) {
  closePicker();
  const tl = ctl.it.timeline, plan = placing(tl, track, it, ctl.player.t);
  const did = await edit(ctl.id, [plan.op], 'Add clip');
  if (!did) return;
  // (the new clip selected, and the playhead at its end)
  const now = ctl.it.timeline, on = now.tracks.find((k) => k.id === track.id);
  const c = on && clipAt(on, plan.start + 0.5 / now.fps);
  if (c) ctl.sel = c.id;
  ctl.player.seek(plan.start + plan.duration);
  renderPanel(ctl);
  ctl.panel.focus({ preventScroll: true });
}
