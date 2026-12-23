const { test } = require('node:test'), { setup, assert } = require('./helpers');
const t = setup({ name: 'docs' });

test('every endpoint it describes exists, and answers a wrong call with a reason', async () => {
  const doc = await t.get('/openapi.json');
  const spare = (await t.post('/api/boards', { name: 'spare' })).id; await t.open('docs');
  for (const [path, methods] of Object.entries(doc.paths)) for (const [m, o] of Object.entries(methods)) {
    assert.ok(o.summary && o.responses, `${m} ${path} is described`);
    if (path === '/api/sync') continue;   // takes anything
    const body = ['post', 'patch', 'put'].includes(m) ? '{' : undefined;
    const at = path.replace(/\{board\}$/, spare).replace('{board}', t.board).replace(/\{\w+\}/g, 'nope');
    const r = await t.call(m.toUpperCase(), at, body, { 'content-type': 'application/json' });
    assert.notEqual(r.status, 405, `${m} ${path} exists`); assert.notEqual(r.body?.error, 'no such endpoint', `${m} ${path} exists`);
    assert.ok(r.status < 500, `${m} ${path}: ${r.status}`);
  }
});

test('in short: every request and every kind of edit on a line, with what it takes', async () => {
  const doc = await t.get('/openapi.json'), short = await (await fetch(t.base + '/api')).text();
  for (const [path, methods] of Object.entries(doc.paths)) for (const [m, o] of Object.entries(methods)) {
    const line = short.split('\n').find((l) => l.startsWith(`${m.toUpperCase()} ${path}`) && !/[/\w]/.test(l[`${m} ${path}`.length]));
    assert.ok(line?.includes(o.summary), `${m} ${path}`);
    for (const p of (o.parameters ?? []).filter((p) => p.in === 'query')) assert.match(line, new RegExp(`[?&]${p.name}\\b`));
  }
  for (const e of ['Edit', 'Op'].flatMap((n) => doc.components.schemas[n].oneOf)) assert.match(short, new RegExp(`^  ${e.properties.op.enum[0]} \\{`, 'm'));
  assert.match(short, /^ {2}add_text \{above\?.* text\?/m); assert.match(short, /^ {2}move \{.*\bitems, to\?/m);
  assert.ok(short.length < 16000, `${short.length}`);
  // An agent that opens the whole description sees its first 2000 characters.
  assert.match((await (await fetch(t.base + '/openapi.json')).text()).slice(0, 2000), /GET \/api`.*\?text=.*\/edits`/s);
});

test('what it says is in a path is in it, and the rest isn’t needed', async () => {
  const doc = await t.get('/openapi.json');
  for (const [path, methods] of Object.entries(doc.paths)) for (const [m, o] of Object.entries(methods)) for (const p of o.parameters ?? []) {
    assert.equal(p.in === 'path', path.includes(`{${p.name}}`), `${m} ${path}: ${p.name} is in ${p.in}`);
  }
  await t.refused(400, /unknown field `bogus`/, 'GET', '/items?bogus=1');
  await t.refused(400, /kind/, 'GET', '/items?kind=picture');
});

test('everything it refers to is in it', async () => {
  const doc = await t.get('/openapi.json'), refs = new Set([...JSON.stringify(doc).matchAll(/"#\/components\/schemas\/([^"]+)"/g)].map((m) => m[1]));
  assert.ok(refs.size > 10); assert.deepEqual([...refs].filter((r) => !doc.components.schemas[r]), []);
});

test('what the board answers has the fields it promises', async () => {
  const { schemas } = (await t.get('/openapi.json')).components;
  const required = (s) => s.required ?? s.allOf.flatMap((part) => part.required ?? []);
  const has = (name, o) => { for (const k of required(schemas[name])) assert.ok(k in o, `${name}.${k}`); };
  const i = await t.text('x'); has('Item', i);
  has('BoardOut', await t.get(''));
  has('BoardSummary', (await t.get('/api/boards'))[0]);
  has('SyncOut', await t.sync()); await t.sync('?tab=x'); has('ScreenOut', (await t.get('/api/screens'))[0]);
  has('GenerationsOut', await t.get('/generations'));
  has('ItemsOut', await t.get('/items'));
  has('VideoModel', (await t.get('/api/videos/models'))[0]); has('ImageModel', (await t.get('/api/images/models'))[0]);
  has('Zone', await t.post('/zones', { tag: 'a', x: 0, y: 0, w: 50, h: 50 }));
  has('Page', await t.post('/pages', { name: 'p' }));
  has('DeletedOut', await t.delete('/items/' + i.id));
});
