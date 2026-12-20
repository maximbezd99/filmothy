// Boards: creating, opening, renaming, deleting, and that nothing on them gets lost.
const { test } = require('node:test'), fs = require('fs'), { setup, file, png, assert } = require('./helpers');
const t = setup();

test('without an open board', async () => {
  assert.equal((await t.get('/api/state')).board, null);
  assert.deepEqual(await t.get('/api/boards'), []);
  for (const [m, u, b] of [['GET', '/api/board'], ['GET', '/api/items'], ['GET', '/api/items/x'], ['POST', '/api/texts', { text: 'a' }], ['POST', '/api/images', png(4, 4)], ['POST', '/api/pages', { name: 'a' }], ['POST', '/api/tags', { name: 'a' }],
    ['POST', '/api/zones', { tag: 'a', x: 0, y: 0, w: 50, h: 50 }], ['GET', '/api/generations'], ['DELETE', '/api/items/x']]) await t.refused(409, /no board is open/, m, u, b);
  await t.mcpRefused(/no board is open/, 'get_board');
  assert.equal((await t.post('/api/sync')).open, false);
});

test('create, open and list', async () => {
  const a = await t.post('/api/create', { name: '  First ' });
  assert.equal(a.name, 'First');
  assert.deepEqual(a.items, []);
  assert.deepEqual(a.pages.map((p) => p.name), ['Default']);
  assert.ok(fs.statSync(t.folder('First')).isDirectory());
  await t.text('one'); await t.upload(png(8, 4), 'name=a.png');
  await t.post('/api/create', { name: 'Second' });
  const list = await t.get('/api/boards');
  assert.deepEqual(Object.fromEntries(list.map((b) => [b.name, [b.count, b.open]])), { First: [2, false], Second: [0, true] });
  assert.deepEqual(list.find((b) => b.name === 'First').previews, ['images/a.png']);
  assert.equal((await t.post('/api/open', { name: 'first' })).name, 'First');   // (however it's written)
  assert.equal((await t.get('/api/board')).items.length, 2);
  await t.refused(404, /no board called "Nope"/, 'POST', '/api/open', { name: 'Nope' });
});

test('names that can’t be', async () => {
  for (const name of ['', '   ', '.hidden', '../out', 'a/b', 'a\\b', 'a:b', 'a\nb', 'x'.repeat(81)]) await t.refused(400, /name/, 'POST', '/api/create', { name });
  await t.refused(400, /already a board/, 'POST', '/api/create', { name: 'FIRST' });
  await t.refused(400, /already a board/, 'PATCH', '/api/boards/Second', { name: 'First' });
  await t.refused(404, /no board/, 'PATCH', '/api/boards/Nope', { name: 'Other' });
});

test('rename the open board: it stays open, with everything', async () => {
  const before = (await t.get('/api/board')).items;
  const b = await t.call('PATCH', '/api/boards/First', { name: 'Renamed – été' });
  assert.deepEqual([b.status, b.body.name, b.body.open, b.body.count], [200, 'Renamed – été', true, 2]);
  assert.deepEqual((await t.get('/api/board')).items, before);
  assert.ok(!fs.existsSync(t.folder('First')));
  await t.patch('/api/boards/' + encodeURIComponent('Renamed – été'), { name: 'First' });
});

test('everything is still there after a restart', async () => {
  const page = await t.post('/api/pages', { name: 'Other' });
  const tag = await t.post('/api/tags', { name: 'Mood', color: 'blue', skip: true });
  await t.post('/api/zones', { tag: 'Film', page: 'Other', x: 1, y: 2, w: 300, h: 400 });
  const a = await t.text('Zażółć\n\n“two” 🎬\n', { x: 1.5, y: -20, w: 250, font: 40, page: 'Other' });
  await t.patch('/api/items/' + a.id, { tags: [tag.id], priority: 'disabled' });
  const v = await t.upload(file('clip.webm'), 'name=clip.webm&caption=Waves');
  await t.post(`/api/items/${v.id}/poster`, file('still.jpg'));
  const pick = ({ name, items, tags, zones, pages }) => ({ name, items, tags, zones, pages });
  const before = pick(await t.get('/api/board'));
  await t.restart();
  const after = pick(await t.get('/api/board'));   // (the board that was open opens again)
  assert.deepEqual(after, before);
  assert.equal(after.items.find((i) => i.id === a.id).text, 'Zażółć\n\n“two” 🎬\n');
  assert.equal(after.items.find((i) => i.id === a.id).page, page.id);
});

test('a damaged board is refused and left as it is', async () => {
  fs.mkdirSync(t.folder('Broken'));
  const half = '{"version":1,"items":[{"id":"a","ki';
  fs.writeFileSync(t.folder('Broken', 'moodboard.json'), half);
  await t.refused(400, /moodboard\.json is not valid/, 'POST', '/api/open', { name: 'Broken' });
  assert.equal(fs.readFileSync(t.folder('Broken', 'moodboard.json'), 'utf8'), half);
  assert.equal((await t.get('/api/board')).name, 'First');
});

test('a folder with only pictures in it becomes a board', async () => {
  fs.mkdirSync(t.folder('Folder')); fs.writeFileSync(t.folder('Folder', 'my photo.png'), png(30, 20));
  const b = await t.post('/api/open', { name: 'Folder' });
  assert.deepEqual(b.items.map((i) => [i.kind, i.file, i.iw, i.ih]), [['image', 'images/my-photo.png', 30, 20]]);
});

test('delete: into .trash, and closed if it was open', async () => {
  await t.delete('/api/boards/Folder');
  assert.ok(fs.existsSync(t.folder('.trash', 'Folder', 'images', 'my-photo.png')));
  await t.refused(409, /no board/, 'GET', '/api/board');
  await t.post('/api/create', { name: 'Folder' }); await t.delete('/api/boards/Folder');
  assert.ok(fs.existsSync(t.folder('.trash', 'Folder 2')));   // (the first one isn't overwritten)
  await t.refused(404, /no board/, 'DELETE', '/api/boards/Folder');
  await t.refused(400, /name/, 'DELETE', '/api/boards/.trash');
  assert.ok(!(await t.get('/api/boards')).some((b) => b.name.startsWith('.')));
});

test('close: nothing is open, also after a restart', async () => {
  await t.post('/api/open', { name: 'First' }); await t.post('/api/close');
  await t.restart();
  assert.equal((await t.get('/api/state')).board, null);
});
