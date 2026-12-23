import { hooks } from '../core/hooks.js';
import { gen } from '../core/state.js';
import { priceHint, priceLabel, ratio } from '../lib/models.js';
import { $, el } from '../ui/dom.js';
import { aspectsFor, modeModels, modelInfo, modelLabel } from './models.js';

export const promptBox = $('#gen-prompt');

export function growPrompt() {
  promptBox.style.height = 'auto';
  promptBox.style.height = Math.min(promptBox.scrollHeight, 180) + 'px';
}

// The prompt is there to be read, not typed over: from its start, and coming in with a little colour.
export function showWritten() {
  promptBox.setSelectionRange(0, 0);
  promptBox.scrollTop = 0;
  promptBox.classList.remove('written');
  void promptBox.offsetWidth;   // so that it starts again
  promptBox.classList.add('written');
  promptBox.onanimationend = (e) => { if (e.animationName === 'gen-tint') promptBox.classList.remove('written'); };
}

// Show the choices in `gen`, after making them fit the chosen model.
export function renderGenControls() {
  const m = modelInfo(gen.model), allowed = aspectsFor(gen.model), price = $('#gen-model .chip-price');
  $('#gen-model').title = gen.model ? `Model: ${gen.model}` : 'Choose a model';
  $('#gen-model .chip-label').textContent = modeModels() ? modelLabel(gen.model) : 'Loading models…';
  price.textContent = m?.price ? priceLabel(m.price) : '';
  price.title = m && !m.video ? priceHint(m.price) : '';
  if (allowed.length && !allowed.includes(gen.aspect)) gen.aspect = gen.mode === 'image' && allowed.includes('1:1') ? '1:1' : allowed[0];
  for (const f of hooks.genControls) f();
  $('#gen-aspects').replaceChildren(...allowed.map(aspectButton));
  renderKey(gen.settings?.openrouter);
}

function aspectButton(a) {
  const b = el('button', 'aspect' + (a === gen.aspect ? ' on' : ''), {
    type: 'button', title: a, onclick: () => { gen.aspect = a; renderGenControls(); promptBox.focus(); },
  });
  const r = ratio(a), shape = el('i');
  shape.style.width = Math.round(r >= 1 ? 16 : 16 * r) + 'px';
  shape.style.height = Math.round(r >= 1 ? 16 / r : 16) + 'px';
  b.append(shape);
  return b;
}

function renderKey(s) {
  $('#gen-key-hint').textContent = s && !s.connected ? 'OpenRouter isn’t connected'
    : s?.from_env ? 'Key from OPENROUTER_API_KEY' : `OpenRouter key ${s?.hint || ''}`;
  $('#gen-key').hidden = !!s?.from_env;
  $('#gen-key').textContent = s?.connected ? 'Change key' : 'Sign in';
}
