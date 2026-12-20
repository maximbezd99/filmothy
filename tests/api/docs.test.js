// The API's own description, /openapi.json, says what's really there.
const { test } = require('node:test'), { setup, assert } = require('./helpers');
const t = setup({ name: 'docs' });

test('every endpoint it describes exists, and answers a wrong call with a reason', async () => {
  const doc = await t.get('/openapi.json');
  for (const [path, methods] of Object.entries(doc.paths)) for (const [m, o] of Object.entries(methods)) {
    assert.ok(o.summary && o.responses, `${m} ${path} is described`);
    if (path === '/api/close' || path === '/api/sync') continue;   // (takes anything)
    const r = await t.call(m.toUpperCase(), path.replace(/\{\w+\}/g, 'nope'), ['post', 'patch', 'put'].includes(m) ? '{' : undefined, { 'content-type': 'application/json' });
    assert.notEqual(r.status, 405, `${m} ${path} exists`); assert.notEqual(r.body?.error, 'no such endpoint', `${m} ${path} exists`);
    assert.ok(r.status < 500, `${m} ${path}: ${r.status}`);
  }
});

test('everything it refers to is in it', async () => {
  const doc = await t.get('/openapi.json'), refs = new Set([...JSON.stringify(doc).matchAll(/"#\/components\/schemas\/([^"]+)"/g)].map((m) => m[1]));
  assert.ok(refs.size > 10); assert.deepEqual([...refs].filter((r) => !doc.components.schemas[r]), []);
});

test('what the board answers has the fields it promises', async () => {
  const { schemas } = (await t.get('/openapi.json')).components, has = (name, o) => { for (const k of schemas[name].required) assert.ok(k in o, `${name}.${k}`); };
  const i = await t.text('x'); has('Item', i);
  has('BoardOut', await t.get('/api/board')); has('BoardSummary', (await t.get('/api/boards'))[0]); has('SyncOut', await t.post('/api/sync')); has('GenerationsOut', await t.get('/api/generations')); has('ItemsOut', await t.get('/api/items'));
  has('VideoModel', (await t.get('/api/videos/models'))[0]); has('ImageModel', (await t.get('/api/images/models'))[0]);
  has('Zone', await t.post('/api/zones', { tag: 'a', x: 0, y: 0, w: 50, h: 50 })); has('Page', await t.post('/api/pages', { name: 'p' })); has('DeletedOut', await t.delete('/api/items/' + i.id));
});
