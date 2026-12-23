const { test } = require('node:test'), fs = require('fs'), { setup, file, png, assert } = require('./helpers');
const t = setup();
const ID = /^[b-z][b-z2-9]{5}$/, idIn = (...folder) => fs.readFileSync(t.folder(...folder, '.filmothy-id'), 'utf8').trim();

test('a board that isn’t there', async () => {
  assert.deepEqual(await t.get('/api/boards'), []);
  const { rev, ...state } = await t.get('/api/state');
  assert.deepEqual([state.boards, state.trashed, 'board' in state], [[], 0, false]);
  const asked = [
    ['GET', ''], ['GET', '/items'], ['GET', '/items/x'], ['DELETE', '/items/x'], ['GET', '/generations'],
    ['POST', '/texts', { text: 'a' }], ['POST', '/images', png(4, 4)], ['POST', '/pages', { name: 'a' }],
    ['POST', '/tags', { name: 'a' }], ['POST', '/zones', { tag: 'a', x: 0, y: 0, w: 50, h: 50 }],
  ];
  t.board = 'k3f9x2';
  for (const [m, u, b] of asked) await t.refused(404, /there's no board with the id "k3f9x2" \(there are no boards yet\)/, m, u, b);
  await t.mcpRefused(/there's no board with the id "k3f9x2"/, 'get_board');
  assert.equal((await t.sync()).name, undefined);
  assert.deepEqual(await t.get('/api/boards'), []);
});

test('create and list', async () => {
  const a = await t.post('/api/boards', { name: '  First ' });
  assert.equal(a.name, 'First');
  assert.match(a.id, ID);
  assert.deepEqual(a.items, []);
  assert.deepEqual(a.pages.map((p) => p.name), ['Default']);
  assert.ok(fs.statSync(t.folder('First')).isDirectory());
  await t.text('one'); await t.upload(png(8, 4), 'name=a.png');
  await t.post('/api/boards', { name: 'Second' });
  const list = await t.get('/api/boards');
  assert.deepEqual(Object.fromEntries(list.map((b) => [b.name, [b.count, b.open]])), { First: [2, false], Second: [0, false] });
  assert.deepEqual(list.find((b) => b.name === 'First').previews, ['images/a.png']);
  assert.equal((await t.open('First')).items.length, 2);
});

test('names that can’t be', async () => {
  for (const name of ['', '   ', '.hidden', '../out', 'a/b', 'a\\b', 'a:b', 'a\nb', 'x'.repeat(81)]) {
    await t.refused(400, /name/, 'POST', '/api/boards', { name });
  }
  await t.refused(400, /already a board/, 'POST', '/api/boards', { name: 'FIRST' });
  await t.refused(400, /already a board/, 'PATCH', '/api/boards/' + await t.id('Second'), { name: 'First' });
  await t.refused(404, /no board/, 'PATCH', '/api/boards/nope', { name: 'Other' });
});

test('said by name, or by an id there isn’t: the answer has the right one', async () => {
  const first = await t.id('First');
  await t.refused(404, new RegExp(`by id, not by name: "First" is ${first}`), 'GET', '/api/boards/First/items');
  await t.refused(404, new RegExp(`by id, not by name: "First" is ${first}`), 'POST', '/api/boards/first/texts', { text: 'lost' });
  await t.mcpRefused(new RegExp(`by id, not by name: "First" is ${first}`), 'edit_board', { board: 'First', ops: [{ op: 'add_text', text: 'lost' }] });
  await t.refused(404, new RegExp(`no board with the id "zzzzzz" \\(there are: .*${first} "First"`), 'GET', '/api/boards/zzzzzz');
  const names = ['Harbour', 'Harbour 2', 'Old town', 'Snow', 'Station', 'Forest', 'Rooftop', 'Kitchen'];
  for (const name of names) await t.post('/api/boards', { name });
  await t.mcpRefused(/no board with the id "Harbor" \(some of the 10 there are: \w{6} "Harbour", \w{6} "Harbour 2",/, 'get_board', { board: 'Harbor' });
  for (const name of names) await t.delete('/api/boards/' + await t.id(name));
  assert.equal((await t.get('/api/boards')).length, 2);
  assert.equal((await t.open('First')).items.length, 2);
});

test('renamed: its id stays, and every address with it', async () => {
  const before = await t.open('First'), { rev } = await t.sync();
  const waits = t.sync('?wait=' + rev), b = await t.patch('', { name: 'Renamed – été' });
  assert.deepEqual([b.id, b.name, b.count], [before.id, 'Renamed – été', 2]);
  assert.ok(!fs.existsSync(t.folder('First')));
  assert.equal((await waits).name, 'Renamed – été', 'a page that shows it hears of it');
  const now = await t.get('');
  assert.deepEqual([now.id, now.name, now.items], [before.id, 'Renamed – été', before.items]);
  for (const i of now.items.filter((i) => i.file)) assert.equal((await t.call('GET', i.url)).status, 200);
  assert.match(await t.mcp('get_board'), new RegExp(`^Board ${b.id} "Renamed – été": 2 items`));
  await t.patch('', { name: 'first' }); await t.patch('', { name: 'First' });
  assert.equal((await t.open('First')).id, before.id);
});

test('an id stays with its board: started again, moved by another program, deleted and restored', async () => {
  const { id } = await t.open('First'), same = async (name) => assert.deepEqual([(await t.get('')).name, await t.id(name)], [name, id]);
  await t.restart(); await same('First');
  fs.renameSync(t.folder('First'), t.folder('Moved')); await same('Moved');
  const text = await t.text('after the move');
  assert.ok(fs.existsSync(t.folder('Moved', text.file)) && !fs.existsSync(t.folder('First')));
  await t.delete('/items/' + text.id);
  fs.renameSync(t.folder('Moved'), t.folder('First')); await same('First');
  await t.delete('');
  await t.refused(404, new RegExp(`the board ${id} "First" was deleted \\(it's in the trash`), 'GET', '');
  assert.deepEqual((await t.get('/api/trash/boards')).map((b) => [b.id, b.name]).filter((b) => b[1] === 'First'), [[id, 'First']]);
  assert.equal((await t.post('/api/trash/boards/restore', { board: id })).id, id); await same('First');
});

test('no two boards have the same id: a copy gets its own, and a folder that has none, or no good one', async () => {
  const { id } = await t.open('First'), copy = (from, to) => fs.cpSync(t.folder(from), t.folder(to), { recursive: true, preserveTimestamps: true });
  copy('First', 'A copy'); assert.equal(idIn('A copy'), id);
  assert.equal(await t.id('First'), id);
  const second = await t.id('A copy'); assert.match(second, ID); assert.notEqual(second, id);
  await t.stop(); copy('First', 'Another copy'); await t.start();
  assert.deepEqual([await t.id('First'), await t.id('A copy')], [id, second], 'the one that had it keeps it, also if the app wasn’t running');
  assert.equal((await t.open('Another copy')).items.length, 2);
  await t.text('only here'); assert.equal((await t.open('First')).items.length, 2);
  for (const bad of ['', 'First', '123456', id + 'x']) {
    fs.writeFileSync(t.folder('A copy', '.filmothy-id'), bad);
    const given = await t.id('A copy'); assert.match(given, ID); assert.equal(idIn('A copy'), given);
    assert.equal((await t.open('A copy')).items.length, 2);
  }
  // A copy made just before the board is deleted doesn't stand in for it.
  await t.open('A copy'); const kept = t.board;
  copy('A copy', 'Stands in'); await t.delete('');
  await t.refused(404, /"A copy" was deleted/, 'POST', '/texts', { text: 'lost' });
  assert.notEqual(await t.id('Stands in'), kept);
  assert.equal((await t.post('/api/trash/boards/restore', { board: kept })).id, kept);
  for (const name of ['A copy', 'Another copy', 'Stands in']) await t.delete('/api/boards/' + await t.id(name));
  await t.open('First');
});

test('everything is still there after a restart', async () => {
  const page = await t.post('/pages', { name: 'Other' });
  const tag = await t.post('/tags', { name: 'Mood', color: 'blue', skip: true });
  await t.post('/zones', { tag: 'Film', page: 'Other', x: 1, y: 2, w: 300, h: 400 });
  const a = await t.text('Zażółć\n\n“two” 🎬\n', { x: 1.5, y: -20, w: 250, font: 40, page: 'Other' });
  await t.patch('/items/' + a.id, { tags: [tag.id], priority: 'disabled' });
  const v = await t.upload(file('clip.mp4'), 'name=clip.mp4&caption=Waves');
  assert.ok((await t.looked(v.id)).poster);
  const pick = ({ name, items, tags, zones, pages }) => ({ name, items, tags, zones, pages });
  const before = pick(await t.get(''));
  await t.restart();
  const after = pick(await t.get(''));
  assert.deepEqual(after, before);
  assert.equal(after.items.find((i) => i.id === a.id).text, 'Zażółć\n\n“two” 🎬\n');
  assert.equal(after.items.find((i) => i.id === a.id).page, page.id);
});

test('a damaged board is refused and left as it is', async () => {
  fs.mkdirSync(t.folder('Broken'));
  const half = '{"version":1,"items":[{"id":"a","ki';
  fs.writeFileSync(t.folder('Broken', 'filmothy.json'), half);
  await t.refused(422, /filmothy\.json is not valid/, 'GET', '/api/boards/' + await t.id('Broken'));
  assert.equal(fs.readFileSync(t.folder('Broken', 'filmothy.json'), 'utf8'), half);
  assert.equal((await t.get('')).name, 'First');
});

test('a folder with only pictures in it becomes a board', async () => {
  fs.mkdirSync(t.folder('Folder')); fs.writeFileSync(t.folder('Folder', 'my photo.png'), png(30, 20));
  const b = await t.open('Folder');
  assert.deepEqual(b.items.map((i) => [i.kind, i.file, i.iw, i.ih]), [['image', 'images/my-photo.png', 30, 20]]);
});

test('delete: into .trash', async () => {
  await t.delete('');
  assert.ok(fs.existsSync(t.folder('.trash', 'Folder', 'images', 'my-photo.png')));
  await t.refused(404, /"Folder" was deleted/, 'GET', '');
  assert.equal((await t.sync()).name, undefined, 'a page that shows it hears it’s gone');
  await t.post('/api/boards', { name: 'Folder' }); await t.delete('');
  assert.ok(fs.existsSync(t.folder('.trash', 'Folder 2')));
  await t.refused(404, /was deleted/, 'DELETE', '');
  await t.refused(404, /no board/, 'DELETE', '/api/boards/.trash');
  assert.ok(!(await t.get('/api/boards')).some((b) => b.name.startsWith('.')));
});

test('a linked folder is a board by its own name', { skip: process.platform === 'win32' }, async () => {
  const at = t.folder('..', 'elsewhere'); fs.mkdirSync(at); fs.symlinkSync(at, t.folder('Linked'));
  const { name } = await t.open('Linked'), text = await t.text('through the link');
  assert.equal(name, 'Linked');
  assert.ok(fs.existsSync(at + '/' + text.file));
  assert.deepEqual((await t.get('')).items.map((i) => i.id), [text.id]);
  assert.match(await t.mcp('get_board'), /^Board \w+ "Linked": 1 item/);
  await t.restart(); assert.equal(await t.id('Linked'), t.board);
  // A link to another board is that board.
  fs.symlinkSync(t.folder('First'), t.folder('A link')); const first = await t.id('First');
  assert.deepEqual((await t.get('/api/boards')).map((b) => b.name).filter((n) => ['A link', 'First', 'Linked'].includes(n)).sort(), ['First', 'Linked']);
  await t.restart(); assert.equal(await t.id('First'), first);
  fs.unlinkSync(t.folder('A link'));
});

test('more boards at once than are kept in memory: each keeps its own, with its numbers and what can be undone', async () => {
  const ids = [], revs = {};
  for (let n = 0; n < 24; n++) ids.push((await t.post('/api/boards', { name: `Many ${n}` })).id);
  for (const round of [1, 2, 3]) await Promise.all(ids.map(async (board) => {
    const said = await t.mcp('edit_board', { board, ops: [{ op: 'add_text', text: `${board}, round ${round}` }] });
    assert.equal(t.number(said), round);
    revs[board] = +/"rev":(\d+)/.exec(said)[1];
  }));
  for (const board of ids) {
    const { items } = await t.get('/api/boards/' + board);
    assert.deepEqual(items.map((i) => i.text).sort(), [1, 2, 3].map((round) => `${board}, round ${round}`));
    await t.mcp('edit_board', { board, ops: [{ op: 'undo', rev: revs[board] }] });
    assert.equal((await t.get(`/api/boards/${board}/items`)).items.length, 2);
  }
});
