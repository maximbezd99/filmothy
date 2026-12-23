import { el } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import * as popover from '../ui/popover.js';
import { promptBox } from './controls.js';
import { MIX, ROLES, ROLE_HINTS } from './refs.js';

// What is this image for in the video? `others`: the rest of its images; `choose(role)`.
export function roleMenu(anchor, { current, others, roles = Object.keys(ROLES) }, choose) {
  const has = { frame: others.some((r) => (r.role || 'ref') !== 'ref'), ref: others.some((r) => (r.role || 'ref') === 'ref') };
  popover.open(anchor, { cls: 'lb-pop ref-menu' }, (root) => {
    for (const role of roles) {
      const disabled = role !== current && (role === 'ref' ? has.frame : has.ref);
      const b = el('button', 'ref-opt', {
        type: 'button', disabled,
        onclick: () => { popover.close(); if (role !== current) choose(role); promptBox.focus(); },
      });
      const text = el('span', 'ref-opt-text', role === 'ref' ? 'Reference' : `${ROLES[role]} frame`);
      text.append(el('small', '', disabled ? MIX : ROLE_HINTS[role]));
      b.append(text, el('i', 'lb-check', { innerHTML: role === current ? icon('check', 16) : '' }));
      root.append(b);
    }
  });
}
