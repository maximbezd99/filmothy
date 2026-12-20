// How open pages keep up: told at once that something changed, and sent only what did.
const { test } = require('node:test'), { setup, wait, assert } = require('./helpers');
const t = setup({ name: 'changes' });
const since = async (rev) => { const b = await t.get('/api/board?since=' + rev); return { rev: b.rev, items: b.items.map((i) => i.text).sort().join(), removed: b.removed }; };

test('only what changed', async () => {
  const start = await t.get('/api/board'), [a, b] = [await t.text('a'), await t.text('b')];
  const first = await since(start.rev);
  assert.deepEqual([first.items, first.removed], ['a,b', []]);
  assert.deepEqual((await since(first.rev)).items, '');
  await t.patch('/api/items/' + b.id, { x: 77 }); await t.text('c');
  const second = await since(first.rev);
  assert.deepEqual([second.items, second.removed], ['b,c', []]);
  const gone = await t.delete('/api/items/' + a.id), third = await since(second.rev);
  assert.deepEqual([third.items, third.removed], ['', [a.id]]);
  await t.post('/api/items/restore', gone);
  const back = await since(first.rev);
  assert.deepEqual([back.items, back.removed], ['a,b,c', []]);
});

test('everything, if what it has is too old, from the future or of another board', async () => {
  for (const rev of [1, 9e15]) assert.deepEqual(await since(rev).then((s) => [s.items, s.removed]), ['a,b,c', undefined], String(rev));
  const { rev } = await t.get('/api/board');
  await t.post('/api/create', { name: 'another' }); await t.text('z');
  assert.deepEqual(await since(rev).then((s) => [s.items, s.removed]), ['z', undefined]);
  await t.post('/api/open', { name: 'changes' });
});

test('waiting answers as soon as something changes, also over MCP', async () => {
  for (const change of [() => t.text('d'), () => t.mcp('add_text', { text: 'e' }), () => t.post('/api/pages', { name: 'p' })]) {
    const { rev } = await t.post('/api/sync');
    let done = 0; const asked = t.post('/api/sync?wait=' + rev).then((r) => { done = Date.now(); return r; });
    await wait(150); assert.equal(done, 0, 'answered though nothing changed');
    await change(); const at = Date.now(), r = await asked;
    assert.ok(r.rev > rev && done - at < 500, `${done - at} ms`);
  }
  assert.ok((await t.post('/api/sync?wait=1')).rev > 1);   // (already changed: at once)
});
