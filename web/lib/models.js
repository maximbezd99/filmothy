// What OpenRouter's models are called and what they cost, written for people. Pure:
// nothing here touches the page.

import { usd } from './format.js';

// "16:9" -> 1.78
export const ratio = (a) => { const [w, h] = a.split(':').map(Number); return w / h; };

// "Google: Nano Banana 2 (Gemini 3.1 Flash Image)" -> ["Nano Banana 2 (Gemini 3.1 Flash Image)", "Google"]
export function splitName(m) {
  const i = m.name.indexOf(': ');
  return i > 0 ? [m.name.slice(i + 2), m.name.slice(0, i)] : [m.name || m.id, m.id.split('/')[0]];
}
// "Nano Banana 2 (Gemini 3.1 Flash Image)" -> ["Nano Banana 2", "Gemini 3.1 Flash Image"]
export function nameParts(name) {
  const m = name.match(/^(.*?)\s*\((.+)\)$/);
  return m ? [m[1], m[2]] : [name, ''];
}

// "$0.04", "≈ $0.077", "from $0.011"
export function priceLabel(p) {
  if (!p) return '';
  const n = p.per_image;
  const amount = n === 0 ? 'Free' : '$' + (n >= 1 ? n.toFixed(2) : String(Number(n.toPrecision(2))).replace(/^0(?=\.)/, '0'));
  return (p.varies ? 'from ' : p.estimated ? '≈ ' : '') + amount;
}
export function priceHint(p) {
  if (!p) return 'Price unknown';
  const per = { token: 'per output token', megapixel: 'per megapixel', image: 'per image', request: 'per image' }[p.unit] || 'per ' + p.unit;
  if (p.varies) return `Price depends on size and quality; ${priceLabel(p).replace('from ', '')} for the smallest`;
  if (p.estimated) return `Billed ${per} ($${p.unit_cost}): about ${priceLabel(p).replace('≈ ', '')} for a typical 1-megapixel image`;
  return `${priceLabel(p)} per image`;
}

// ---------- video models ----------

export const perSecond = (n) => `${usd(n)}/s`;

// Model menu: the price of a second at 720p (or the lowest the model has).
export function videoRateLabel(m) {
  const p = m.prices.find((x) => x.resolution === '720p') || m.prices[0];
  return p ? perSecond(p.per_second) : '';
}
export const videoRateHint = (m) => m.prices.length
  ? 'Per second of video: ' + m.prices.map((p) => `${p.resolution} ${usd(p.per_second)}${p.per_second_silent != null ? ` (${usd(p.per_second_silent)} without sound)` : ''}`).join(', ')
  : 'Price unknown';
export const videoModelHint = (m) => (m.description ? m.description + '\n\n' : '') + [
  `${m.durations[0]}–${m.durations[m.durations.length - 1]} seconds`, m.resolutions.join(', '), m.aspect_ratios.join(', '),
  [m.first_frame && 'start frame', m.last_frame && 'end frame', m.max_references && `up to ${m.max_references} references`].filter(Boolean).join(', '),
  { optional: 'sound on or off', always: 'always with sound', never: 'no sound' }[m.audio],
].join(' · ');
