// For talking with an assistant about the board: it's told what the user has in front of them ("this one"),
// and an item's toolbar has the number the assistant calls it by.

import { hooks } from '../core/hooks.js';
import { state } from '../core/state.js';
import { copyText, toast } from '../ui/dom.js';
import { toolBtn } from './select.js';

const REST = 400;   // ms without a change before it's told

function inSight() {
  const { x, y, s } = state.view, { width, height } = state.vpRect;
  const [left, top, w, h] = [-x / s, -y / s, width / s, height / s].map(Math.round);
  return { x: left, y: top, w, h };
}

// As POST /api/sync takes it.
export function screenNow() {
  const screen = { hidden: document.hidden, focused: document.hasFocus() };
  if (!state.board) return screen;
  Object.assign(screen, { board: state.board.id, page: state.currentPage, view: inSight(), selected: state.selectedId, writing: !!state.editing });
  for (const f of hooks.screen) f(screen);
  return screen;
}

// `tell(screen)`: the server is to know, once what's shown has stayed the same for a moment.
export function followScreen(tell) {
  let last = '', told = '';
  setInterval(() => {
    const now = screenNow(), key = JSON.stringify(now), rests = key === last;
    last = key;
    if (!rests || key === told) return;
    told = key;
    tell(now).catch((err) => { told = ''; console.debug('Telling what’s shown:', err); });
  }, REST);
}

function numberTool(inner, it) {
  const name = '#' + it.n;
  inner.append(toolBtn(name, 'What assistants call it. Click to copy', () => { copyText(name); toast(`Copied ${name}`); }, 'number'));
}

export function install() {
  hooks.itemTools.push(numberTool);
}
