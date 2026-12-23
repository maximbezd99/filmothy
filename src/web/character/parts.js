// What a character's card and its window share.

import { state } from '../core/state.js';
import { copyText, toast } from '../ui/dom.js';
import { viewOf } from './edit.js';

export function unlocked() {
  if (state.locked) toast('Unlock to make changes', 1600);
  return !state.locked;
}

export async function copyPrompt(id) {
  try {
    await copyText((await viewOf(id)).prompt);
    toast('Prompt copied', 1600);
  } catch (err) { toast(err.message); }
}
