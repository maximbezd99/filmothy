// Assistants among people: several boards worked on at once, texts rewritten while they work, and calls that take long.
const http = require('http');
const { test, before, after } = require('node:test');
const { setup, file, png, wait, assert } = require('./helpers');
const t = setup({ name: 'Film', patienceMs: 1500 });

/// Files that take their time: /300 comes after 300 ms.
let files, link;
before(async () => {
  files = http.createServer((q, r) => setTimeout(() => { r.writeHead(200, { 'content-type': 'image/png' }); r.end(png(30, 50)); }, +q.url.slice(1)));
  await new Promise((ok) => files.listen(0, '127.0.0.1', ok));
  link = (ms) => `http://127.0.0.1:${files.address().port}/${ms}`;
});
after(() => files.close());

const said = (r) => r.content.filter((c) => c.type === 'text').map((c) => c.text).join('\n');
const edit = (me, ...ops) => t.tool('edit_board', { ops }, me);
const add = (text) => ({ op: 'add_text', text, to: { page: 'Default' } });
const fine = (r) => assert.ok(!r.isError, said(r));
const revision = (r) => +/"rev":(\d+)/.exec(said(r))[1];
const refused = (r, about) => { assert.ok(r.isError, said(r)); assert.match(said(r), about); };
const on = async (board) => { await t.open(board); return (await t.get('/items?limit=1000')).items; };
const open = (name) => t.open(name);
const until = async (what) => { for (let n = 0; n < 100; n++) { if (await what()) return; await wait(50); } assert.fail('it never came'); };
/// One that has looked at the board Film.
const assistant = async () => { await open('Film'); const me = await t.assistant(); await t.mcp('get_board', {}, me); return me; };

let film, own;
before(async () => { own = (await t.post('/api/boards', { name: 'Private' })).id; await open('Film'); film = t.board; });

test('one works on two boards, and two on one: each edit lands on the board it names', async () => {
  const [me, other] = [await assistant(), await assistant()], on = (board) => ({ board, ops: [add(`for ${board}`)] });
  await Promise.all(Array.from({ length: 20 }, (_, n) => t.mcp('edit_board', on(n % 2 ? film : own), n % 3 ? me : other)));
  for (const board of [film, own]) {
    const { items } = await t.get('/api/boards/' + board);
    assert.deepEqual(items.map((i) => i.text), Array(10).fill(`for ${board}`));
    assert.deepEqual(items.map((i) => i.n).sort((a, b) => a - b), Array.from({ length: 10 }, (_, n) => n + 1));
    await t.mcp('edit_board', { board, ops: [{ op: 'delete', items: { text: 'for' }, expect: 10 }] });
  }
});

test('what others changed is told with what’s said about that board, and only once', async () => {
  const me = await assistant();
  await t.mcp('get_board', { board: own }, me);
  await open('Private'); await t.text('a secret');
  await open('Film'); await t.text('a word');
  assert.doesNotMatch(await t.mcp('list_boards', {}, me), /Since/);
  const one = await t.mcp('list_generations', { board: film }, me), two = await t.mcp('list_generations', { board: own }, me);
  assert.match(one, /- the user added .*"a word"/); assert.doesNotMatch(one, /secret/);
  assert.match(two, /- the user added .*"a secret"/); assert.doesNotMatch(two, /a word/);
  assert.doesNotMatch(await t.mcp('list_generations', { board: film }, me), /Since/);
  for (const board of [film, own]) await t.mcp('edit_board', { board, ops: [{ op: 'delete', items: { text: 'a' }, expect: 1 }] });
});

test('what takes long lands on its board, whatever is done on others meanwhile', async () => {
  const me = await assistant();
  const adding = t.tool('add_media', { files: [{ src: link(400), caption: 'for Film' }], to: { page: 'Default' } }, me);
  const making = t.tool('generate_image', { images: [{ prompt: 'SLOW400 a harbour', caption: 'made for Film' }], to: { page: 'Default' } }, me);
  await wait(150); await open('Private');
  await t.mcp('edit_board', { ops: [add('for Private')] }, me);
  assert.ok(!(await adding).isError && !(await making).isError);
  assert.deepEqual((await on('Private')).map((i) => i.text), ['for Private']);
  assert.deepEqual((await on('Film')).map((i) => i.caption).sort(), ['for Film', 'made for Film']);
});

test('renamed while it’s worked on: it goes on, and what it has read counts', async () => {
  await t.post('/api/boards', { name: 'Draft' });
  const me = await t.assistant(), n = t.number(said(await edit(me, add('one'))));
  await t.patch('', { name: 'Final' });
  const rev = revision(await edit(me, { op: 'update', items: [n], text: 'one, after' }));
  // Another by the name it had is another board.
  const { id } = await t.post('/api/boards', { name: 'Draft' }); await t.text('not yours');
  await open('Final');
  await t.patch('/api/boards/' + id, { name: 'Aside' }); await t.patch('', { name: 'Draft' }); await t.patch('/api/boards/' + id, { name: 'Final' });
  fine(await edit(me, { op: 'undo', rev }));
  assert.equal((await t.item(n)).text, 'one');
  fine(await edit(me, { op: 'delete', items: [n] }));
  assert.deepEqual([(await on('Draft')).length, (await on('Final')).map((i) => i.text)], [0, ['not yours']]);
});

test('a text others changed isn’t written over until it’s been shown', async () => {
  const me = await assistant(), notes = [];
  for (let n = 0; n < 12; n++) notes.push((await t.text(`note ${n}`, { x: 0, y: 1000 + n * 100 })).n);
  await t.mcp('get_items', { items: notes }, me);
  for (const n of notes) await t.patch('/items/' + n, { text: `${n}, as the user wants it` });
  const news = await t.mcp('search_assets', {}, me);
  for (const n of notes) assert.match(news, new RegExp(`#${n}\\b`), 'each is named, if only by its number');
  const write = (n) => edit(me, { op: 'update', items: [n], text: 'by the assistant' });
  refused(await write(notes[7]), new RegExp(`text of #${notes[7]} was, or may have been, changed by someone else.*${notes[7]}, as the user wants it`, 's'));
  assert.ok(!(await write(notes[7])).isError, 'it knows it now');
  await t.mcp('get_items', { items: [notes[8]] }, me);
  fine(await write(notes[8]));
  refused(await write(notes[9]), /changed by someone else/);
  await t.mcp('get_items', { page: 'Default', from: 1 }, me);
  assert.ok(!(await write(notes[10])).isError, 'a list says short texts whole');
  await t.patch('/items/' + notes[0], { text: `${'long '.repeat(80)}end` });
  await t.mcp('get_items', { page: 'Default', from: 1 }, me);
  refused(await write(notes[0]), /changed by someone else/);
});

test('news too long to say says where the rest is', async () => {
  const me = await assistant();
  for (let n = 0; n < 6; n++) await t.post('/pages', { name: `${n} ${'long name '.repeat(5)}` });
  for (let n = 0; n < 12; n++) await t.text(`a line of its own ${n} ${'x'.repeat(40)}`, { page: `${n % 6} ${'long name '.repeat(5)}`.trim() });
  const news = await t.mcp('list_generations', {}, me), since = +/… and \d+ more changes: get_board with since: (\d+) says all/.exec(news)[1];
  const all = await t.mcp('get_board', { since }, me);
  for (let n = 0; n < 12; n++) assert.match(all, new RegExp(`a line of its own ${n} `));
});

test('what the user has made at the same time is news', async () => {
  const me = await assistant();
  const images = Array.from({ length: 6 }, (_, n) => ({ prompt: 'SLOW500', caption: `mine ${n}` }));
  const mine = t.tool('generate_image', { images, to: { x: 3000, y: 0 } }, me);
  await t.post('/images/generate', { prompt: 'SLOW100', caption: 'the user’s', wait: false, x: 9000, y: 0 });
  const r = said(await mine);
  assert.match(r, /Since your last call:.*added to Default #\d+ "the user’s"/s); assert.doesNotMatch(r.split('Since your')[1], /mine/);
});

test('several calls at once find spots of their own, and a row doesn’t cover the one above', async () => {
  const me = await assistant();
  await t.edit({ op: 'add_page', page: 'Made' });
  const pic = await t.upload(png(300, 200), 'page=Default');
  const ask = (images, more) => t.tool('generate_image', { images, to: { page: 'Made' }, ...more }, me);
  await Promise.all([1, 2, 3, 4].map((n) => ask([{ prompt: `one ${n}` }], n % 2 ? { references: [pic.n] } : {})));
  // Portraits, from a model that wasn't told a ratio.
  await ask(Array.from({ length: 6 }, (_, n) => ({ prompt: `six ${n}` })), { columns: 3 });
  const boxes = (await t.get('/items?page=Made')).items.map((i) => [i.x, i.y, i.x + i.w, i.y + i.w * i.ih / i.iw]);
  assert.equal(boxes.length, 10);
  const apart = (a, b) => a[2] <= b[0] || b[2] <= a[0] || a[3] <= b[1] || b[3] <= a[1];
  for (const [n, a] of boxes.entries()) for (const b of boxes.slice(n + 1)) assert.ok(apart(a, b), `${a} and ${b}`);
});

test('what can’t be drawn here was made all the same', async () => {
  const me = await assistant();
  const one = await t.tool('generate_image', { images: [{ prompt: 'DRAWING of a logo', caption: 'logo' }] }, me);
  assert.ok(!one.isError); assert.match(said(one), /image done: #\d+ "logo".*Not shown: #\d+ "logo" is in a format that can't be shown here/s);
  const two = await t.tool('generate_image', { images: [{ prompt: 'DRAWING of a logo', caption: 'logo 2' }, { prompt: 'a photo', caption: 'photo' }] }, me);
  assert.ok(two.content.some((c) => c.type === 'image')); assert.match(said(two), /Not shown: #\d+ "logo 2"/);
});

test('a slow file doesn’t keep the others waiting, nor does one that hangs up', async () => {
  const me = await assistant();
  await t.edit({ op: 'add_page', page: 'Slow' });
  const there = async () => (await t.get('/items?page=Slow')).items.map((i) => i.caption).sort();
  const files = [{ src: link(2200), caption: 'slow' }, { src: link(1), caption: 'quick' }];
  const r = said(await t.tool('add_media', { files, to: { page: 'Slow', x: 0, y: 0 } }, me));
  assert.match(r, /^#\d+ image on Slow 0,0 .*"quick"\nStill coming.*\/2200\. Don't add them again/);
  assert.deepEqual(await there(), ['quick']);
  await until(async () => (await there()).length === 2);
  const [a, b] = (await t.get('/items?page=Slow')).items; assert.notEqual(a.x, b.x);
  assert.match(await t.mcp('list_generations', {}, me), /- the app added to Slow #\d+ "slow"/);

  const gone = new AbortController();
  const params = { name: 'add_media', arguments: { board: film, files: [{ src: link(500), caption: 'hung up' }], to: { page: 'Slow' } } };
  setTimeout(() => gone.abort(), 150);
  const headers = { 'content-type': 'application/json', 'mcp-session-id': me }, body = JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/call', params });
  await assert.rejects(fetch(t.base + '/mcp', { method: 'POST', headers, body, signal: gone.signal }));
  await until(async () => (await there()).includes('hung up'));
});

test('files by path, a link with a space in it too', async () => {
  const me = await assistant(), fs = require('fs'), path = require('path'), { pathToFileURL } = require('url');
  const at = path.join(t.tmp, 'my pic.png'); fs.writeFileSync(at, file('tall.png'));
  const sound = path.join(t.tmp, 'notes.txt'); fs.writeFileSync(sound, 'not a picture');
  const files = [{ src: at, caption: 'plain' }, { src: pathToFileURL(at).href, caption: 'link' }, { src: sound }, { src: t.tmp }];
  const r = await t.mcp('add_media', { files }, me);
  assert.match(r, /"plain".*"link".*Not added: .*notes\.txt: that file is not a supported image, video or sound; .*the server can't read it/s);
  assert.ok(fs.existsSync(at), 'it’s copied');
  assert.deepEqual(fs.readdirSync(t.folder('Film', '.incoming')), []);
});

test('after the app is started again, an assistant goes on', async () => {
  const me = await assistant(), n = t.number(said(await edit(me, add('from before'))));
  await t.restart();
  assert.match(said(await edit(me, { op: 'update', items: [n], width: 300 })), /"rev"/);
  refused(await edit(me, { op: 'update', items: [n], text: 'from after' }), /may have been, changed by someone else since you last read it.*from before/s);
  assert.ok(!(await edit(me, { op: 'update', items: [n], text: 'from after' })).isError, 'it has seen it now');
  assert.equal((await t.item(n)).text, 'from after');
  const another = await t.assistant();
  fine(await edit(another, { op: 'update', items: [n], text: 'from one that’s new' }));
});

test('a number is given once: several at it, edits refused, the board out of memory and back, the app started again', async () => {
  const me = await assistant(), others = [await assistant(), await assistant()], given = [];
  const names = Array.from({ length: 20 }, (_, n) => `Crowd ${n}`);
  const crowd = [];
  for (const name of names) crowd.push((await t.post('/api/boards', { name })).id);
  await open('Film');
  let going = true;
  const crowding = (async () => { while (going) for (const id of crowd) await t.get(`/api/boards/${id}/items`); })();
  await Promise.all(others.map(async (who) => {
    for (let n = 0; n < 40; n++) given.push(t.number(said(await edit(who, add(`given ${given.length}`)))));
  }));
  going = false; await crowding;
  assert.equal(new Set(given).size, 80);
  const named = said(await edit(me, add('refused'), { op: 'update', items: '@1', caption: 'a text has none' }));
  assert.match(named, /Nothing was changed/);
  await t.restart(); await open('Film');
  const next = (await t.text('after that')).n;
  assert.ok(next > t.number(named) && t.number(named) > Math.max(...given), `${next} after ${named}`);
});

test('a text rewritten in the folder while its board was out of memory isn’t written over unseen', async () => {
  const me = await assistant(), fs = require('fs'), it = await t.text('as it was read');
  await t.mcp('get_items', { items: [it.n] }, me);
  // More than are kept in memory.
  for (const { id } of (await t.get('/api/boards')).filter((b) => /^Crowd/.test(b.name))) await t.get(`/api/boards/${id}/items`);
  fs.writeFileSync(t.folder('Film', it.file), 'rewritten in another program');
  refused(await edit(me, { op: 'update', items: [it.n], text: 'over it' }), /It says now:\nrewritten in another program/);
});

test('deleted while it’s worked on: refused; restored, it goes on, once it has seen what changed', async () => {
  const { id } = await t.post('/api/boards', { name: 'Twice' }), me = await t.assistant();
  const n = t.number(said(await edit(me, add('the old one')))), rev = revision(await edit(me, add('and another')));
  await t.patch('/items/' + n, { text: 'the user’s' }); await t.delete('');
  await t.post('/api/boards', { name: 'Twice' }); await t.text('the new one');
  refused(await t.tool('edit_board', { board: id, ops: [{ op: 'delete', items: [n] }] }, me), /"Twice" was deleted/);
  assert.equal((await t.get('/items')).items.length, 1);
  await t.post('/api/trash/boards/restore', { board: id }); t.board = id;
  refused(await edit(me, { op: 'update', items: [n], text: 'over it' }), /changed by someone else.*the user’s/s);
  fine(await edit(me, { op: 'undo', rev }));
  assert.deepEqual((await t.get('')).items.map((i) => i.text), ['the user’s']);
});
