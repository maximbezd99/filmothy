import { wholeBoard } from '../board/pages.js';
import { toast } from '../ui/dom.js';
import { refFromItem } from './refs.js';

// What its i-th image `r` was for. (The first videos were made without noting it.)
export const recordRole = (g, r, i) => ({ first_frame: 'start', last_frame: 'end', reference: 'ref' })[r.role]
  || (g.media === 'video' ? ['start', 'end'][i] : 'ref');

// -> what openGen takes, and how many of its images are `missing`: no longer on the board, so
// they're left out, of the prompt too.
export async function remake(g) {
  const { refs, missing, numbers } = await refsOf(g);
  let { prompt } = g;
  if (missing) {
    prompt = prompt.replace(/@image(\d+)( ?)/gi, (all, k, space) => (
      numbers[k] == null ? all : numbers[k] ? `@Image${numbers[k]}${space}` : ''
    ));
    toast(`${missing === 1 ? 'One image is' : missing + ' images are'} no longer on the board, so left out`, 5000);
  }
  return {
    mode: g.media || 'image', prompt, refs, missing, model: g.model, aspect: g.aspect_ratio || undefined,
    resolution: g.resolution, duration: g.seconds, audio: g.audio,
  };
}

// `numbers`: a reference's old number -> its new one (0: gone).
async function refsOf(g) {
  const list = g.references || [], refs = [], numbers = [null];
  if (!list.length) return { refs, missing: 0, numbers };
  const { items } = await wholeBoard().catch((err) => { toast(err.message); throw err; });
  const byId = new Map(items.map((i) => [i.id, i]));
  let n = 0;
  list.forEach((r, i) => {
    const it = byId.get(r.item), role = recordRole(g, r, i);
    if (it) refs.push({ ...refFromItem(it), role });
    if (role === 'ref') numbers.push(it ? ++n : 0);
  });
  return { refs, missing: list.length - refs.length, numbers };
}
