// Generating videos: their choices in the panel (length, resolution, sound), and the
// server's jobs. A video takes minutes to make, so the server keeps track of it:
// `board.jobs` lists the ones being made (and failed ones not dismissed yet),
// whoever started them, and each is drawn as a placeholder where the video will go.

import { updateEmpty } from '../board/draw.js';
import { request } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { gen, state } from '../core/state.js';
import { clockTime, usd } from '../lib/format.js';
import { perSecond, ratio, videoRateHint } from '../lib/models.js';
import { $, el, toast } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { genModel } from './history.js';
import { aspectsFor, modelInfo, modelLabel, openGen, refInput, renderGenControls } from './panel.js';
import { failPlaceholder, jobPlaceholder, placeholder } from './placeholders.js';
import { refKey, remake, withRole } from './refs.js';

// ---------- the generate panel: image or video ----------

const modeBtns = { image: $('#gen-mode-image'), video: $('#gen-mode-video') };

// What the current choices cost, in US dollars: per second, and for the whole video
// (null: unknown).
function videoCost(m) {
  const p = m?.prices.find((x) => x.resolution === gen.resolution);
  if (!p || !gen.duration) return null;
  const refs = withRole('ref').length, frames = gen.refs.length - refs;
  const rate = refs && p.per_second_references ? p.per_second_references
    : m.audio === 'optional' && !gen.audio ? p.per_second_silent ?? p.per_second : p.per_second;
  return { rate, total: rate * gen.duration + m.per_frame * frames + m.per_reference * refs };
}

// Every model takes other lengths, sizes and frames: keep the choices to what
// this one can do, as close as possible to what was chosen.
const lengthsFor = (m) => (m.reference_seconds && withRole('ref').length ? [m.reference_seconds] : m.durations);
const sizesFor = (m) => (withRole('ref').length && m.max_references ? m.reference_resolutions : m.resolutions);
function fitVideoChoices(m) {
  const sizes = sizesFor(m);
  if (!sizes.includes(gen.resolution)) gen.resolution = sizes.includes('720p') ? '720p' : sizes[0];
  const want = gen.duration || 5;
  const can = lengthsFor(m);
  gen.duration = can.reduce((best, d) => (Math.abs(d - want) < Math.abs(best - want) ? d : best), can[0]);
}

const opts = $('#gen-opts');
function optSelect(title, values, value, label, set) {
  const s = el('select', 'chip gen-select', { title, disabled: values.length < 2, onchange: () => { set(s.value); renderGenControls(); } });
  for (const v of values) s.append(el('option', '', { textContent: label(v), value: v, selected: v === value }));
  return s;
}

// A new start frame: give the video its shape.
export const startKey = () => { const r = withRole('start')[0]; return r ? refKey(r) : null; };
function matchFrame() {
  const r = withRole('start')[0];
  const key = startKey();
  if (key === gen.frameKey) return;
  gen.frameKey = key;
  if (!r) return;
  const img = new Image();
  img.onload = () => {
    const can = aspectsFor(gen.model);
    if (gen.mode !== 'video' || gen.frameKey !== key || !can.length) return;
    const off = (a) => Math.abs(Math.log(ratio(a) / (img.naturalWidth / img.naturalHeight)));
    gen.aspect = can.reduce((best, a) => (off(a) < off(best) ? a : best));
    renderGenControls();
  };
  img.src = r.thumb;
}

// ---------- making one ----------

const starting = new Map();   // generation id -> our own placeholder, until the board's shows up

export function generateVideo(job) {
  const w = 400, h = Math.round(w / ratio(job.aspect || '16:9'));
  const { ph, x, y, failed } = jobPlaceholder(job, 'video', w, h, `Starting ${modelLabel(job.model)}`, (at) => generateVideo({ ...job, at, exact: true }));
  const images = (role) => job.refs.filter((r) => (r.role || 'ref') === role).map(refInput);
  request('POST', '/api/videos/generate', {
    prompt: job.prompt, model: job.model, aspect_ratio: job.aspect, resolution: job.resolution, duration: job.duration,
    audio: modelInfo(job.model)?.audio === 'optional' ? job.audio : undefined,
    first_frame: images('start')[0], last_frame: images('end')[0], references: images('ref'), x, y, w, page: state.currentPage,
  }).then((g) => {
    if (jobNodes.has(g.id)) return ph.remove();
    starting.set(g.id, ph);
    setTimeout(() => { starting.delete(g.id); ph.remove(); updateEmpty(); }, 3000);
  }).catch(failed);
}

// ---------- placeholders for the board's jobs ----------

const jobNodes = new Map();   // generation id -> { ph, text, g, key }

export const isJobNode = (n) => [...jobNodes.values()].some((j) => j.ph === n);

// What to ask for to make the same video again.
async function jobAgain(g) {
  const j = g.job;
  return {
    ...await remake(g),
    ...(j ? { at: { x: j.x + j.w / 2, y: j.y + j.h / 2 }, exact: true } : {}),
  };
}

export function renderJobs() {
  const jobs = (state.board?.jobs || []).filter((g) => g.job.page === state.currentPage);
  const keep = new Set(jobs.map((g) => g.id));
  for (const [id, n] of jobNodes) {
    if (!keep.has(id) || !n.ph.isConnected) { n.ph.remove(); jobNodes.delete(id); }
  }
  for (const g of jobs) {
    starting.get(g.id)?.remove();
    starting.delete(g.id);
    const old = jobNodes.get(g.id);
    if (old && old.g.status === g.status) { old.g = g; continue; }
    old?.ph.remove();
    const { ph, meta, text } = placeholder(g.job, g.prompt, '');
    jobNodes.set(g.id, { ph, text, g });
    if (g.status === 'failed') {
      const dismiss = () => request('DELETE', `/api/generations/${encodeURIComponent(g.id)}/placeholder`).catch((err) => toast(err.message));
      failPlaceholder(ph, meta, genModel(g)[0], g.error || 'The video couldn’t be made', {
        retry: async () => {
          const job = await jobAgain(g);
          await dismiss();
          // Not the same video without all its images: let the user decide.
          if (job.missing) openGen(job); else generateVideo(job);
        },
        edit: async () => { const job = await jobAgain(g); await dismiss(); openGen(job); },
        dismiss,
      });
    }
  }
  tickJobs();
  updateEmpty();
}

function tickJobs() {
  for (const { text, g } of jobNodes.values()) {
    if (g.status !== 'running') continue;
    const s = Math.max(0, Math.floor(Date.now() / 1000 - g.started));
    const t = `${genModel(g)[0]} · ${g.progress ? g.progress + '% · ' : ''}${clockTime(s)}`;
    if (text.textContent !== t) text.textContent = t;
  }
}

// The image/video switch, the video's options, and the jobs' clocks.
export function install() {
  for (const [mode, b] of Object.entries(modeBtns)) {
    b.innerHTML = icon(mode, 17);
    b.onclick = () => { if (gen.mode !== mode) openGen({ mode, at: gen.at }); };
  }
  hooks.genControls.push(() => {
    const video = gen.mode === 'video';
    for (const [mode, b] of Object.entries(modeBtns)) {
      b.classList.toggle('on', mode === gen.mode);
      b.setAttribute('aria-pressed', mode === gen.mode);
    }
    // The shapes sit with the other video choices, or in the bottom row for images.
    opts.hidden = !video;
    const shapes = $('#gen-aspects');
    if (!video) { $('#gen-go').title = ''; $('#gen .gen-row .grow').before(shapes); return; }
    const m = modelInfo(gen.model);
    if (!m) { opts.replaceChildren(shapes); return; }
    fitVideoChoices(m);
    const hasSound = m.audio === 'always' || (m.audio === 'optional' && gen.audio);
    const sound = el('button', 'chip gen-sound' + (hasSound ? ' on' : ''), {
      type: 'button', innerHTML: icon(hasSound ? 'sound' : 'mute', 15), disabled: m.audio !== 'optional',
      title: { optional: 'With or without sound', always: 'This model always adds sound', never: 'This model makes silent videos' }[m.audio],
      onclick: () => { gen.audio = !gen.audio; renderGenControls(); },
    });
    sound.append(el('span', '', hasSound ? 'Sound' : 'No sound'));
    opts.replaceChildren(
      shapes,
      optSelect(lengthsFor(m).length < 2 ? 'With references, this model only makes this length' : 'Length', lengthsFor(m), gen.duration, (d) => `${d} s`, (v) => { gen.duration = +v; }),
      optSelect('Resolution', sizesFor(m), gen.resolution, (r) => r, (v) => { gen.resolution = v; }),
      sound,
    );
    const cost = videoCost(m);
    const price = $('#gen-model .chip-price');
    const total = cost && `About ${usd(cost.total)} for this video (${gen.duration} s)`;
    price.textContent = cost ? perSecond(cost.rate) : '';
    price.title = cost ? `${total}. ${videoRateHint(m)}` : 'Price unknown';
    $('#gen-go').title = total || '';
    matchFrame();
  });
  setInterval(tickJobs, 1000);
}
