// The generate panel: a prompt, a model, a shape, and images to work from
// (refs.js). Images are made right here; videos in video.js (all through OpenRouter).

import { showLinkInput } from '../board/add.js';
import { updateEmpty, upsert } from '../board/draw.js';
import { recordAdded } from '../board/edit.js';
import { select } from '../board/select.js';
import { viewCenter } from '../board/view.js';
import { request } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { gen, state } from '../core/state.js';
import { signInModal } from '../home/openrouter.js';
import { nameParts, priceHint, priceLabel, ratio, splitName } from '../lib/models.js';
import { $, el, toast } from '../ui/dom.js';
import { jobPlaceholder } from './placeholders.js';
import { atMenuKey, refsProblem, renumberRefs } from './refs.js';
import { generateVideo, startKey } from './video.js';

const ASPECTS = ['1:1', '4:3', '3:4', '16:9', '9:16'];
const VIDEO_ASPECTS = ['16:9', '9:16', '1:1', '4:3', '3:4', '21:9'];

export const modelInfo = (id) => gen.models?.find((m) => m.id === id) || gen.videoModels?.find((m) => m.id === id);
export const modeModels = () => (gen.mode === 'video' ? gen.videoModels : gen.models);

export const modelLabel = (id) => { const m = modelInfo(id); return m ? nameParts(splitName(m)[0])[0] : (id || '').split('/').pop(); };

export async function openGen(prefill = {}) {
  if (!gen.settings) {
    try { gen.settings = await request('GET', '/api/settings'); }
    catch (err) { return toast(err.message); }
  }
  if (!gen.settings.openrouter.connected) return signInModal(() => openGen(prefill));
  showLinkInput(false);
  $('#dock').hidden = true;
  $('#gen').hidden = false;
  gen.at = prefill.at || null;
  const mode = prefill.mode || gen.mode;
  if (mode !== gen.mode) {
    gen.kept[gen.mode] = { model: gen.model, aspect: gen.aspect };
    ({ model: gen.model = null, aspect: gen.aspect = null } = gen.kept[mode] || {});
    renumberRefs(() => { gen.mode = mode; });
    $('#gen-menu').hidden = true;
  }
  if (prefill.prompt) $('#gen-prompt').value = prefill.prompt;
  if (prefill.refs) gen.refs = prefill.refs.slice();   // attached images (see refs.js)
  const last = mode === 'video' ? gen.settings.video || {} : gen.settings;
  gen.model = prefill.model || gen.model || last.model;
  gen.aspect = prefill.aspect || gen.aspect || last.aspect_ratio || (mode === 'video' ? '16:9' : '1:1');
  if (mode === 'video') {
    gen.resolution = prefill.resolution || gen.resolution || last.resolution || '720p';
    gen.duration = prefill.duration || gen.duration || last.duration || 5;
    gen.audio = prefill.audio ?? gen.audio ?? last.audio ?? true;
    // Keep the shape asked for, even if the first frame's is different.
    if (prefill.aspect) gen.frameKey = startKey();
  }
  growPrompt();
  $('#gen-prompt').focus();
  $('#gen-prompt').select();
  renderGenControls();
  const known = () => modeModels().some((m) => m.id === gen.model);
  if (modeModels()) {
    if (!known()) { gen.model = defaultModel(); renderGenControls(); }
  } else {
    try {
      if (mode === 'video') {
        gen.videoModels = (await request('GET', '/api/videos/models')).map((m) => ({ ...m, video: true, min_references: 0 }));
      } else {
        gen.models = await request('GET', '/api/images/models');
      }
      if (gen.mode !== mode) return;   // switched meanwhile
      if (!known()) gen.model = defaultModel();
      renderGenControls();
    } catch (err) {
      if (gen.mode !== mode) return;
      $('#gen-model .chip-label').textContent = 'Models unavailable';
      toast(err.message);
    }
  }
}

function defaultModel() {
  if (gen.mode === 'video') return gen.videoModels[0]?.id || null;   // (the server puts its pick first)
  const preferred = ['google/gemini-3.1-flash-image', 'openai/gpt-image-2', 'bytedance-seed/seedream-5-0-lite'];
  return preferred.find((id) => modelInfo(id)) || gen.models?.[0]?.id || null;
}

export function closeGen() {
  $('#gen').hidden = true;
  $('#gen-menu').hidden = true;
  $('#dock').hidden = false;
  gen.at = null;
}

export function growPrompt() {
  const t = $('#gen-prompt');
  t.style.height = 'auto';
  t.style.height = Math.min(t.scrollHeight, 180) + 'px';
}

// The aspect ratios the chosen model takes (all of ours, if it doesn't say).
export function aspectsFor(id) {
  const m = modelInfo(id);
  const ours = gen.mode === 'video' ? VIDEO_ASPECTS : ASPECTS;
  if (!m) return ours;
  if (!m.aspect_ratios.length) return [];
  return ours.filter((a) => m.aspect_ratios.includes(a));
}

export function renderGenControls() {
  $('#gen-model .chip-label').textContent = modeModels() ? modelLabel(gen.model) : 'Loading models…';
  const cur = modelInfo(gen.model);
  $('#gen-model .chip-price').textContent = cur?.price ? priceLabel(cur.price) : '';
  $('#gen-model .chip-price').title = cur && !cur.video ? priceHint(cur.price) : '';
  $('#gen-model').title = gen.model ? `Model: ${gen.model}` : 'Choose a model';
  const allowed = aspectsFor(gen.model);
  if (allowed.length && !allowed.includes(gen.aspect)) gen.aspect = gen.mode === 'image' && allowed.includes('1:1') ? '1:1' : allowed[0];
  hooks.genControls.forEach((f) => f());
  const box = $('#gen-aspects');
  box.replaceChildren();
  for (const a of allowed) {
    const b = el('button', 'aspect' + (a === gen.aspect ? ' on' : ''), { type: 'button', title: a, onclick: () => { gen.aspect = a; renderGenControls(); $('#gen-prompt').focus(); } });
    const r = ratio(a), shape = el('i');
    shape.style.width = Math.round(r >= 1 ? 16 : 16 * r) + 'px';
    shape.style.height = Math.round(r >= 1 ? 16 / r : 16) + 'px';
    b.append(shape);
    box.append(b);
  }
  const s = gen.settings?.openrouter;
  $('#gen-key-hint').textContent = s?.from_env ? 'Key from OPENROUTER_API_KEY' : `OpenRouter key ${s?.hint || ''}`;
  $('#gen-key').hidden = !!s?.from_env;
  if (s && !s.connected) { $('#gen-key-hint').textContent = 'OpenRouter isn’t connected'; }
  $('#gen-key').textContent = s?.connected ? 'Change key' : 'Sign in';
}

// A reference image as the server takes it.
export const refInput = (r) => ({ item: r.item });

// Put a placeholder on the board right away, and swap in the picture when it's ready.
function generateInPlace(job) {
  const w = 320, h = Math.round(w / (job.aspect ? ratio(job.aspect) : 1));
  const { ph, x, y, failed } = jobPlaceholder(job, 'image', w, h, `Generating with ${modelLabel(job.model)}`, (at) => generateInPlace({ ...job, at }));
  const forBoard = state.board.path;
  const references = (job.refs || []).map(refInput);
  request('POST', '/api/images/generate', { prompt: job.prompt, model: job.model, aspect_ratio: job.aspect, references, x, y, w, page: state.currentPage })
    .then((it) => {
      ph.remove();
      // (if another board was opened meanwhile, the image was saved to the one it was made for)
      if (state.board?.path === forBoard) { upsert(it); select(it.id); recordAdded(it, 'Generate image'); }
      updateEmpty();
    })
    .catch(failed);
}

// The panel's buttons and keys.
export function install() {
  $('#add-gen').onclick = () => openGen();
  $('#gen-close').onclick = closeGen;
  $('#gen-prompt').addEventListener('input', growPrompt);
  $('#gen-prompt').addEventListener('keydown', (e) => {
    if (atMenuKey(e)) return;   // picking an image after typing @ (refs.js)
    if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      $('#gen').requestSubmit();
    } else if (e.key === 'Escape') {
      e.preventDefault();
      closeGen();
    }
  });
  $('#gen').onsubmit = (e) => {
    e.preventDefault();
    const prompt = $('#gen-prompt').value.trim();
    if (!prompt) return $('#gen-prompt').focus();
    if (!gen.model) return toast('Choose a model first');
    const aspect = aspectsFor(gen.model).length ? gen.aspect : null;
    const job = { prompt, model: gen.model, aspect, refs: gen.refs.slice(), at: gen.at || viewCenter() };
    if (gen.mode === 'video') {
      // Started without these fitting the model, it would only be refused.
      const m = modelInfo(gen.model);
      if (!m) return toast('The models are still loading');
      const wrong = refsProblem();
      if (wrong) return toast(wrong);
      generateVideo({ ...job, resolution: gen.resolution, duration: gen.duration, audio: gen.audio });
    } else {
      generateInPlace(job);
    }
    gen.refs = [];
    closeGen();
  };
}
