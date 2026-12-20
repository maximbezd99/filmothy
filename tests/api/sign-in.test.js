// Signing in with OpenRouter (the stand-in checks the proof the way RFC 7636 says).
const { test } = require('node:test'), fs = require('fs'), path = require('path'), { setup, assert, SIGNED_IN_KEY } = require('./helpers');
const t = setup({ name: 'b', key: '' });
const start = (origin) => t.post('/api/connect/openrouter/start', { origin });
const visit = async (url) => (await fetch(url)).text();
const key = () => { try { return fs.readFileSync(path.join(t.config, 'moodboard', 'openrouter.key'), 'utf8').trim(); } catch { return null; } };
const connected = async () => (await t.get('/api/settings')).openrouter.connected;
const codeFor = async (s) => /<b id=c>(.*?)</.exec(await visit(s.url))[1];

test('without a key nothing is made', async () => {
  assert.equal(await connected(), false);
  await t.refused(428, /add your OpenRouter API key/, 'POST', '/api/images/generate', { prompt: 'x' });
  await t.refused(428, /add your OpenRouter API key/, 'POST', '/api/videos/generate', { prompt: 'x' });
  await t.mcpRefused(/add your OpenRouter API key/, 'generate_image', { prompt: 'x' });
  assert.equal(t.openrouter.asked.length, 0);
});

test('where the browser comes back to', async () => {
  const back = async (origin) => { const s = await start(origin); return [s.back, new URL(s.url).searchParams.get('callback_url')]; };
  assert.deepEqual(await back('http://127.0.0.1:9000'), ['auto', 'http://localhost:9000/oauth/openrouter']);
  assert.deepEqual(await back('http://localhost:7878'), ['auto', 'http://localhost:7878/oauth/openrouter']);
  assert.deepEqual(await back('http://192.168.1.10:7878'), ['code', null]);   // (it couldn't: the code is pasted)
  const [a, b] = [await start('http://localhost'), await start('http://localhost')];
  assert.ok(a.id.length === 43 && a.id !== b.id && new URL(a.url).searchParams.get('code_challenge') !== new URL(b.url).searchParams.get('code_challenge'));
  await t.refused(404, /no such service/, 'POST', '/api/connect/other/start', { origin: 'http://localhost' });
});

test('refused, then allowed', async () => {
  const s = await start(t.base), links = await visit(s.url), at = (id) => new RegExp(`id=${id} href="(.*?)"`).exec(links)[1].replace('localhost', '127.0.0.1');
  assert.equal((await t.get('/api/connect/' + s.id)).status, 'waiting');
  assert.match(await visit(at('no')), /Not connected/);
  assert.deepEqual(await t.get('/api/connect/' + s.id), { status: 'failed', error: 'access_denied' });
  assert.equal(key(), null);
  assert.match(await visit(at('ok')), /<h1[^>]*>Connected/);
  assert.equal((await t.get('/api/connect/' + s.id)).status, 'done');
  assert.deepEqual([key(), await connected()], [SIGNED_IN_KEY, true]);
  await t.delete('/api/settings/openrouter'); assert.deepEqual([key(), await connected()], [null, false]);
});

test('a pasted code, or the whole address', async () => {
  for (const form of [(c) => ` ${c} `, (c, s) => `http://localhost:7878/oauth/openrouter?code=${c}&state=${s.id}`]) {
    const s = await start('http://192.168.1.10:7878'), code = await codeFor(s), paste = (pasted) => t.call('POST', '/api/connect/' + s.id, { pasted });
    for (const wrong of ['', 'http://localhost:7878/', `http://localhost/?code=${code}&state=other`, `http://localhost/?error=access_denied&state=${s.id}`]) assert.equal((await paste(wrong)).status, 400, wrong);
    assert.match((await paste('wrong-code')).body.error, /didn't accept the code/);
    assert.equal(key(), null);
    assert.equal((await paste(form(code, s))).body.status, 'done');
    assert.equal(key(), SIGNED_IN_KEY); await t.delete('/api/settings/openrouter');
  }
  await t.refused(400, /expired/, 'POST', '/api/connect/nope', { pasted: 'abc' });
  assert.equal((await t.get('/api/connect/nope')).status, 'failed');
});
