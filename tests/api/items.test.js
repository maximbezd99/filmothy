// Items: adding, changing, removing and restoring them, their files, and files changed in the folder.
const { test, before, after } = require('node:test'), http = require('http'), fs = require('fs'), { setup, file, png, mp4, wait, assert } = require('./helpers');
const t = setup({ name: 'items' });

test('add a text', async () => {
  const a = await t.text('Hello there, world', { x: 10, y: 20 });
  assert.deepEqual([a.kind, a.text, a.x, a.y, a.w, a.file], ['text', 'Hello there, world', 10, 20, 320, 'texts/hello-there-world.md']);
  assert.equal(fs.readFileSync(t.folder('items', a.file), 'utf8'), 'Hello there, world');
  assert.deepEqual(await t.item(a.id), a);
  const b = await t.text('Hello there, world');   // (next to what's there, in a file of its own)
  assert.deepEqual([b.x, b.y, b.file], [390, 20, 'texts/hello-there-world-2.md']);
  assert.ok(b.z > a.z);
  await t.refused(400, /empty/, 'POST', '/api/texts', { text: ' \n ' });
  await t.refused(400, /no page called "Nope"/, 'POST', '/api/texts', { text: 'a', page: 'Nope' });
  await t.refused(404, /no such item/, 'GET', '/api/items/nope');
});

test('add an image: the kind comes from its bytes, not its name', async () => {
  const a = await t.upload(png(60, 30), 'name=My%20Photo%20(1).jpg&x=5&y=6&w=200&caption=%20Sea%20');
  assert.deepEqual([a.kind, a.file, a.iw, a.ih, a.x, a.y, a.w, a.caption], ['image', 'images/My-Photo-1.png', 60, 30, 5, 6, 200, 'Sea']);
  assert.equal((await t.upload(Buffer.from('<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"/>'), 'name=x')).file, 'images/x.svg');
  assert.equal((await t.upload(file('still.jpg'), 'name=../../out')).file, 'images/out.jpg');
  await t.refused(422, /not a supported image, video or sound/, 'POST', '/api/images?name=a.png', Buffer.from('just words'));
  await t.refused(422, /not a supported/, 'POST', '/api/images?name=a.png', Buffer.alloc(0));
});

test('add a video: size and length from its headers', async () => {
  const of = async (bytes) => { const v = await t.upload(bytes, 'name=v'); return [v.kind, v.file.split('.').pop(), v.iw, v.ih, v.seconds, v.w]; };
  const clip = await of(file('clip.mp4'));
  assert.deepEqual(clip.slice(0, 4), ['video', 'mp4', 640, 360]); assert.ok(Math.abs(clip[4] - 3) < .1);
  assert.deepEqual(await of(mp4()), ['video', 'mp4', 1280, 720, 5.5, 400]);
  assert.deepEqual(await of(mp4({ turned: true })), ['video', 'mp4', 720, 1280, 5.5, 400]);
  assert.equal((await of(mp4({ brand: 'qt  ' })))[1], 'mov');
  // stills and sound in the same container
  assert.equal((await t.upload(mp4({ brand: 'avif' }), 'name=v')).kind, 'image');
  await t.refused(422, /not a supported/, 'POST', '/api/images?name=v', mp4({ brand: 'heic' }));
  // (just sound in it: a sound)
  const m4a = await t.upload(mp4({ brand: 'M4A ' }), 'name=v');
  assert.deepEqual([m4a.kind, m4a.file], ['audio', 'audio/v.m4a']);
});

test('a video that’s cut short is added without a size, wherever it ends', async () => {
  const whole = mp4();
  for (let n = 13; n < whole.length; n += 17) {
    const v = await t.upload(whole.subarray(0, n), 'name=cut');
    assert.deepEqual([v.kind, v.iw ?? null, v.seconds ?? null], ['video', null, null], n + ' bytes');
    await t.delete('/api/items/' + v.id);
  }
});

test('a video’s still (from the browser, for one the server can’t read): a JPEG, and the first one stays', async () => {
  const v = await t.upload(mp4(), 'name=p.mp4'), still = file('still.jpg');
  assert.equal(v.poster ?? null, null);
  await t.refused(400, /JPEG/, 'POST', `/api/items/${v.id}/poster`, png(4, 4));
  const p = await t.post(`/api/items/${v.id}/poster`, still);
  assert.deepEqual((await t.call('GET', '/files/' + p.poster)).body, still);
  await t.post(`/api/items/${v.id}/poster`, Buffer.concat([still, Buffer.from('later')]));
  assert.deepEqual((await t.call('GET', '/files/' + p.poster)).body, still);
  await t.refused(404, /no such item/, 'POST', '/api/items/nope/poster', still);
  await t.refused(400, /for a video/, 'POST', `/api/items/${(await t.text('x')).id}/poster`, still);
});

test('change an item: only what’s given', async () => {
  const a = await t.text('before', { x: 1, y: 2 });
  const b = await t.patch('/api/items/' + a.id, { x: 50.5, text: 'after', font: 1000, w: 3 });
  assert.deepEqual([b.x, b.y, b.text, b.font, b.w], [50.5, 2, 'after', 400, 20]);   // (within limits)
  assert.equal(fs.readFileSync(t.folder('items', a.file), 'utf8'), 'after');
  const top = await t.text('on top');
  assert.ok((await t.patch('/api/items/' + a.id, { front: true })).z > top.z);
  assert.equal((await t.patch('/api/items/' + a.id, { priority: 'disabled' })).priority, 'disabled');
  assert.equal((await t.call('PATCH', '/api/items/' + a.id, { priority: 'urgent' })).status, 422);
  assert.equal((await t.call('PATCH', '/api/items/' + a.id, 'not json', { 'content-type': 'application/json' })).status, 400);
  await t.refused(404, /no such item/, 'PATCH', '/api/items/nope', { x: 1 });
});

test('delete and restore', async () => {
  const tag = await t.post('/api/tags', { name: 'kept' });
  const a = await t.patch('/api/items/' + (await t.upload(png(9, 9, 33), 'name=gone.png&caption=c&x=7&y=8')).id, { tags: [tag.id] });
  const d = await t.delete('/api/items/' + a.id);
  assert.ok(d.ok && !fs.existsSync(t.folder('items', a.file)) && fs.existsSync(t.folder('items', d.trashed)));
  await t.refused(404, /no such item/, 'GET', '/api/items/' + a.id);
  await t.refused(404, /no such item/, 'DELETE', '/api/items/' + a.id);
  const back = await t.post('/api/items/restore', { item: d.item, trashed: d.trashed });
  const plain = ({ url, ...i }) => i;
  assert.deepEqual(plain(back), plain(a));
  assert.deepEqual((await t.call('GET', back.url)).body, png(9, 9, 33));
  await t.refused(400, /already on the board/, 'POST', '/api/items/restore', { item: d.item, trashed: d.trashed });
  await t.delete('/api/items/' + a.id);
  await t.refused(404, /no longer in \.trash/, 'POST', '/api/items/restore', { item: d.item, trashed: '.trash/nope.png' });
  await t.refused(404, /no longer in \.trash/, 'POST', '/api/items/restore', { item: d.item, trashed: 'moodboard.json' });
  // Its place was taken by another file of that name: both are kept.
  const again = await t.upload(png(9, 9, 99), 'name=gone.png');
  const both = await t.post('/api/items/restore', { item: d.item, trashed: d.trashed });
  assert.equal(again.file, a.file); assert.notEqual(both.file, again.file);
});

test('files: in parts, unchanged, smaller, and only the board’s', async () => {
  const bytes = file('clip.mp4'), v = await t.upload(bytes, 'name=parts.mp4'), at = '/files/' + v.file, n = bytes.length;
  const get = (range, more) => t.call('GET', at, undefined, { ...(range && { range }), ...more });
  const whole = await get();
  assert.deepEqual([whole.status, whole.headers.get('content-type'), whole.headers.get('accept-ranges')], [200, 'video/mp4', 'bytes']); assert.deepEqual(whole.body, bytes);
  for (const [range, from, to] of [['bytes=0-1', 0, 1], ['bytes=90-', 90, n - 1], ['bytes=-10', n - 10, n - 1], [`bytes=50-${n * 9}`, 50, n - 1]]) {
    const r = await get(range);
    assert.deepEqual([r.status, r.headers.get('content-range')], [206, `bytes ${from}-${to}/${n}`], range); assert.deepEqual(r.body, bytes.subarray(from, to + 1));
  }
  assert.equal((await get(`bytes=${n}-`)).status, 416);
  assert.equal((await get('bytes=-0')).status, 416);
  for (const range of ['bytes=0-1,5-6', 'bytes=5-2', 'lines=1-2']) assert.deepEqual([(await get(range)).status], [200], range);
  const tag = whole.headers.get('etag');
  assert.equal((await get(null, { 'if-none-match': tag })).status, 304);
  assert.equal((await get('bytes=0-1', { 'if-range': '"older"' })).status, 200);
  assert.match((await t.call('GET', v.url)).headers.get('cache-control'), /immutable/);
  // At most 4 MB at a time.
  const large = await t.upload(Buffer.concat([bytes, Buffer.alloc(5 << 20)]), 'name=large.mp4');
  assert.equal((await t.call('GET', '/files/' + large.file, undefined, { range: 'bytes=0-' })).body.length, 4 << 20);

  const wide = await t.upload(png(1200, 600), 'name=wide.png');
  const small = await t.call('GET', wide.url + '&w=300');
  assert.deepEqual([small.headers.get('content-type'), (await t.call('GET', wide.url + '&w=5000')).headers.get('content-type')], ['image/jpeg', 'image/png']);
  assert.deepEqual((await t.call('GET', '/preview?board=items&w=5000&file=' + wide.file)).body, png(1200, 600));

  fs.writeFileSync(t.folder('secret.txt'), 'secret');
  for (const p of ['/files/..%2Fsecret.txt', '/files/images%2F..%2F..%2Fsecret.txt', '/files/%2Fetc%2Fpasswd', '/files/nope.png', '/preview?board=items&file=../secret.txt', '/preview?board=..&file=secret.txt']) assert.ok([400, 404].includes((await t.call('GET', p)).status), p);
  assert.match((await t.call('GET', '/files/images/x.svg')).headers.get('content-security-policy'), /sandbox/);
});

test('files added to, changed in and removed from the folder', async () => {
  const before = await t.ids();
  fs.writeFileSync(t.folder('items', 'dropped in.png'), png(12, 6)); fs.writeFileSync(t.folder('items', 'texts', 'mine.md'), 'written elsewhere'); fs.writeFileSync(t.folder('items', 'images', '.hidden.png'), png(2, 2));
  const gone = await t.text('its file goes'); fs.rmSync(t.folder('items', gone.file));
  await wait(1000); await t.post('/api/sync');   // (looked through once a second)
  const items = (await t.get('/api/items')).items, added = items.filter((i) => !before.includes(i.id));
  assert.deepEqual(added.map((i) => [i.kind, i.file, i.text ?? null]).sort(), [['image', 'images/dropped-in.png', null], ['text', 'texts/mine.md', 'written elsewhere']]);
  assert.equal(items.length, before.length + 2);
  fs.writeFileSync(t.folder('items', 'texts', 'mine.md'), 'changed elsewhere');
  assert.equal((await t.item(added.find((i) => i.kind === 'text').id)).text, 'changed elsewhere');
});

// ---------- from a link ----------

let web, site;
before(async () => {
  web = http.createServer((q, r) => {
    const page = (h) => { r.setHeader('content-type', 'text/html'); r.end(h); };
    if (q.url.startsWith('/pics/sea.png')) r.end(png(40, 20));
    else if (q.url === '/clip') r.end(file('clip.mp4'));
    else if (q.url === '/moved') { r.writeHead(302, { location: '/pics/sea.png' }); r.end(); }
    else if (q.url === '/article') page('<html><head><meta name="x" content="about og:image"><META content="/pics/sea.png?a=1&amp;b=2" property="og:image"></head>');
    else if (q.url === '/plain') page('<html>nothing here');
    else { r.statusCode = 404; r.end(); }
  });
  await new Promise((ok) => web.listen(0, '127.0.0.1', ok)); site = 'http://127.0.0.1:' + web.address().port;
});
after(() => { web.closeAllConnections?.(); web.close(); });

test('add from a link', async () => {
  const from = (url, more) => t.post('/api/images/url', { url, ...more });
  const a = await from(site + '/pics/sea.png?size=1', { x: 3, y: 4, caption: 'Sea' });
  assert.deepEqual([a.kind, a.file, a.iw, a.x, a.caption, a.source], ['image', 'images/sea.png', 40, 3, 'Sea', site + '/pics/sea.png?size=1']);
  assert.equal((await from(site + '/clip')).kind, 'video');
  assert.equal((await from(site + '/moved')).iw, 40);
  const page = await from(site + '/article');   // (a page's preview picture)
  assert.deepEqual([page.iw, page.source], [40, site + '/article']);
  await t.refused(422, /not an image, a video or a sound/, 'POST', '/api/images/url', { url: site + '/plain' });
  await t.refused(502, /download failed/, 'POST', '/api/images/url', { url: site + '/missing' });
  for (const url of ['not a link', 'file:///etc/passwd', 'ftp://x/y.png']) await t.refused(400, /URL|http/, 'POST', '/api/images/url', { url });
});

test('what isn’t there', async () => {
  await t.refused(404, /no such endpoint/, 'GET', '/api/nope');
  assert.equal((await t.call('DELETE', '/api/board')).status, 405);
});
