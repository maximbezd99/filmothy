// Tags, and zones: rectangles that tag what's in them.
const { test } = require('node:test'), { setup, assert } = require('./helpers');
const t = setup({ name: 'zones' });
const tagsOf = async (id) => (await t.item(id)).zone_tags ?? [];   // (left out if there are none)
const make = (text, x, y) => t.text(text, { x, y, w: 100 });
let film, zone, a, out;

test('tags', async () => {
  const one = await t.post('/api/tags', { name: ' Mood ', color: 'blue' });
  assert.deepEqual([one.name, one.color], ['Mood', 'blue']);
  assert.equal((await t.post('/api/tags', { name: 'mood', color: 'red' })).id, one.id);   // (the one that's there)
  await t.refused(400, /needs a name/, 'POST', '/api/tags', {});
  assert.equal((await t.call('POST', '/api/tags', { name: 'x', color: 'mauve' })).status, 422);
  assert.deepEqual((({ name, color, skip }) => [name, color, skip])(await t.patch('/api/tags/' + one.id, { name: 'Tone', skip: true })), ['Tone', 'blue', true]);
  const i = await t.text('tagged', { x: 9000, y: 0 });
  assert.deepEqual((await t.patch('/api/items/' + i.id, { tags: [one.id, one.id, 'nope'] })).tags, [one.id]);
  assert.deepEqual(await t.get('/api/items'), { items: [], left_out: 1 });   // (skipped, unless asked for)
  assert.deepEqual([await t.ids('tag=tone'), await t.ids('all=true'), await t.ids('untagged=true')], [[i.id], [i.id], []]);
  await t.refused(404, /no tag called "x"/, 'GET', '/api/items?tag=x');
  await t.refused(400, /not both/, 'GET', '/api/items?tag=tone&untagged=true');
  await t.delete('/api/tags/' + one.id);
  assert.deepEqual((await t.item(i.id)).tags ?? [], []);
  await t.refused(404, /no such tag/, 'DELETE', '/api/tags/' + one.id);
  await t.refused(404, /no such tag/, 'PATCH', '/api/tags/' + one.id, { name: 'x' });
  await t.delete('/api/items/' + i.id);
});

test('a zone tags what has its middle in it', async () => {
  a = await make('in', 10, 10); out = await make('out', 960, 10);
  zone = await t.post('/api/zones', { tag: 'Film', x: 0, y: 0, w: 1000, h: 400 }); film = zone.tag;
  assert.deepEqual([await tagsOf(a.id), await tagsOf(out.id), a.tags ?? []], [[film], [], []]);
  assert.deepEqual(await t.ids('tag=Film'), [a.id]);
  await t.patch('/api/items/' + a.id, { x: 2000 }); assert.deepEqual(await tagsOf(a.id), []);
  await t.patch('/api/items/' + a.id, { x: 10 }); assert.deepEqual(await tagsOf(a.id), [film]);
  await t.refused(400, /at least 20/, 'POST', '/api/zones', { tag: 'Film', x: 0, y: 0, w: 5, h: 50 });
  await t.refused(400, /needs a name/, 'POST', '/api/zones', { tag: ' ', x: 0, y: 0, w: 50, h: 50 });
  await t.refused(400, /no page/, 'POST', '/api/zones', { tag: 'Film', page: 'x', x: 0, y: 0, w: 50, h: 50 });
});

test('put into a zone: a free spot, not in a zone inside it', async () => {
  await t.post('/api/zones', { tag: 'Inner', x: 300, y: 0, w: 600, h: 400 });
  const seen = [];
  for (const n of ['one', 'two', 'three']) {
    const i = await t.text(n, { w: 100, zone: 'Film' });
    assert.ok(i.x >= 0 && i.y >= 0 && i.x + 100 <= 1000 && (i.x + 100 <= 300 || i.x >= 900), JSON.stringify(i));
    assert.deepEqual(await tagsOf(i.id), [film]);
    for (const o of [a, ...seen]) assert.ok(i.x >= o.x + 100 || o.x >= i.x + 100 || Math.abs(i.y - o.y) >= 37, n + ' covers ' + o.text);
    seen.push(i);
  }
  assert.deepEqual(await tagsOf((await t.patch('/api/items/' + out.id, { zone: 'Film' })).id), [film]);
  await t.refused(400, /no free spot/, 'POST', '/api/texts', { text: 'too wide', w: 2000, zone: 'Film' });
  await t.refused(400, /no zone "nope"/, 'POST', '/api/texts', { text: 'x', zone: 'nope' });
  for (const i of [...seen, out]) await t.delete('/api/items/' + i.id);
});

test('move a zone, with what’s in it or without', async () => {
  const b = await make('stays', 50, 200);
  await t.patch('/api/zones/' + zone.id, { x: 5000, items: [a.id] });
  assert.deepEqual([(await t.item(a.id)).x, (await t.item(b.id)).x, await tagsOf(a.id), await tagsOf(b.id)], [5010, 50, [film], []]);
  await t.patch('/api/zones/' + zone.id, { x: 0, y: 1000, move_items: true });
  assert.deepEqual([(await t.item(a.id)).x, (await t.item(a.id)).y], [10, 1010]);
  await t.patch('/api/zones/' + zone.id, { y: 0 });
  assert.equal((await t.item(a.id)).y, 1010);
  assert.deepEqual(await tagsOf(b.id), [film]);
  assert.equal((await t.patch('/api/zones/' + zone.id, { w: 1, tag: 'Takes' })).w, 20);
  await t.patch('/api/zones/' + zone.id, { w: 1000, tag: 'Film' });
  await t.refused(404, /no such zone/, 'PATCH', '/api/zones/nope', { x: 1 });
});

test('delete a zone and put it back; a tag takes its zones with it', async () => {
  await t.delete('/api/zones/' + zone.id);
  await t.refused(404, /no such zone/, 'DELETE', '/api/zones/' + zone.id);
  const again = { id: zone.id, tag: film, x: 0, y: 0, w: 1000, h: 400 };
  assert.equal((await t.post('/api/zones', again)).id, zone.id);
  await t.refused(400, /still there/, 'POST', '/api/zones', again);
  await t.restart();
  assert.equal((await t.get('/api/board')).zones.length, 2);
  await t.delete('/api/tags/' + film);
  assert.equal((await t.get('/api/board')).zones.length, 1);
});
