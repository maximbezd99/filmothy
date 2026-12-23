import { addPasted } from '../board/add.js';
import { viewCenter } from '../core/screen.js';
import { gen } from '../core/state.js';
import { $, toast } from '../ui/dom.js';
import { growPrompt, promptBox } from './controls.js';
import { generateImage } from './images.js';
import { mentionKey } from './mention.js';
import { aspectsFor, modelInfo } from './models.js';
import { closeGen } from './panel.js';
import { refsProblem } from './refs.js';
import { generateVideo } from './videos.js';

function submit(e) {
  e.preventDefault();
  const prompt = promptBox.value.trim(), { model } = gen;
  if (!prompt) return promptBox.focus();
  if (!model) return toast('Choose a model first');
  const aspect = aspectsFor(model).length ? gen.aspect : null;
  const job = { prompt, model, aspect, refs: gen.refs.slice(), at: gen.at || viewCenter() };
  if (gen.mode === 'video') {
    const problem = modelInfo(model) ? refsProblem() : 'The models are still loading';
    if (problem) return toast(problem);
    generateVideo({ ...job, resolution: gen.resolution, duration: gen.duration, audio: gen.audio });
  } else generateImage(job);
  gen.refs = [];
  closeGen();
}

function onKey(e) {
  if (mentionKey(e)) return;
  if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
    e.preventDefault();
    $('#gen').requestSubmit();
  } else if (e.key === 'Escape') {
    e.preventDefault();
    closeGen();
  }
}

export function install() {
  promptBox.addEventListener('input', growPrompt);
  promptBox.addEventListener('keydown', onKey);
  promptBox.addEventListener('paste', addPasted);
  $('#gen').onsubmit = submit;
}
