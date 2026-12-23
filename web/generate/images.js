import { updateEmpty } from '../board/draw.js';
import { showAdded } from '../board/edit.js';
import { request } from '../core/api.js';
import { state } from '../core/state.js';
import { ratio } from '../lib/models.js';
import { modelLabel } from './models.js';
import { jobPlaceholder } from './placeholders.js';
import { refInput } from './refs.js';

const WIDTH = 320;

export function generateImage(job) {
  const h = Math.round(WIDTH / (job.aspect ? ratio(job.aspect) : 1)), forBoard = state.board.path;
  const again = (at) => generateImage({ ...job, at });
  const { ph, x, y, failed } = jobPlaceholder(job, 'image', WIDTH, h, `Generating with ${modelLabel(job.model)}`, again);
  request('POST', '/api/images/generate', {
    prompt: job.prompt, model: job.model, aspect_ratio: job.aspect, references: (job.refs || []).map(refInput),
    x, y, w: WIDTH, page: state.currentPage,
  }).then((it) => {
    ph.remove();
    // If another board was opened meanwhile, it was saved to the one it was made for.
    if (state.board?.path === forBoard) showAdded(it, 'Generate image');
    updateEmpty();
  }).catch(failed);
}
