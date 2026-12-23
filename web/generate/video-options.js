import { hooks } from '../core/hooks.js';
import { gen } from '../core/state.js';
import { usd } from '../lib/format.js';
import { perSecond, ratio, videoRateHint } from '../lib/models.js';
import { $, el } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { renderGenControls } from './controls.js';
import { aspectsFor, modelInfo } from './models.js';
import { openGen } from './panel.js';
import { startKey, withRole } from './refs.js';

const SOUND_HINTS = { optional: 'With or without sound', always: 'This model always adds sound', never: 'This model makes silent videos' };

const modes = { image: $('#gen-mode-image'), video: $('#gen-mode-video') };
const options = $('#gen-opts');

// In US dollars: { rate: per second, total }, or null: unknown.
function costOf(m) {
  const p = m.prices.find((x) => x.resolution === gen.resolution);
  if (!p || !gen.duration) return null;
  const refs = withRole('ref').length, frames = gen.refs.length - refs, silent = m.audio === 'optional' && !gen.audio;
  const rate = (refs && p.per_second_references) || (silent ? p.per_second_silent ?? p.per_second : p.per_second);
  return { rate, total: rate * gen.duration + m.per_frame * frames + m.per_reference * refs };
}

const lengthsFor = (m) => (m.reference_seconds && withRole('ref').length ? [m.reference_seconds] : m.durations);
const sizesFor = (m) => (withRole('ref').length && m.max_references ? m.reference_resolutions : m.resolutions);

// Every model makes other lengths and sizes: as close as it can to what was chosen.
function fitChoices(m) {
  const sizes = sizesFor(m), lengths = lengthsFor(m), want = gen.duration || 5;
  if (!sizes.includes(gen.resolution)) gen.resolution = sizes.includes('720p') ? '720p' : sizes[0];
  gen.duration = lengths.reduce((best, d) => (Math.abs(d - want) < Math.abs(best - want) ? d : best), lengths[0]);
}

function choice(title, values, value, label, set) {
  const s = el('select', 'chip gen-select', { title, disabled: values.length < 2, onchange: () => { set(s.value); renderGenControls(); } });
  for (const v of values) s.append(el('option', '', { textContent: label(v), value: v, selected: v === value }));
  return s;
}

function soundButton(m) {
  const on = m.audio === 'always' || (m.audio === 'optional' && gen.audio);
  const b = el('button', 'chip gen-sound' + (on ? ' on' : ''), {
    type: 'button', innerHTML: icon(on ? 'sound' : 'mute', 15), disabled: m.audio !== 'optional', title: SOUND_HINTS[m.audio],
    onclick: () => { gen.audio = !gen.audio; renderGenControls(); },
  });
  b.append(el('span', '', on ? 'Sound' : 'No sound'));
  return b;
}

function showCost(m) {
  const cost = costOf(m), price = $('#gen-model .chip-price');
  const total = cost ? `About ${usd(cost.total)} for this video (${gen.duration} s)` : '';
  price.textContent = cost ? perSecond(cost.rate) : '';
  price.title = cost ? `${total}. ${videoRateHint(m)}` : 'Price unknown';
  $('#gen-go').title = total;
}

// A new start frame gives the video its shape.
function matchFrame() {
  const r = withRole('start')[0], key = startKey();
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

function render() {
  const video = gen.mode === 'video', m = modelInfo(gen.model), shapes = $('#gen-aspects');
  for (const [mode, b] of Object.entries(modes)) {
    b.classList.toggle('on', mode === gen.mode);
    b.setAttribute('aria-pressed', mode === gen.mode);
  }
  options.hidden = !video;
  // The shapes are among the video's choices, or in the bottom row for images.
  if (!video) { $('#gen-go').title = ''; $('#gen .gen-row .grow').before(shapes); return; }
  if (!m) return options.replaceChildren(shapes);
  fitChoices(m);
  const lengths = lengthsFor(m), hint = lengths.length < 2 ? 'With references, this model only makes this length' : 'Length';
  options.replaceChildren(
    shapes,
    choice(hint, lengths, gen.duration, (d) => `${d} s`, (v) => { gen.duration = +v; }),
    choice('Resolution', sizesFor(m), gen.resolution, (r) => r, (v) => { gen.resolution = v; }),
    soundButton(m),
  );
  showCost(m);
  matchFrame();
}

export function install() {
  for (const [mode, b] of Object.entries(modes)) {
    b.innerHTML = icon(mode, 17);
    b.onclick = () => { if (gen.mode !== mode) openGen({ mode, at: gen.at }); };
  }
  hooks.genControls.push(render);
}
