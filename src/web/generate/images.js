import { onBoard, request } from '../core/api.js';
import { ratio } from '../lib/models.js';
import { start } from './jobs.js';
import { refInput } from './refs.js';

const WIDTH = 320;

// `job.w`: how wide; `job.title`: what its placeholder says instead of the prompt.
export function generateImage(job) {
  const w = job.w || WIDTH, h = Math.round(w / (job.aspect ? ratio(job.aspect) : 1));
  return start(job, 'image', w, h, (place) => request('POST', onBoard('/images/generate'), {
    prompt: job.prompt, model: job.model, aspect_ratio: job.aspect, references: (job.refs || []).map(refInput),
    title: job.title, wait: false, ...place,
  }));
}
