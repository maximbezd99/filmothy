const { test } = require('node:test'), fs = require('fs'), { setup, file, png, wait, assert } = require('./helpers');
const t = setup({ name: 'b' });

const DAY = 86400, now = () => Date.now() / 1000;
const items = () => t.get('/api/trash/items'), boards = () => t.get('/api/trash/boards');
const files = (...at) => fs.readdirSync(t.folder(...at)).filter((n) => !n.startsWith('.')).sort();
const plain = ({ url, ...i }) => i;

// While the app is stopped: what's in this trash was deleted `days` ago. `names`: only these.
function age(days, at, names) {
  const f = t.folder(...at, '.trash', '.deleted.json'), all = JSON.parse(fs.readFileSync(f));
  for (const g of all) if (!names || names.includes(g.name)) g.at = Math.floor(now() - days * DAY);
  fs.writeFileSync(f, JSON.stringify(all));
}
async function until(what, said) {
  for (let i = 0; i < 100; i++) { if (await what()) return; await wait(50); }
  assert.fail(said + ', after 5 s');
}

test('deleted items are listed, the latest first, and can be seen', async () => {
  const text = await t.text('some words', { x: 5, y: 6 }), image = await t.upload(png(9, 9, 40), 'name=pic.png&caption=c&x=7&y=8');
  const video = await t.looked((await t.upload(file('clip.mp4'), 'name=clip.mp4')).id);
  assert.deepEqual(await items(), []);
  for (const i of [text, image, video]) await t.delete('/api/items/' + i.id);
  const gone = await items();
  assert.deepEqual(gone.map((g) => g.item.id), [video.id, image.id, text.id]);
  assert.equal(gone[2].item.text, 'some words');
  assert.deepEqual((await t.call('GET', gone[1].item.url)).body, png(9, 9, 40));
  assert.equal((await t.call('GET', '/files/' + gone[0].item.poster)).status, 200);
  for (const g of gone) { assert.ok(Math.abs(g.at - now()) < 5); assert.equal(g.until - g.at, 7 * DAY); }
  await t.restart();
  assert.deepEqual(await items(), gone);
  for (const [n, was] of [video, image, text].entries()) assert.deepEqual(plain(await t.post('/api/items/restore', gone[n])), plain(was));
  assert.deepEqual(await items(), []);
  assert.deepEqual(files('b', '.trash'), []);
});

test('files in the trash that nothing is known of are kept for a week from now', async () => {
  fs.writeFileSync(t.folder('b', '.trash', 'old.png'), png(30, 20)); fs.writeFileSync(t.folder('b', '.trash', 'old.md'), 'an old note');
  fs.writeFileSync(t.folder('b', '.trash', 'what.xyz'), 'not the board’s');
  fs.utimesSync(t.folder('b', '.trash', 'old.png'), 1e9, 1e9);
  const gone = await items();
  assert.deepEqual(gone.map((g) => [g.item.kind, g.item.file, g.item.iw]).sort(), [['image', 'images/old.png', 30], ['text', 'texts/old.md', undefined]]);
  for (const g of gone) assert.ok(Math.abs(g.at - now()) < 5);
  const back = await t.post('/api/items/restore', gone.find((g) => g.item.kind === 'text'));
  assert.equal(back.text, 'an old note');
  assert.deepEqual(files('b', '.trash'), ['old.png', 'what.xyz']);
});

test('after a week they’re erased, with their stills and smaller copies; what’s left keeps its own', async () => {
  const wide = await t.upload(png(1500, 20), 'name=wide.png'), kept = await t.text('kept a day more');
  const old = await t.looked((await t.upload(file('clip.mp4'), 'name=same.mp4')).id);
  await t.call('GET', wide.url + '&w=480');
  const small = files('b', '.thumbs', '480');
  for (const i of [wide, kept, old]) await t.delete('/api/items/' + i.id);
  // The same name, so its stills are in the same folder.
  const next = await t.looked((await t.upload(file('shots.mp4'), 'name=same.mp4')).id);
  assert.equal(next.file, old.file);
  const other = await t.looked((await t.upload(file('clip.mp4'), 'name=other.mp4')).id);
  await t.delete('/api/items/' + other.id);
  const stills = (v) => [v.poster, ...v.frames.map((f) => f.file)].map((f) => t.folder('b', f));
  assert.ok(stills(other).every((f) => fs.existsSync(f)));
  await t.stop();
  age(7.01, ['b']); age(6.9, ['b'], ['kept-a-day-more.md']);
  await t.start();
  assert.deepEqual((await items()).map((g) => g.item.id), [kept.id]);
  assert.deepEqual(files('b', '.trash'), ['kept-a-day-more.md', 'what.xyz']);
  assert.ok(small.length === 1 && !files('b', '.thumbs', '480').includes(small[0]));
  assert.ok(stills(other).every((f) => !fs.existsSync(f)));
  assert.ok(stills(next).every((f) => fs.existsSync(f)));
  await t.refused(404, /no longer in \.trash/, 'POST', '/api/items/restore', { item: wide, trashed: '.trash/wide.png' });
});

test('an erased file’s name, used again, doesn’t bring back the wrong thing', async () => {
  const one = await t.upload(png(5, 5, 1), 'name=twice.png'), gone = await t.delete('/api/items/' + one.id);
  fs.rmSync(t.folder('b', gone.trashed));
  const two = await t.upload(png(5, 5, 2), 'name=twice.png');
  assert.equal((await t.delete('/api/items/' + two.id)).trashed, gone.trashed);
  await t.refused(404, /no longer in \.trash/, 'POST', '/api/items/restore', { item: gone.item, trashed: gone.trashed });
});

test('deleted boards: listed with their pictures, and put back whole', async () => {
  await t.post('/api/create', { name: 'Film' });
  await t.upload(png(8, 4, 9), 'name=a.png'); await t.text('one');
  const before = (await t.get('/api/board')).items;
  await t.delete('/api/boards/Film');
  const [film, ...others] = await boards();
  assert.deepEqual([film.name, film.folder, film.count, film.previews, others], ['Film', 'Film', 2, ['images/a.png'], []]);
  assert.equal(film.until - film.at, 7 * DAY);
  assert.equal((await t.get('/api/state')).trashed, 1);
  assert.deepEqual((await t.call('GET', '/preview?trashed=true&board=Film&file=images/a.png')).body, png(8, 4, 9));
  await t.post('/api/create', { name: 'film' });
  assert.equal((await t.post('/api/trash/boards/restore', { folder: 'Film' })).name, 'Film 2');
  assert.deepEqual((await t.post('/api/open', { name: 'Film 2' })).items, before);
  assert.deepEqual(await boards(), []);
  for (const folder of ['Film', '', '..', '../b']) assert.ok([400, 404].includes((await t.call('POST', '/api/trash/boards/restore', { folder })).status));
});

test('emptied: all of it is erased at once, and nothing else', async () => {
  await t.post('/api/create', { name: 'Full' });
  const video = await t.looked((await t.upload(file('clip.mp4'), 'name=v.mp4')).id), kept = await t.text('stays');
  const text = await t.text('goes'), gone = await t.delete('/api/items/' + text.id);
  await t.delete('/api/items/' + video.id);
  fs.writeFileSync(t.folder('Full', '.trash', 'what.xyz'), 'not the board’s');
  assert.equal((await items()).length, 2);
  const { rev } = await t.post('/api/sync');
  await t.delete('/api/trash/items');
  assert.ok((await t.post('/api/sync')).rev > rev, 'open pages hear of it');
  assert.deepEqual([await items(), files('Full', '.trash')], [[], ['what.xyz']]);
  assert.ok(video.frames.every((f) => !fs.existsSync(t.folder('Full', f.file))));
  assert.deepEqual((await t.get('/api/board')).items.map((i) => i.id), [kept.id]);
  await t.refused(404, /no longer in \.trash/, 'POST', '/api/items/restore', { item: gone.item, trashed: gone.trashed });
  await t.delete('/api/trash/items');

  await t.delete('/api/boards/Full');
  fs.mkdirSync(t.folder('.trash', 'mine'));
  assert.equal((await boards()).length, 1);
  await t.refused(409, /no board is open/, 'DELETE', '/api/trash/items');
  await t.delete('/api/trash/boards');
  assert.deepEqual([await boards(), files('.trash')], [[], ['mine']]);
  fs.rmdirSync(t.folder('.trash', 'mine'));
  await t.post('/api/open', { name: 'Film 2' });
});

test('after a week boards are erased, and what’s in the trash of those not open', async () => {
  const text = await t.text('in a closed board'); await t.delete('/api/items/' + text.id);
  for (const name of ['Old', 'Newer']) { await t.post('/api/create', { name }); await t.delete('/api/boards/' + name); }
  fs.mkdirSync(t.folder('.trash', 'not a board'));
  await t.post('/api/open', { name: 'b' });
  await t.stop();
  age(8, ['Film 2']); age(8, [], ['Old']);
  await t.start();
  await until(() => !files('Film 2', '.trash').length, 'the closed board’s item is still there');
  assert.deepEqual((await boards()).map((b) => b.name), ['Newer']);
  assert.deepEqual(files('.trash'), ['Newer', 'not a board']);
  assert.equal((await t.get('/api/board')).name, 'b');
  assert.equal((await t.post('/api/open', { name: 'Film 2' })).items.length, 2);
});

test('what can’t be put in the trash stays on the board as it was', async () => {
  await t.post('/api/create', { name: 'stuck' });
  const text = await t.text('kept', { x: 11, y: 12, caption: 'mine' });
  fs.rmSync(t.folder('stuck', '.trash'), { recursive: true, force: true }); fs.writeFileSync(t.folder('stuck', '.trash'), 'not a folder');
  await t.refused(400, /./, 'DELETE', '/api/items/' + text.id);
  assert.deepEqual(await t.item(text.id), text);
  fs.rmSync(t.folder('stuck', '.trash'));
  await t.delete('/api/items/' + text.id);
});
