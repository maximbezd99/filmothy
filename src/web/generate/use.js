import { toolBtn } from '../board/select.js';
import { hooks } from '../core/hooks.js';
import { besideItem } from '../core/space.js';
import { gen, state } from '../core/state.js';
import { $ } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { openGen } from './panel.js';
import { addRefs, refFromItem } from './refs.js';
import { roleMenu } from './role-menu.js';

function asReference(id) {
  const it = state.items.get(id);
  if (!it) return;
  const refs = gen.refs.some((r) => r.item === id) ? gen.refs : [...gen.refs, { ...refFromItem(it), role: 'ref' }];
  openGen({ mode: 'image', refs, at: besideItem(id) || undefined });
}

async function inVideo(id, role) {
  const it = state.items.get(id);
  if (!it) return;
  await openGen({ mode: 'video', at: besideItem(id) || undefined });
  if (gen.mode === 'video' && !$('#gen').hidden) addRefs([refFromItem(it)], role);
}

export function installAsReference() {
  hooks.itemTools.push((inner, { id, kind }) => {
    if (kind === 'image') inner.append(toolBtn(icon('paperclip', 17), 'Use as reference for a new image', () => asReference(id)));
  });
}

export function installInVideo() {
  hooks.itemTools.push((inner, { id, kind }) => {
    if (kind !== 'image') return;
    const b = toolBtn(icon('video', 17), 'Use in a video…', () => {
      roleMenu(b, { others: gen.mode === 'video' ? gen.refs : [] }, (role) => inVideo(id, role));
    });
    inner.append(b);
  });
}
