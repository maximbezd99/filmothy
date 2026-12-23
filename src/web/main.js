// The page starts here. Each part is a module that does nothing when it's loaded; this installs
// them (their buttons, keys and hooks) in a fixed order, which is the order their listeners and
// hooks run in, then opens the board or the home page.

import * as add from './board/add.js';
import { audio } from './board/audio.js';
import { queueDraw } from './board/draw.js';
import { installRemoveTool, installWordTools } from './board/edit.js';
import { image } from './board/images.js';
import * as keys from './board/keys.js';
import { kinds } from './board/kinds.js';
import * as lock from './board/lock.js';
import { showBoard } from './board/open.js';
import * as pointer from './board/pointer.js';
import * as select from './board/select.js';
import { syncLoop } from './board/sync.js';
import { text } from './board/text.js';
import * as undoButtons from './board/undo-buttons.js';
import * as video from './board/video.js';
import * as view from './board/view.js';
import * as zooming from './board/zooming.js';
import * as character from './character/item.js';
import { api } from './core/api.js';
import { state } from './core/state.js';
import { exposeHandle } from './debug.js';
import * as details from './generate/details.js';
import * as form from './generate/form.js';
import * as history from './generate/history.js';
import * as jobs from './generate/jobs.js';
import * as mention from './generate/mention.js';
import * as modelMenu from './generate/model-menu.js';
import * as panel from './generate/panel.js';
import * as placeholders from './generate/placeholders.js';
import * as refRow from './generate/ref-row.js';
import { installAsReference, installInVideo } from './generate/use.js';
import * as videoOptions from './generate/video-options.js';
import { scene, startScene } from './gpu/scene.js';
import * as connect from './home/connect.js';
import * as home from './home/home.js';
import * as boardsTrash from './home/trash.js';
import * as chips from './organize/chips.js';
import * as move from './organize/move.js';
import * as pageMenu from './organize/page-menu.js';
import * as references from './organize/references.js';
import * as search from './organize/search.js';
import * as tagMenu from './organize/tag-menu.js';
import * as trash from './organize/trash.js';
import * as zones from './organize/zones.js';
import * as timeline from './timeline/item.js';
import { el } from './ui/dom.js';
import { fillIcons } from './ui/icons.js';
import * as popover from './ui/popover.js';

Object.assign(kinds, {
  text, image, audio,
  video: video.video,
  timeline: { build: timeline.buildTimeline, update: timeline.updateTimeline },
  character: character.character,
  making: placeholders.making,
});

fillIcons();
// the home page, and the board itself
home.install();
connect.install();
boardsTrash.install();
select.install();
pointer.install();
zooming.install();
view.install();
lock.install();
add.install();
modelMenu.install();
panel.install();
form.install();
keys.install();
lock.setLocked(lock.lockedAtStart());
undoButtons.install();
popover.install();
// what an item's toolbar has, from left to right, and what else plugs into the board
installWordTools();
tagMenu.install();
chips.install();
details.install();
installAsReference();
move.install();
video.install();
installInVideo();
history.install();
refRow.install();
mention.install();
pageMenu.install();
references.install();
trash.install();
videoOptions.install();
jobs.install();
placeholders.install();
zones.install();
timeline.install();
character.install();
installRemoveTool();
const sceneReady = startScene(queueDraw).catch((err) => console.error('The graphics card can’t be used:', err));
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
    document.body.textContent = 'Couldn’t reach Filmothy. Is the app still running? (' + err.message + ')';
  }
}

// The board is drawn through WebGPU, and by nothing else.
function sayNoGpu() {
  const box = el('div', 'no-gpu');
  const why = window.isSecureContext
    ? 'It needs WebGPU, which this browser doesn’t have or has turned off. Chrome and Edge have it from version 113, '
      + 'Safari from version 26.'
    : `It needs WebGPU, which browsers only allow on https:// addresses and on localhost. This one is ${location.origin}. `
      + `With Tailscale, “tailscale serve --bg ${location.port || 80}” on the computer it runs on gives it an https:// address.`;
  box.append(el('h1', '', 'Filmothy can’t draw here'), el('p', '', why));
  document.body.replaceChildren(box);
}
