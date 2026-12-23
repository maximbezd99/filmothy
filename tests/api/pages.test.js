const { test } = require('node:test'), fs = require('fs'), { setup, png, assert } = require('./helpers');
const t = setup({ name: 'pages' });
let second, third, a, c;

test('add and rename pages', async () => {
  second = (await t.post('/pages', { name: ' Second ' })).id; third = (await t.post('/pages', { name: 'Third' })).id;
  assert.deepEqual((await t.get('')).pages.map((p) => p.name), ['Default', 'Second', 'Third']);
  await t.refused(400, /needs a name/, 'POST', '/pages', { name: ' ' });
  await t.refused(400, /already a page/, 'POST', '/pages', { name: 'second' });
  await t.refused(400, /already a page/, 'PATCH', '/pages/' + third, { name: 'Second' });
  assert.equal((await t.patch('/pages/Third', { name: 'THIRD' })).name, 'THIRD');
  await t.patch('/pages/' + third, { name: 'Third' });
  await t.refused(404, /no page called/, 'PATCH', '/pages/nope', { name: 'x' });
});

test('show an item on another page: its own place, the rest shared', async () => {
  a = await t.text('hello', { x: 5, y: 6 });
  c = await t.post(`/items/${a.id}/show`, { page: 'second' });
  assert.ok(c.file === a.file && c.id !== a.id && c.page === second);
  assert.deepEqual([c.original.id, c.also_on.map((p) => p.id), (await t.item(a.id)).original ?? null], [a.id, [a.id], null]);
  await t.patch('/items/' + c.id, { x: 900, w: 50, caption: 'both', priority: 'disabled', text: 'new' });
  const now = await t.item(a.id);
  assert.deepEqual([now.x, now.w, now.caption, now.priority, now.text], [5, a.w, 'both', 'disabled', 'new']);
  assert.equal((await t.get('/api/boards'))[0].count, 1);
});

test('once per page, however it gets there', async () => {
  for (const [id, page] of [[a.id, 'Second'], [c.id, 'Second'], [a.id, 'Default']]) {
    await t.refused(400, /already on/, 'POST', `/items/${id}/show`, { page });
  }
  await t.refused(400, /already on the page/, 'PATCH', '/items/' + a.id, { page: 'Second' });
  await t.refused(400, /no page called/, 'POST', `/items/${a.id}/show`, { page: 'Nope' });
  await t.refused(404, /no item \"nope\"/, 'POST', '/items/nope/show', { page: 'Third' });
});

test('only the original moves to other pages', async () => {
  await t.refused(400, /reference can't be moved/, 'PATCH', '/items/' + c.id, { page: 'Third' });
  assert.equal((await t.patch('/items/' + a.id, { page: 'Third' })).page, third);
  assert.deepEqual((await t.item(c.id)).original, { page: third, id: a.id });
  await t.patch('/items/' + a.id, { page: 'Default' });
});

test('the file goes with the last one, and undo brings both back', async () => {
  const first = await t.delete('/items/' + a.id);
  assert.ok(!first.trashed && fs.existsSync(t.folder('pages', a.file)));
  assert.equal((await t.item(c.id)).original ?? null, null);   // it took over
  await t.patch('/items/' + c.id, { caption: 'later' });
  const last = await t.delete('/items/' + c.id);
  assert.ok(last.trashed && !fs.existsSync(t.folder('pages', a.file)));
  await t.refused(404, /file is missing/, 'POST', '/items/restore', { item: first.item });
  await t.post('/items/restore', last);
  const back = await t.post('/items/restore', { item: first.item });
  assert.deepEqual([back.caption, back.x], ['later', 5]);
  assert.equal((await t.item(c.id)).original.id, a.id);
});

test('list by page', async () => {
  const p = await t.upload(png(5, 5), 'name=p.png&page=Third');
  assert.deepEqual(await t.ids('page=third'), [p.id]);
  assert.deepEqual(await t.ids('page=' + second), [c.id]);
  await t.refused(404, /no page called "x" on the board pages \(pages: Default, Second, Third\)/, 'GET', '/items?page=x');
});

test('delete a page: only what’s on it, and never the last', async () => {
  await t.post(`/items/${a.id}/show`, { page: third });
  await t.post('/zones', { tag: 'Z', page: 'Second', x: 0, y: 0, w: 50, h: 50 });
  assert.equal((await t.delete('/pages/Second')).removed_items, 1);
  const b = await t.get('');
  assert.ok(b.items.length === 3 && b.zones.length === 0 && fs.existsSync(t.folder('pages', a.file)));
  await t.delete('/pages/Default');
  assert.equal((await t.item((await t.ids('page=Third')).at(-1))).text, 'new');
  await t.refused(400, /at least one page/, 'DELETE', '/pages/Third');
  await t.refused(404, /no page called/, 'DELETE', '/pages/Default');
});
