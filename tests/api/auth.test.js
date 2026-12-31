// Signing in, when it's on: who gets in, by which way, and to what.
const { test } = require('node:test'), fs = require('fs'), http = require('http'), path = require('path');
const { spawnSync, spawn } = require('child_process'), crypto = require('crypto');
const board = require('../lib/board'), { setup, assert, png } = require('./helpers');
const t = setup({ name: 'b' });

const NAME = 'marta', PASSCODE = 'correct horse';
const auth = (args, input = '') => spawnSync(board.BIN, ['auth', ...args], { env: board.envFor({ config: t.config }), input, encoding: 'utf8' });
const turnOn = async (passcode = PASSCODE) => { assert.equal(auth(['set', NAME], passcode + '\n').status, 0); await t.restart(); };
const key = () => auth(['key']).stdout.trim();
const settings = (name) => path.join(t.config, 'filmothy', name);

/// Without following where it sends; `host` as a proxy would pass it on.
const ask = (method, url, { headers = {}, form, body } = {}) => new Promise((done, failed) => {
  if (form) { body = new URLSearchParams(form).toString(); headers = { 'content-type': 'application/x-www-form-urlencoded', ...headers }; }
  const r = http.request(t.base + url, { method, headers }, (res) => {
    const parts = []; res.on('data', (p) => parts.push(p));
    res.on('end', () => {
      const text = Buffer.concat(parts).toString();
      done({ status: res.statusCode, headers: res.headers, text, json: () => JSON.parse(text) });
    });
  });
  r.on('error', failed); r.end(body);
});
let visitor = 0;
/// Each from an address of its own, as the proxy says.
const from = () => ({ 'x-forwarded-for': `198.51.100.${++visitor}` });
const signIn = (form = {}, headers = from()) => ask('POST', '/login', { form: { username: NAME, passcode: PASSCODE, ...form }, headers });
const cookieOf = (r) => r.headers['set-cookie']?.[0].split(';')[0];
const bearer = (token) => ({ authorization: 'Bearer ' + token });
const RPC = { method: 'POST', body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'ping' }) };
const mcp = async (token) => (await ask('POST', '/mcp', { ...RPC, headers: { 'content-type': 'application/json', ...bearer(token) } })).status;

test('nobody has to sign in unless it’s asked for', async () => {
  assert.deepEqual(await t.get('/api/account'), { username: null });
  for (const url of ['/.well-known/oauth-protected-resource', '/.well-known/oauth-authorization-server', '/oauth/authorize']) {
    assert.equal((await ask('GET', url)).status, 404, url);
  }
  assert.equal((await signIn()).status, 404);
  assert.match(auth(['key']).stderr, /nobody has to sign in/);
});

test('a passcode that’s too short is refused, and the one that’s set can’t be read', async () => {
  assert.match(auth(['set', NAME], 'short\n').stderr, /at least 8/);
  assert.equal(fs.existsSync(settings('auth.json')), false);
  t.picture = (await t.upload(png(40, 30))).url;
  t.docs = await t.get('/openapi.json');
  await turnOn();
  assert.ok(!fs.readFileSync(settings('auth.json'), 'utf8').includes(PASSCODE));
  if (process.platform !== 'win32') assert.equal(fs.statSync(settings('auth.json')).mode & 0o777, 0o600);
});

test('every address is closed to who isn’t signed in', async () => {
  const at = (p) => p.replace('{board}', t.board).replace(/\{\w+\}/g, '1');
  const described = Object.entries(t.docs.paths).flatMap(([p, ms]) => Object.keys(ms).map((m) => [m.toUpperCase(), at(p)]));
  const others = [
    ['GET', '/'], ['GET', '/openapi.json'], ['GET', '/api'], ['GET', '/api/state'], ['GET', '/api/settings'], ['GET', '/api/account'], ['GET', '/nowhere'],
    ['DELETE', '/api/settings/openrouter'], ['POST', '/api/connect/openrouter/start'], ['GET', '/oauth/openrouter?code=1&state=1'], ['GET', '/v/x/main.js'],
    ['POST', '/mcp'], ['GET', '/mcp'], ['GET', '/login'], ['GET', '//mcp'], ['GET', '/login/../api/boards'], ['GET', '/%61pi/boards'], ['GET', t.picture],
    ['GET', `/trash/${t.board}/x`], ['HEAD', t.picture],
  ];
  assert.ok(described.length > 50);
  const lies = { 'x-forwarded-for': '127.0.0.1', 'x-real-ip': '127.0.0.1', cookie: 'filmothy=a.b', authorization: 'Bearer a.b' };
  for (const [method, url] of [...described, ...others]) for (const headers of [{}, lies]) {
    const r = await ask(method, url, { headers });
    // What's there only to sign in answers another method with 405.
    assert.ok(r.status === 401 || (url === '/login' && r.status === 405), `${method} ${url}: ${r.status}`);
    assert.ok(!r.text.includes(t.board), `${method} ${url}`);
  }
});

test('the page asks to sign in, and goes on to where it was', async () => {
  const page = await ask('GET', '/api/boards?x="><script>', { headers: { accept: 'text/html' } });
  assert.equal(page.status, 401); assert.match(page.text, /name=passcode type=password/); assert.ok(!page.text.includes('"><script>'));
  assert.equal(page.headers['x-frame-options'], 'DENY');
  const r = await signIn({ next: '/api/boards', username: ' Marta ' });
  assert.deepEqual([r.status, r.headers.location], [303, '/api/boards']);
  assert.match(r.headers['set-cookie'][0], /; HttpOnly; SameSite=Lax$/);
  assert.match((await signIn({}, { ...from(), 'x-forwarded-proto': 'https' })).headers['set-cookie'][0], /; Secure$/);
  const cookie = cookieOf(r);
  for (const url of ['/', '/api/boards', t.picture, '/openapi.json']) assert.equal((await ask('GET', url, { headers: { cookie } })).status, 200, url);
  assert.deepEqual((await ask('GET', '/api/account', { headers: { cookie } })).json(), { username: NAME });
  assert.ok(cookieOf(await ask('GET', '/', { headers: { cookie } })), 'opening the app keeps you signed in');
  for (const next of ['//evil.example', 'https://evil.example', '/\\evil.example', '/a\r\nx: y']) {
    assert.equal((await signIn({ next })).headers.location, '/', next);
  }
});

test('what only you may see isn’t kept by a proxy on the way', async () => {
  const cookie = cookieOf(await signIn()), version = (await ask('POST', '/api/sync', { headers: { cookie } })).json().ui;
  assert.match(t.picture, /\?v=/);
  for (const url of [t.picture, `/v/${version}/main.js`, '/', '/api/boards']) {
    const kept = (await ask('GET', url, { headers: { cookie } })).headers['cache-control'];
    assert.match(kept, /private|no-store/, url); assert.doesNotMatch(kept, /public/, url);
  }
});

test('another site’s page can do nothing in your name', async () => {
  const cookie = cookieOf(await signIn()), origin = 'https://evil.example', post = (url, headers) => ask('POST', url, { headers: { cookie, ...headers } });
  assert.equal((await post('/api/sync', { origin })).status, 403);
  assert.equal((await post('/api/sync', { origin: 'null' })).status, 403);
  assert.equal((await post('/api/sync', { origin: t.base })).status, 200);
  assert.equal((await post('/logout', { origin })).status, 403);
  assert.equal((await signIn({}, { ...from(), origin })).status, 403);
});

test('a passcode can’t be guessed at for long, and others aren’t kept out by it', async () => {
  const guesser = from(), guess = () => signIn({ passcode: 'wrong wrong' }, guesser);
  const all = await Promise.all(Array.from({ length: 14 }, guess));
  assert.deepEqual(all.map((r) => r.status).sort(), [...Array(10).fill(401), ...Array(4).fill(429)]);
  assert.ok(all.every((r) => !r.headers['set-cookie']));
  assert.equal((await signIn({}, guesser)).status, 429);
  // What the guesser says itself comes before what the proxy adds.
  assert.equal((await signIn({}, { 'x-forwarded-for': `203.0.113.9, ${guesser['x-forwarded-for']}` })).status, 429);
  assert.equal((await signIn()).status, 303);
  assert.equal((await signIn({ username: 'other' })).status, 401);
});

test('a key opens everything; the assistant on this computer has one by itself', async () => {
  assert.equal((await ask('GET', '/api/boards', { headers: bearer(key()) })).status, 200);
  assert.equal(await mcp(key()), 200);
  const p = spawn(board.BIN, ['mcp', '--port', t.server.port], { env: board.envFor({ config: t.config }) });
  const said = new Promise((r) => p.stdout.once('data', (d) => r(JSON.parse(d))));
  p.stdin.write(JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'list_boards', arguments: {} } }) + '\n');
  assert.ok((await said).result.content[0].text.includes(t.board)); p.kill();
});

const BACK = 'https://assistant.example/callback', verifier = crypto.randomBytes(32).toString('base64url');
const challenge = crypto.createHash('sha256').update(verifier).digest('base64url');
const register = (uris = [BACK], name = 'Robot') => ask('POST', '/oauth/register', {
  headers: { 'content-type': 'application/json' }, body: JSON.stringify({ client_name: name, redirect_uris: uris, token_endpoint_auth_method: 'none' }),
});
const wish = (client_id, more = {}) => ({
  response_type: 'code', client_id, redirect_uri: BACK, code_challenge: challenge, code_challenge_method: 'S256',
  state: 's&1', resource: t.base + '/mcp', ...more,
});
const allow = async (id, more) => ask('POST', '/oauth/authorize', { form: { ...wish(id, more), username: NAME, passcode: PASSCODE }, headers: from() });
const token = (form) => ask('POST', '/oauth/token', { form });
const trade = (client_id, code, more = {}) => token({
  grant_type: 'authorization_code', client_id, code, redirect_uri: BACK, code_verifier: verifier, ...more,
});
const refresh = (client_id, refresh_token) => token({ grant_type: 'refresh_token', client_id, refresh_token });
const codeIn = (r) => new URL(r.headers.location).searchParams.get('code');

test('an assistant finds its way in from the MCP server’s address alone', async () => {
  const PROXY = { host: 'boards.example.com', 'x-forwarded-proto': 'https' }, ORIGIN = 'https://boards.example.com';
  const no = await ask('POST', '/mcp', { ...RPC, headers: PROXY });
  const about = /resource_metadata="(.*?)"/.exec(no.headers['www-authenticate'])[1];
  assert.equal(about, ORIGIN + '/.well-known/oauth-protected-resource/mcp');
  const resource = (await ask('GET', new URL(about).pathname, { headers: PROXY })).json();
  assert.deepEqual([resource.resource, resource.authorization_servers], [ORIGIN + '/mcp', [ORIGIN]]);
  const server = (await ask('GET', '/.well-known/oauth-authorization-server', { headers: PROXY })).json();
  assert.equal(server.issuer, ORIGIN); assert.deepEqual(server.code_challenge_methods_supported, ['S256']);

  const registered = await register(); assert.equal(registered.status, 201);
  const id = registered.json().client_id, asked = await ask('GET', '/oauth/authorize?' + new URLSearchParams(wish(id)));
  assert.equal(asked.status, 200); assert.match(asked.text, /Let Robot in\?/); assert.match(asked.text, /<b>assistant\.example<\/b>/);
  assert.equal((await ask('POST', '/oauth/authorize', { form: { ...wish(id), username: NAME, passcode: 'wrong wrong' }, headers: from() })).status, 401);
  assert.equal((await ask('POST', '/oauth/authorize', { form: wish(id), headers: from() })).status, 401);
  const allowed = await allow(id), to = new URL(allowed.headers.location);
  assert.equal(to.origin + to.pathname, BACK); assert.equal(to.searchParams.get('state'), 's&1'); assert.equal(to.searchParams.get('iss'), t.base);

  const given = await trade(id, to.searchParams.get('code')), { access_token, refresh_token, expires_in } = given.json();
  assert.equal(given.status, 200); assert.equal(expires_in, 3600); assert.equal(given.headers['cache-control'], 'no-store');
  assert.equal(await mcp(access_token), 200);
  assert.equal((await ask('GET', '/api/settings', { headers: bearer(access_token) })).status, 401, 'only the MCP server');
  assert.equal(await mcp(refresh_token), 401); assert.equal(await mcp(id), 401);
  assert.equal((await ask('GET', '/', { headers: { cookie: 'filmothy=' + access_token } })).status, 401);
  assert.equal((await trade(id, to.searchParams.get('code'))).json().error, 'invalid_grant', 'a code works once');
});

test('signed in already, you only allow it', async () => {
  const cookie = cookieOf(await signIn()), { client_id } = (await register()).json(), url = '/oauth/authorize?' + new URLSearchParams(wish(client_id));
  assert.doesNotMatch((await ask('GET', url, { headers: { cookie } })).text, /type=password/);
  const post = (origin) => ask('POST', '/oauth/authorize', { form: wish(client_id), headers: { cookie, origin } });
  assert.equal((await post('https://evil.example')).status, 403);
  assert.ok(codeIn(await post(t.base)));
});

test('a code or a page that isn’t right gets nothing', async () => {
  const { client_id } = (await register()).json(), other = (await register([BACK], 'Other')).json().client_id;
  const wrongs = [[client_id, { code_verifier: 'x'.repeat(43) }], [client_id, { redirect_uri: BACK + '2' }], [other, {}]];
  for (const [who, more] of wrongs) {
    assert.equal((await trade(who, codeIn(await allow(client_id)), more)).json().error, 'invalid_grant', JSON.stringify(more));
  }
  for (const more of [{ redirect_uri: 'https://evil.example/' }, { client_id: 'a.b' }]) {
    const r = await allow(client_id, more); assert.deepEqual([r.status, r.headers.location], [400, undefined]);
  }
  for (const more of [{ code_challenge: '' }, { code_challenge_method: 'plain' }, { response_type: 'token' }, { resource: 'https://other.example/mcp' }]) {
    const said = new URL((await allow(client_id, more)).headers.location).searchParams;
    assert.ok(said.get('error') && !said.get('code'), JSON.stringify(more));
  }
  for (const uri of ['http://evil.example/', 'javascript:alert(1)', 'data:text/html,x', 'nonsense', 'https://a.example/#x']) {
    assert.equal((await register([uri])).status, 400, uri);
  }
  const named = (await register([BACK], '<img src=x>')).json().client_id;
  assert.ok(!(await ask('GET', '/oauth/authorize?' + new URLSearchParams(wish(named)))).text.includes('<img'));
});

test('a program on your computer may come back at any port', async () => {
  const { client_id } = (await register(['http://localhost/callback'])).json();
  assert.ok(codeIn(await allow(client_id, { redirect_uri: 'http://localhost:41234/callback' })));
  assert.equal((await allow(client_id, { redirect_uri: 'http://localhost:41234/other' })).status, 400);
});

test('an assistant stays signed in, and a refresh token used again ends that', async () => {
  const { client_id } = (await register()).json(), first = (await trade(client_id, codeIn(await allow(client_id)))).json().refresh_token;
  const second = (await refresh(client_id, first)).json(); assert.equal(await mcp(second.access_token), 200);
  assert.equal((await refresh(client_id, first)).status, 200, 'the answer may have been lost');
  await t.restart();
  const third = (await refresh(client_id, second.refresh_token)).json().refresh_token;
  const fourth = (await refresh(client_id, third)).json().refresh_token;
  assert.equal((await refresh(client_id, first)).json().error, 'invalid_grant');
  assert.equal((await refresh(client_id, fourth)).json().error, 'invalid_grant', 'nor does any other of them work now');
});

test('a new passcode signs everyone out, and signing in can be turned off', async () => {
  const cookie = cookieOf(await signIn()), old = key(), { client_id } = (await register()).json();
  const { access_token, refresh_token } = (await trade(client_id, codeIn(await allow(client_id)))).json();
  await turnOn('another passcode');
  assert.equal((await ask('GET', '/', { headers: { cookie } })).status, 401);
  assert.deepEqual([await mcp(old), await mcp(access_token)], [401, 401]);
  assert.equal((await refresh(client_id, refresh_token)).json().error, 'invalid_grant');
  assert.equal((await signIn()).status, 401);
  auth(['off']); await t.restart();
  assert.equal((await t.get('/api/boards')).length, 1);
});

test('when who may sign in can’t be read, it doesn’t start open', async () => {
  await t.stop(); fs.writeFileSync(settings('auth.json'), '{"username": "ma');
  await assert.rejects(t.start(), /is damaged/);
  fs.rmSync(settings('auth.json')); await t.start();
});
