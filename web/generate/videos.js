// Videos take minutes to make, so the server keeps track (`board.jobs`); each is a placeholder till it's there.

import { updateEmpty } from '../board/draw.js';
import { request } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { state } from '../core/state.js';
import { clockTime } from '../lib/format.js';
import { ratio } from '../lib/models.js';
import { toast, world } from '../ui/dom.js';
import { modelInfo, modelLabel, modelOf } from './models.js';
import { openGen } from './panel.js';
import { failPlaceholder, jobPlaceholder, placeholder } from './placeholders.js';
import { refInput } from './refs.js';
import { remake } from './remake.js';

const WIDTH = 400;

const starting = new Map();   // generation id -> our own placeholder, until the board's shows up
const shown = new Map();      // generation id -> { ph, meta, text, g }

export const isJobNode = (n) => [...shown.values()].some((j) => j.ph === n);

export function generateVideo(job) {
  const h = Math.round(WIDTH / ratio(job.aspect || '16:9')), again = (at) => generateVideo({ ...job, at, exact: true });
  const { ph, x, y, failed } = jobPlaceholder(job, 'video', WIDTH, h, `Starting ${modelLabel(job.model)}`, again);
  const images = (role) => job.refs.filter((r) => (r.role || 'ref') === role).map(refInput);
  request('POST', '/api/videos/generate', {
    prompt: job.prompt, model: job.model, aspect_ratio: job.aspect, resolution: job.resolution, duration: job.duration,
    audio: modelInfo(job.model)?.audio === 'optional' ? job.audio : undefined,
    first_frame: images('start')[0], last_frame: images('end')[0], references: images('ref'),
    x, y, w: WIDTH, page: state.currentPage,
  }).then((g) => {
    if (shown.has(g.id)) return ph.remove();
    starting.set(g.id, ph);
    setTimeout(() => { starting.delete(g.id); ph.remove(); updateEmpty(); }, 3000);
  }).catch(failed);
}

// What openGen and generateVideo take to make the same video again, in the same place.
async function sameAgain(g) {
  const { x, y, w, h } = g.job;
  return { ...await remake(g), at: { x: x + w / 2, y: y + h / 2 }, exact: true };
}

function showFailed(node, g) {
  const dismiss = () => request('DELETE', `/api/generations/${encodeURIComponent(g.id)}/placeholder`).catch((err) => toast(err.message));
  const again = async (go) => {
    const job = await sameAgain(g);
    await dismiss();
    go(job);
  };
  failPlaceholder(node, modelOf(g)[0], g.error || 'The video couldn’t be made', {
    // Without all its images it's another video: the user decides.
    retry: () => again((job) => (job.missing ? openGen(job) : generateVideo(job))),
    edit: () => again(openGen),
    dismiss,
  });
}

function render() {
  const jobs = (state.board?.jobs || []).filter((g) => g.job.page === state.currentPage), keep = new Set(jobs.map((g) => g.id));
  for (const [id, { ph }] of shown) if (!keep.has(id) || !ph.isConnected) { ph.remove(); shown.delete(id); }
  for (const g of jobs) {
    starting.get(g.id)?.remove();
    starting.delete(g.id);
    const old = shown.get(g.id);
    if (old?.g.status === g.status) { old.g = g; continue; }
    old?.ph.remove();
    const node = { ...placeholder(g.job, g.prompt, ''), g };
    shown.set(g.id, node);
    if (g.status === 'failed') showFailed(node, g);
  }
  tick();
  updateEmpty();
}

function tick() {
  for (const { text, g } of shown.values()) {
    if (g.status !== 'running') continue;
    const time = clockTime(Math.max(0, Math.floor(Date.now() / 1000 - g.started)));
    const now = `${modelOf(g)[0]} · ${g.progress ? g.progress + '% · ' : ''}${time}`;
    if (text.textContent !== now) text.textContent = now;
  }
}

export function install() {
  hooks.boardShown.push(render);
  hooks.pageShown.push(render);
  // Images being made, or what failed to start.
  hooks.unfinished.push(() => [...world.querySelectorAll('.generating')].some((n) => !isJobNode(n)));
  setInterval(tick, 1000);
}
