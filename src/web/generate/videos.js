import { onBoard, request } from '../core/api.js';
import { ratio } from '../lib/models.js';
import { start } from './jobs.js';
import { modelInfo } from './models.js';
import { refInput } from './refs.js';

const WIDTH = 400;

export function generateVideo(job) {
  const w = job.w || WIDTH, h = Math.round(w / ratio(job.aspect || '16:9'));
  const images = (role) => job.refs.filter((r) => (r.role || 'ref') === role).map(refInput);
  return start(job, 'video', w, h, (place) => request('POST', onBoard('/videos/generate'), {
    prompt: job.prompt, model: job.model, aspect_ratio: job.aspect, resolution: job.resolution, duration: job.duration,
    audio: modelInfo(job.model)?.audio === 'optional' ? job.audio : undefined,
    first_frame: images('start')[0], last_frame: images('end')[0], references: images('ref'), ...place,
  }));
}
