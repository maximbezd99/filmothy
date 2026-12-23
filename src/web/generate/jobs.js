// What's being generated, or failed, on the board where it will go. To the board a placeholder is an
// item of the kind `making`; to the server it's the `job` of a generation (`board.jobs`), whoever
// started it. What's made takes its place, in the hand that's dragging it if need be.

import { paint, queueDraw, removeNode, updateEmpty } from '../board/draw.js';
import { recordAdded, save } from '../board/edit.js';
import { select } from '../board/select.js';
import { catchUp, isSaving, saving } from '../board/sync.js';
import { onBoard, request } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { maxZ, place } from '../core/space.js';
import { gen, state } from '../core/state.js';
import { scene } from '../gpu/scene.js';
import { toast } from '../ui/dom.js';

const JOB = 'job:';
const STEP = 28;   // board units between placeholders started at once

const here = new Map();          // our own id -> { g, job, board }: not on the server yet, or it was refused
const known = new Map();         // our own id -> the generation's
const startedHere = new Set();   // generations' ids: adding what they make can be undone here
let count = 0;

const ownId = (id) => id.slice(JOB.length);

// The generation of a placeholder; undefined: the server doesn't have it yet.
function generationOf(id) {
  const own = ownId(id);
  return here.has(own) || known.has(own) ? known.get(own) : own;
}

const placeholders = () => [...state.items.values()].filter((it) => it.kind === 'making');

export const isJobNode = (node) => !here.has(ownId(node.closest('.item').dataset.id));

// What was asked for here, of a generation the server doesn't have.
export const askedHere = (g) => here.get(g.id)?.job;

// Show a placeholder w × h around job.at, and ask the server for it with `ask(place)`. Several at
// once step down and to the right (unless `job.exact`).
export async function start(job, mode, w, h, ask) {
  const step = job.exact ? 0 : placeholders().length * STEP, own = 'here-' + ++count;
  const at = { x: Math.round(job.at.x - w / 2 + step), y: Math.round(job.at.y - h / 2 + step), w, page: state.currentPage };
  const g = {
    id: own, media: mode, status: 'running', prompt: job.prompt, model: job.model, started: Date.now() / 1000,
    job: { ...at, h, title: job.title },
  };
  const mine = { board: state.board.id, job: { ...job, mode }, g };
  here.set(own, mine);
  render();
  select(JOB + own);
  try {
    known.set(own, (await ask(at)).id);
    if (state.board?.id === mine.board) await catchUp().catch((err) => console.debug('After starting to generate:', err));
  } catch (err) {
    if (/API key/i.test(err.message)) gen.settings = null;   // asked for again next time
    mine.g = { ...g, status: 'failed', error: err.message };
  }
  if (state.board) render();
}

const madeBy = (id) => [...state.all.values()].find((it) => (it.generation_id || it.generation?.id) === id);

// Those started here that the server doesn't show yet.
function onlyHere(jobs) {
  const list = [];
  for (const [own, { board, g }] of here) {
    const id = known.get(own), elsewhere = board !== state.board?.id;
    if (id && (elsewhere || madeBy(id) || jobs.some((j) => j.id === id))) here.delete(own);
    else if (!elsewhere) list.push(g);
  }
  return list;
}

function render() {
  const jobs = state.board?.jobs || [], shown = new Set();
  for (const g of [...jobs, ...onlyHere(jobs)]) {
    if (g.job.page !== state.currentPage) continue;
    shown.add(JOB + g.id);
    show(g);
  }
  for (const it of placeholders()) if (!shown.has(it.id)) handOver(it);
  updateEmpty();
}

function show(g) {
  const id = JOB + g.id, old = state.items.get(id), { x, y, w, h } = g.job;
  const it = { id, kind: 'making', x, y, w, iw: w, ih: h, z: old?.z ?? maxZ() + 1, job: g };
  if (old && (state.drag?.id === id || isSaving(id))) Object.assign(it, { x: old.x, y: old.y, w: old.w });
  state.items.set(id, it);
  redraw(it);
}

function redraw(it) {
  place(it);
  const node = state.nodes.get(it.id);
  if (node) paint(node, it); else queueDraw();
  scene.changed();
}

// It's made, or the server has it by now: what's there instead takes over.
function handOver(it) {
  const fromHere = known.has(ownId(it.id)), id = generationOf(it.id), was = it.job.job;
  const next = (fromHere && state.items.get(JOB + id)) || state.items.get(madeBy(id)?.id);
  const chosen = state.selectedId === it.id, dragged = state.drag?.id === it.id;
  const moved = fromHere && (it.x !== was.x || it.y !== was.y || it.w !== was.w);
  if (next && (dragged || moved)) {
    const { x, y, w } = it;
    place(Object.assign(next, { x, y, w }));
    if (dragged) state.drag.id = next.id; else save(next.id, { x, y, w });
  }
  if (fromHere) startedHere.add(id);
  removeNode(it.id);
  if (!next) return;
  if (chosen) select(next.id);
  if (next.kind === 'image' && startedHere.delete(id)) recordAdded(next, 'Generate image');
}

// What's made will go there. One the server doesn't have yet tells it later (handOver).
export async function saveJob(id, patch) {
  const generation = generationOf(id), it = state.items.get(id) || state.items.get(JOB + generation);
  const { x, y, w } = patch;
  if (it) redraw(Object.assign(it, { x: x ?? it.x, y: y ?? it.y, w: w ?? it.w }));
  if (!generation || (x === undefined && w === undefined)) return;
  try {
    await saving(it?.id || id, () => request('PATCH', placeholderUrl(generation), { x, y, w }));
  } catch (err) { toast('Couldn’t save that change: ' + err.message); }
}

const placeholderUrl = (generation) => onBoard(`/generations/${encodeURIComponent(generation)}/placeholder`);

export async function removeJob(id) {
  if (state.items.get(id)?.job.status === 'running') {
    return toast('It’s being made already, and can’t be cancelled. You can remove it once it’s there.', 4000);
  }
  if (here.delete(ownId(id))) return render();
  await request('DELETE', placeholderUrl(ownId(id))).catch((err) => toast(err.message));
}

export function install() {
  hooks.boardShown.push(render);
  hooks.pageShown.push(render);
  hooks.unfinished.push(() => here.size > 0);
}
