// The page starts here. Each part of it is a module that does nothing when it's
// loaded; this installs them (their buttons, keys and hooks) in a fixed order, which
// is the order their listeners and hooks run in, then opens the board or the home page.

import * as add from './board/add.js';
import * as keys from './board/keys.js';
import * as lock from './board/lock.js';
import { showBoard } from './board/open.js';
import * as pointer from './board/pointer.js';
import { syncLoop } from './board/sync.js';
import * as video from './board/video.js';
import * as view from './board/view.js';
import { api } from './core/api.js';
import { state } from './core/state.js';
import * as undo from './core/undo.js';
import { exposeHandle } from './debug.js';
import * as history from './generate/history.js';
import * as menu from './generate/menu.js';
import * as panel from './generate/panel.js';
import * as refs from './generate/refs.js';
import * as videoGen from './generate/video.js';
import { scene, startScene } from './gpu/scene.js';
import * as connect from './home/connect.js';
import * as home from './home/home.js';
import * as pages from './organize/pages.js';
import * as search from './organize/search.js';
import * as tags from './organize/tags.js';
import * as timeline from './timeline/item.js';
import * as zones from './organize/zones.js';
import { el } from './ui/dom.js';
import { fillIcons } from './ui/icons.js';
import * as popover from './ui/popover.js';

fillIcons();
// the home page, and the board itself
home.install();
connect.install();
view.install();
lock.install();
pointer.install();
add.install();
menu.install();
panel.install();
keys.install();
lock.setLocked(lock.lockedAtStart());
// what plugs into the board
undo.install();
popover.install();
tags.install();
history.install();
refs.install();
pages.install();
video.install();
videoGen.install();
zones.install();
timeline.install();
const sceneReady = startScene();
search.install();

// Everything is installed, the page is all there, and the graphics card is ready (or isn't there).
const ready = new Promise((ok) => {
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', ok, { once: true });
  else ok();
}).then(() => sceneReady);

ready.then(() => { if (scene) syncLoop(); });
ready.then(start);
exposeHandle(ready);

async function start() {
  if (!scene) return sayNoGpu();
  try {
    const st = await api('GET', '/api/state');
    state.home = st.home || '';
    if (st.board) showBoard(st.board);
    else home.showHome();
  } catch (err) {
    document.body.textContent = 'Couldn’t reach Moodboard. Is the app still running? (' + err.message + ')';
  }
}

// The board is drawn through WebGPU, and by nothing else.
function sayNoGpu() {
  const box = el('div', 'no-gpu');
  box.append(el('h1', '', 'Moodboard can’t draw here'), el('p', '', window.isSecureContext
    ? 'It needs WebGPU, which this browser doesn’t have or has turned off. Chrome and Edge have it from version 113, Safari from version 26.'
    : 'It needs WebGPU, which browsers only allow on https:// addresses and on localhost. This one is ' + location.origin + '. With Tailscale, “tailscale serve --bg ' + (location.port || 80) + '” on the computer it runs on gives it an https:// address.'));
  document.body.replaceChildren(box);
}
