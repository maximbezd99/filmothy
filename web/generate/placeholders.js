import { state } from '../core/state.js';
import { clockTime, sentence } from '../lib/format.js';
import { button, el, stopEvent } from '../ui/dom.js';
import { generateImage } from './images.js';
import { askedHere, removeJob, saveJob } from './jobs.js';
import { modelOf } from './models.js';
import { openGen } from './panel.js';
import { remake } from './remake.js';
import { generateVideo } from './videos.js';

function label(g) {
  const [name] = modelOf(g);
  if (g.status === 'failed') return name;
  const time = clockTime(Math.max(0, Math.floor(Date.now() / 1000 - g.started)));
  return `${g.media === 'video' ? '' : 'Generating with '}${name} · ${g.progress ? g.progress + '% · ' : ''}${time}`;
}

function update(node, it) {
  const box = node.querySelector('.generating'), g = it.job, failed = g.status === 'failed', meta = el('div', 'g-meta');
  box.style.aspectRatio = `${it.iw} / ${it.ih}`;
  box.classList.toggle('failed', failed);
  if (!failed) meta.append(el('span', 'spin'));
  meta.append(el('span', 'g-text', label(g)));
  box.replaceChildren(el('div', 'g-prompt', g.job.title || g.prompt), meta);
  if (failed) box.append(el('div', 'g-error', sentence(g.error || 'It couldn’t be made')), actions(it.id));
}

function actions(id) {
  const box = el('div', 'g-actions');
  const instead = async (go) => {
    const job = await sameAgain(state.items.get(id));
    await removeJob(id);
    go(job);
  };
  box.append(
    button('Try again', 'sm', () => instead((job) => {
      // Without all its images it's another picture: the user decides.
      if (job.missing) openGen(job); else (job.mode === 'video' ? generateVideo : generateImage)(job);
    })),
    button('Edit prompt', 'sm', () => instead(openGen)),
    button('Dismiss', 'sm', () => removeJob(id)),
  );
  for (const b of box.children) b.onpointerdown = stopEvent;
  return box;
}

// What to ask for to make the same again, in the same place.
async function sameAgain({ x, y, w, iw, ih, job: g }) {
  return { ...(askedHere(g) || await remake(g)), title: g.job.title, w, at: { x: x + w / 2, y: y + w * ih / iw / 2 }, exact: true };
}

function tick() {
  for (const [id, node] of state.nodes) {
    const it = state.items.get(id), text = it?.kind === 'making' && node.querySelector('.g-text'), now = text && label(it.job);
    if (text && text.textContent !== now) text.textContent = now;
  }
}

export const making = { build: () => el('div', 'generating'), update, standIn: { save: saveJob, remove: removeJob } };

export function install() {
  setInterval(tick, 1000);
}
