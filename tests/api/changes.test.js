const { test } = require('node:test'), { setup, wait, assert } = require('./helpers');
const t = setup({ name: 'changes' });
const since = async (rev) => {
  const b = await t.get('?since=' + rev);
  return { rev: b.rev, items: b.items.map((i) => i.text).sort().join(), removed: b.removed };
};

test('only what changed', async () => {
  const start = await t.get(''), [a, b] = [await t.text('a'), await t.text('b')];
  const first = await since(start.rev);
  assert.deepEqual([first.items, first.removed], ['a,b', []]);
  assert.deepEqual((await since(first.rev)).items, '');
  await t.patch('/items/' + b.id, { x: 77 }); await t.text('c');
  const second = await since(first.rev);
  assert.deepEqual([second.items, second.removed], ['b,c', []]);
  const gone = await t.delete('/items/' + a.id), third = await since(second.rev);
  assert.deepEqual([third.items, third.removed], ['', [a.id]]);
  await t.post('/items/restore', gone);
  const back = await since(first.rev);
  assert.deepEqual([back.items, back.removed], ['a,b,c', []]);
});

test('everything, if what it has is too old, from the future or of another board', async () => {
  for (const rev of [1, 9e15]) assert.deepEqual(await since(rev).then((s) => [s.items, s.removed]), ['a,b,c', undefined], String(rev));
  const { rev } = await t.get('');
  await t.post('/api/boards', { name: 'another' }); await t.text('z');
  assert.deepEqual(await since(rev).then((s) => [s.items, s.removed]), ['z', undefined]);
  await t.open('changes');
});

test('waiting answers as soon as something changes, also over MCP', async () => {
  for (const change of [() => t.text('d'), () => t.edit({ op: 'add_text', text: 'e' }), () => t.post('/pages', { name: 'p' })]) {
    const { rev } = await t.sync();
    let done = 0; const asked = t.sync('?wait=' + rev).then((r) => { done = Date.now(); return r; });
    await wait(150); assert.equal(done, 0, 'answered though nothing changed');
    await change(); const at = Date.now(), r = await asked;
    assert.ok(r.rev > rev && done - at < 500, `${done - at} ms`);
  }
  assert.ok((await t.sync('?wait=1')).rev > 1);
});

test('followed with `rev`, no change is missed, however many', async () => {
  const start = (await t.get('/changes')).rev, seen = [];
  const all = Promise.all(Array.from({ length: 6 }, async (_, w) => { for (let k = 0; k < 10; k++) await t.text(`w${w}k${k}`); }));
  let since = start, writing = true;
  all.then(() => { writing = false; });
  for (let last = false; !last;) {
    last = !writing;
    for (let more = true; more;) {
      const r = await t.get(`/changes?since=${since}&limit=7`);
      assert.ok(r.changes.every((c) => c.rev > since) && r.rev >= since);
      seen.push(...r.changes.map((c) => c.rev)); since = r.rev; more = r.changes.length === 7;
    }
  }
  assert.equal(seen.length, 60); assert.equal(new Set(seen).size, 60);
  assert.ok((await t.get('/changes?since=1')).known_from > 1, 'it says that older ones aren’t known');
  assert.equal((await t.get('/changes?limit=3')).changes.at(-1).rev, seen.at(-1), 'without `since`: the last ones');
});

test('a text rewritten in the board’s folder is news, and isn’t written over unseen', async () => {
  const me = await t.assistant(), fs = require('fs');
  const a = await t.text('as the assistant read it');
  await t.mcp('get_board', {}, me); await t.mcp('get_items', { items: [a.n] }, me);
  fs.writeFileSync(t.folder('changes', (await t.item(a.id)).file), 'rewritten in another program');
  // Found by looking through the folder, as it is most often: not by reading this text.
  let news = '';
  for (let n = 0; n < 60 && !news.includes('Since'); n++) { await t.sync(); news = await t.mcp('list_generations', {}, me); await wait(100); }
  assert.match(news, new RegExp(`- the \\w+ rewrote #${a.n} "rewritten in another program" in the board's folder`));
  const r = await t.tool('edit_board', { ops: [{ op: 'update', items: [a.n], text: 'over it' }] }, me);
  assert.ok(r.isError); assert.match(r.content[0].text, /changed by someone else.*rewritten in another program/s);
});

test('much at once on many pages is said in a line, and one thing on many pages too', async () => {
  const pages = Array.from({ length: 40 }, (_, n) => `Episode ${n + 1}`), me = await t.assistant();
  await t.edit(...pages.map((page) => ({ op: 'add_page', page })), { op: 'add_text', text: 'the title', to: { page: pages[0] } });
  const title = (await t.get('/items?page=Episode%201')).items[0];
  await t.edit(...pages.slice(1).map((page) => ({ op: 'show', items: [title.n], to: { page } })));
  const row = await t.mcp('get_items', { page: 'Episode 2' });
  assert.match(row, /"the title" \(also on Episode 1 #\d+, Episode 3 #\d+, Episode 4 #\d+ and 36 more\)/);
  await t.edit(...pages.map((page) => ({ op: 'add_text', text: `plate of ${page}`, to: { page } })));
  await t.mcp('get_board', {}, me);
  const { rev } = await t.get('/changes?limit=1');
  assert.match(await t.edit({ op: 'delete', items: { pattern: '^plate of' }, expect: 40 }), /deleted 40/);
  const news = await t.mcp('get_board', { since: rev }, me);
  assert.match(news, /deleted on many pages 40 items: #\d+ "plate of Episode \d+", .*, #\d+ .* and 7 more/);
});
