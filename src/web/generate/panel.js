import { showLinkInput } from '../board/add.js';
import { request } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { gen } from '../core/state.js';
import { $, toast } from '../ui/dom.js';
import { signInModal } from '../ui/sign-in.js';
import { growPrompt, promptBox, renderGenControls, showWritten } from './controls.js';
import { defaultModel, isKnown, loadModels, modeModels } from './models.js';
import { renumberRefs, startKey } from './refs.js';

// `prefill`: { mode, prompt, refs, model, aspect, resolution, duration, audio, at }, all optional;
// else it's as it was left, or as it was used last. `written`: the prompt was written for the user.
export async function openGen(prefill = {}) {
  if (!gen.settings) {
    try { gen.settings = await request('GET', '/api/settings'); } catch (err) { return toast(err.message); }
  }
  if (!gen.settings.openrouter.connected) return signInModal(() => openGen(prefill));
  showLinkInput(false);
  $('#dock').hidden = true;
  $('#gen').hidden = false;
  gen.at = prefill.at || null;
  if (prefill.mode && prefill.mode !== gen.mode) switchTo(prefill.mode);
  if (prefill.prompt) promptBox.value = prefill.prompt;
  if (prefill.refs) gen.refs = prefill.refs.slice();
  fillChoices(prefill);
  growPrompt();
  promptBox.focus();
  if (prefill.written) showWritten(); else promptBox.select();
  renderGenControls();
  await fillModels();
}

function switchTo(mode) {
  gen.kept[gen.mode] = { model: gen.model, aspect: gen.aspect };
  ({ model: gen.model = null, aspect: gen.aspect = null } = gen.kept[mode] || {});
  renumberRefs(() => { gen.mode = mode; });
  $('#gen-menu').hidden = true;
}

function fillChoices(prefill) {
  const video = gen.mode === 'video', last = video ? gen.settings.video || {} : gen.settings;
  gen.model = prefill.model || gen.model || last.model;
  gen.aspect = prefill.aspect || gen.aspect || last.aspect_ratio || (video ? '16:9' : '1:1');
  if (!video) return;
  gen.resolution = prefill.resolution || gen.resolution || last.resolution || '720p';
  gen.duration = prefill.duration || gen.duration || last.duration || 5;
  gen.audio = prefill.audio ?? gen.audio ?? last.audio ?? true;
  if (prefill.aspect) gen.frameKey = startKey();   // the shape asked for stays, whatever the first frame's is
}

async function fillModels() {
  const { mode } = gen, had = !!modeModels();
  try {
    if (!had) await loadModels(mode);
  } catch (err) {
    if (gen.mode !== mode) return;
    $('#gen-model .chip-label').textContent = 'Models unavailable';
    return toast(err.message);
  }
  if (gen.mode !== mode) return;
  const known = isKnown();
  if (!known) gen.model = defaultModel();
  if (!known || !had) renderGenControls();
}

export function closeGen() {
  $('#gen').hidden = true;
  $('#gen-menu').hidden = true;
  $('#dock').hidden = false;
  gen.at = null;
}

export function install() {
  $('#add-gen').onclick = () => openGen();
  $('#gen-close').onclick = closeGen;
  hooks.pageCleared.push(closeGen);
  hooks.signedOut.push(closeGen);
  hooks.locked.push((locked) => { if (locked) closeGen(); });
  hooks.unfinished.push(() => !$('#gen').hidden && (promptBox.value.trim() !== '' || gen.refs.length > 0));
}
