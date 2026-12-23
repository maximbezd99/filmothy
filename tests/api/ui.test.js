const { test } = require('node:test'), fs = require('fs'), path = require('path');
const { setup, assert } = require('./helpers');
const t = setup({ name: 'ui' });
const WEB = path.join(__dirname, '../../src/web');

const inWeb = (dir = '') => fs.readdirSync(path.join(WEB, dir), { withFileTypes: true })
  .flatMap((e) => (e.isDirectory() ? inWeb(dir + e.name + '/') : [dir + e.name]));
const get = (url, headers) => fetch(t.base + url, { headers });

test('the page names all its files, which browsers keep until the app is updated', async () => {
  const page = await get('/'), html = await page.text(), { ui } = await t.post('/api/sync');
  const named = [...html.matchAll(/(?:href|src)="(\/v\/[^"]+)"/g)].map((m) => m[1]);
  const files = inWeb().filter((f) => /\.(js|css|svg)$/.test(f)).map((f) => `/v/${ui}/${f}`);
  assert.deepEqual([...new Set(named)].sort(), files.sort());
  for (const url of files) {
    const r = await get(url);
    assert.deepEqual([r.status, /immutable/.test(r.headers.get('cache-control'))], [200, true], url);
  }
  assert.equal(page.headers.get('cache-control'), 'no-cache');
  assert.equal((await get('/', { 'if-none-match': page.headers.get('etag') })).status, 304);
});

test('a page from before an update still gets its files, and does not keep them', async () => {
  const r = await get('/v/0123456789abcdef/main.js');
  assert.deepEqual([r.status, r.headers.get('cache-control')], [200, 'no-cache']);
  assert.equal((await get('/v/0123456789abcdef/nope.js')).status, 404);
});
