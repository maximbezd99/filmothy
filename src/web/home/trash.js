import { api } from '../core/api.js';
import { plural } from '../lib/format.js';
import { $, toast } from '../ui/dom.js';
import { openTrash } from '../ui/trash.js';

const pictureUrl = (b) => '/preview?' + new URLSearchParams({ board: b.folder, trashed: true, file: b.previews[0], w: 480 });

const openBoards = () => openTrash({
  noun: 'board',
  none: 'No deleted boards.',
  load: () => api('GET', '/api/trash/boards'),
  show: (b) => ({ picture: b.previews.length ? pictureUrl(b) : null, icon: 'image', title: b.name, about: plural(b.count, 'item') }),
  restore: async ({ folder }) => {
    const { name } = await api('POST', '/api/trash/boards/restore', { folder });
    toast(`Restored “${name}”`);
  },
  erase: () => api('DELETE', '/api/trash/boards'),
});

export function install() {
  $('#boards-trash-btn').onclick = openBoards;
}
