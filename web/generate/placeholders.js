import { updateEmpty } from '../board/draw.js';
import { maxZ } from '../core/space.js';
import { gen } from '../core/state.js';
import { sentence } from '../lib/format.js';
import { button, el, stopEvent, world } from '../ui/dom.js';
import { modelLabel } from './models.js';
import { openGen } from './panel.js';

export function placeholder({ x, y, w, h }, prompt, label) {
  const ph = el('div', 'generating'), meta = el('div', 'g-meta'), text = el('span', '', label);
  Object.assign(ph.style, { left: x + 'px', top: y + 'px', width: w + 'px', height: h + 'px', zIndex: maxZ() + 1 });
  meta.append(el('span', 'spin'), text);
  ph.append(el('div', 'g-prompt', prompt), meta);
  world.append(ph);
  return { ph, meta, text };
}

export function failPlaceholder({ ph, meta }, label, message, { retry, edit, dismiss }) {
  const actions = el('div', 'g-actions');
  actions.append(button('Try again', 'sm', retry), button('Edit prompt', 'sm', edit), button('Dismiss', 'sm', dismiss));
  for (const b of actions.children) b.onpointerdown = stopEvent;
  ph.classList.add('failed');
  meta.replaceChildren(el('span', '', label));
  ph.append(el('div', 'g-error', sentence(message)), actions);
}

// One for a job, w × h around job.at: several at once step down and to the right (unless
// `job.exact`). `failed(err)` then offers to try again (`again(at)`), edit or dismiss.
export function jobPlaceholder(job, mode, w, h, label, again) {
  const step = job.exact ? 0 : world.querySelectorAll('.generating').length * 28;
  const x = Math.round(job.at.x - w / 2 + step), y = Math.round(job.at.y - h / 2 + step);
  const shown = placeholder({ x, y, w, h }, job.prompt, label), { ph } = shown;
  updateEmpty();
  const failed = (err) => {
    const at = { x: x + w / 2, y: y + h / 2 }, gone = () => { ph.remove(); updateEmpty(); };
    failPlaceholder(shown, modelLabel(job.model), err.message, {
      retry: () => { ph.remove(); again(at); },
      edit: () => { gone(); openGen({ ...job, mode, at }); },
      dismiss: gone,
    });
    if (/API key/i.test(err.message)) gen.settings = null;   // asked for again next time
  };
  return { ph, x, y, failed };
}
