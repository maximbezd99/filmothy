// A ring around the search button that fills while pictures and texts are being made searchable.

import { api, onBoard, sleep } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { state } from '../core/state.js';
import { $, isMac } from '../ui/dom.js';

const RING = '<svg class="search-ring" viewBox="0 0 36 36" aria-hidden="true"><circle class="track" cx="18" cy="18" r="16.5"/>'
  + '<circle class="arc" cx="18" cy="18" r="16.5" pathLength="100"/></svg>';
const STARTS_WITHIN = 2000;   // ms: the board says it changed a moment before what's new is counted

const button = $('#search-btn');
const KEYS = isMac ? '⌘F' : 'Ctrl+F';

function show(d) {
  const on = d.to_go > 0, all = d.sent + d.to_go;
  button.classList.toggle('indexing', on);
  button.querySelector('.arc').style.strokeDasharray = `${Math.max(2, on ? d.sent / all * 100 : 100)} 100`;
  button.title = on ? `Getting the board ready to search: ${d.sent} of ${all} pictures and texts (${KEYS})` : `Search (${KEYS})`;
  return on;
}

let following = false;
async function follow(grace, told) {
  if (following) return;
  following = true;
  const until = Date.now() + grace;
  try {
    while (state.board) {
      const d = await api('GET', onBoard('/search'));
      if (!show(d) && Date.now() >= until) break;
      told(d);
      await sleep(1000);
    }
  } catch (err) { console.debug('Following the search index:', err); }
  following = false;
}

// `told(d)`: how far it got (GET /api/boards/{board}/search).
export function install(told) {
  button.insertAdjacentHTML('beforeend', RING);
  button.title = `Search (${KEYS})`;
  let seenRev = null;
  hooks.synced.push((r) => {
    if (!state.board) return;
    const changed = seenRev !== null && r.rev !== seenRev;
    seenRev = r.rev;
    if (r.indexing || changed) follow(changed ? STARTS_WITHIN : 0, told);
  });
}
