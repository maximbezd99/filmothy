import { recordAdded, restoreItem } from '../board/edit.js';
import { api, atWidth, fileUrl, onBoard } from '../core/api.js';
import { onPage, state } from '../core/state.js';
import { fileStem, words } from '../lib/item.js';
import { $, toast } from '../ui/dom.js';
import { openTrash } from '../ui/trash.js';
import { pageName } from './pages.js';

const ICONS = { image: 'image', video: 'video', text: 'type', audio: 'music', timeline: 'film', character: 'person' };

function pictureOf(it) {
  const url = it.kind === 'image' ? it.url : it.poster && fileUrl(it.poster);
  return url && atWidth(url, 480);
}

async function restore(entry) {
  if (state.locked) return toast('Unlock to make changes', 1600);
  const it = await restoreItem(entry);
  recordAdded(it, 'Restore');
  toast(onPage(it) ? 'Restored' : `Restored on “${pageName(it.page)}”`);
}

async function erase() {
  if (state.locked) return toast('Unlock to make changes', 1600);
  await api('DELETE', onBoard('/trash'));
}

const openItems = () => openTrash({
  noun: 'item',
  none: 'Nothing was deleted from this board lately.',
  load: () => api('GET', onBoard('/trash')),
  show: ({ item }) => ({ picture: pictureOf(item), icon: ICONS[item.kind], title: words(item).trim() || fileStem(item.file) }),
  restore,
  erase,
});

export function install() {
  $('#trash-btn').onclick = openItems;
}
