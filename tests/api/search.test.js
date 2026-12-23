// The stand-in for OpenRouter makes vectors from words: things that share words are close.
const { test } = require('node:test'), fs = require('fs'), { setup, file, png, wait, assert, KEY } = require('./helpers');
const t = setup({ name: 'search', key: '' });

const status = () => t.get('/search');
async function ready() {
  for (let i = 0; i < 200; i++) { const s = await status(); if (!s.to_go && s.searchable === s.items) return s; await wait(50); }
  assert.fail('not searchable after 10 s: ' + JSON.stringify(await status()));
}
const find = (q, more = '') => t.get('/search?q=' + encodeURIComponent(q) + more);

let fox, harbour, pic, video;
test('without a key: it says what it needs', async () => {
  fox = await t.text('a red fox asleep in the snow');
  harbour = await t.text('a quiet harbour at dawn, boats and gulls');
  pic = await t.upload(png(40, 30), 'name=grey.png');
  await t.post('/pages', { name: 'Clips' });
  video = await t.looked((await t.upload(file('shots.mp4'), 'name=shots.mp4&page=Clips')).id);
  const s = await status();
  assert.deepEqual([s.searchable, s.items, s.pictures, s.texts], [0, 4, [], []]);
  assert.match(s.problem, /OpenRouter API key/);
  await t.refused(428, /OpenRouter API key/, 'GET', '/search?q=fox');
  assert.equal(t.openrouter.embedded.length, 0);
});

test('with one, the whole board is made searchable: every picture, keyframe and text once', async () => {
  const shows = ['nothing but black', 'a moving test card', 'colour bars'];
  for (const [k, f] of video.frames.entries()) t.openrouter.pictures.set((await t.call('GET', t.fileUrl(f.file))).body.toString('base64'), shows[k]);
  await t.put('/api/settings/openrouter', { key: KEY });
  const s = await ready();
  assert.deepEqual([s.searchable, s.items, s.problem], [4, 4, undefined]);
  // 2 texts, 1 image, 3 keyframes
  assert.equal(t.openrouter.embedded.length, 6);
  assert.ok(fs.existsSync(t.folder('search', '.search', 'gemini-embedding-2-768.vec')));
});

test('texts by what they say, ranked apart from pictures', async () => {
  const r = await find('boats in a harbour');
  assert.equal(r.texts[0].id, harbour.id);
  assert.deepEqual(r.texts.map((h) => h.kind), ['text', 'text']);
  assert.deepEqual(new Set(r.pictures.map((h) => h.kind)), new Set(['image', 'video']));
  assert.ok(r.texts[0].score > r.texts[1].score);
});

test('a video by the moment that matches: where it is, and that keyframe', async () => {
  const r = await find('colour bars');
  const hit = r.pictures[0];
  assert.deepEqual([hit.id, hit.kind, hit.at, hit.still], [video.id, 'video', 2, video.frames[2].file]);
  assert.equal((await find('a test card that moves')).pictures[0].at, video.frames[1].t);
});

test('only one page, and how many', async () => {
  const r = await find('colour bars', '&page=Clips');
  assert.deepEqual([r.pictures.map((h) => h.id), r.texts, r.items], [[video.id], [], 1]);
  assert.equal((await find('fox', '&limit=1')).texts.length, 1);
  await t.refused(404, /no page called "Nope"/, 'GET', '/search?q=fox&page=Nope');
});

test('nothing is sent twice: only what’s new, also after a restart', async () => {
  const n = t.openrouter.embedded.length;
  await find('colour bars');   // asked before: no new vector for the words either
  assert.equal(t.openrouter.embedded.length, n);
  const owl = await t.text('an owl on a branch at night');
  await ready();
  assert.deepEqual(t.openrouter.embedded.slice(n), [{ text: 'an owl on a branch at night' }]);
  await t.restart();
  assert.deepEqual([(await status()).searchable, (await find('owl at night')).texts[0].id], [5, owl.id]);
  // Only the words searched for are new.
  assert.equal(t.openrouter.embedded.length, n + 2);
});

test('a text that changes is searched by what it says now', async () => {
  await t.patch('/items/' + fox.id, { text: 'a lighthouse in a storm' });
  await ready();
  assert.equal((await find('lighthouse storm')).texts[0].id, fox.id);
});

test('disabled items aren’t found', async () => {
  await t.patch('/items/' + harbour.id, { priority: 'disabled' });
  assert.ok(!(await find('boats in a harbour')).texts.some((h) => h.id === harbour.id));
  await t.patch('/items/' + harbour.id, { priority: 'default' });
});

test('MCP: search gives pictures and texts, with page names and the moment', async () => {
  const r = await t.mcp('search', { query: 'colour bars', limit: 2 });
  const { n } = await t.item(video.id);
  assert.match(r, /^Nothing has the words "colour bars".*\nPictures /);
  assert.match(r, new RegExp(`\n[01]\\.\\d\\d #${n} video on Clips [^\n]*, at 2\\.0 s in it$`));
  const words = await t.mcp('search', { query: 'boats harbour' });
  assert.match(words, /^1 have each word of "boats harbour":\n#\d+ text .*"a quiet harbour at dawn, boats and gulls"\n/);
  assert.match(await t.mcp('search', { query: 'quiet HARBOUR', kind: 'text' }), /^1 have "quiet HARBOUR":\n/);
  const [inside, begins] = [await t.text('Preview of the cut'), await t.text('for review')];
  assert.match(await t.mcp('search', { query: 'review' }), new RegExp(`^2 have "review":\n#${begins.n} .*\n#${inside.n} `));
  assert.ok(!/still being made/.test(words));
  await t.mcpRefused(/query/, 'search', {});
});

test('in the API docs', async () => {
  const spec = await t.get('/openapi.json');
  assert.ok(spec.paths['/api/boards/{board}/search'].get);
});
