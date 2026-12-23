// What a character's card and its window share.

import { state } from '../core/state.js';
import { copyText, el, toast } from '../ui/dom.js';
import { change, viewOf } from './edit.js';

const STYLES = { photorealism: 'Photo', anime: 'Anime' };
export const styleName = (style) => STYLES[style];

export function unlocked() {
  if (state.locked) toast('Unlock to make changes', 1600);
  return !state.locked;
}

export function styleSwitch(id, style, done) {
  const box = el('div', 'chr-styles', { role: 'group', ariaLabel: 'Style' });
  box.append(...Object.keys(STYLES).map((value) => el('button', value === style ? 'on' : '', {
    type: 'button', textContent: STYLES[value], ariaPressed: String(value === style),
    onclick: async () => {
      if (value !== style && unlocked() && await change(id, { style: value }, 'Character style')) done?.();
    },
  })));
  return box;
}

export async function copyPrompt(id) {
  try {
    await copyText((await viewOf(id)).prompt);
    toast('Prompt copied', 1600);
  } catch (err) { toast(err.message); }
}
