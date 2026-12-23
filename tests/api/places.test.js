// Where things are put: a zone, beside an item, at a spot. The same for assistants, scripts and uploads.
const { test } = require('node:test');
const { setup, png, assert } = require('./helpers');
const t = setup({ name: 'Film' });
const places = async (query) => (await t.get('/items?limit=1000&' + query)).items.map((i) => [i.x, i.y]);

test('a zone is filled across, then down', async () => {
  await t.edit({ op: 'add_zone', tag: 'Coal', page: 'Default', x: 0, y: 0, width: 1000, height: 300 });
  for (let n = 0; n < 3; n++) await t.edit({ op: 'add_text', text: `note ${n}`, width: 280, to: { zone: 'Coal' } });
  assert.deepEqual(await places('tag=Coal'), [[24, 24], [328, 24], [632, 24]]);
  const one = await t.text('from a script', { zone: 'Coal', w: 280 });
  assert.ok(one.x === 24 && one.y > 24, 'the next row');
  await t.mcpRefused(/no free spot of 280×900 px in the zone "Coal"|no free spot/, 'edit_board',
    { ops: [{ op: 'add_text', texts: Array(40).fill('x'), columns: 1, width: 280, to: { zone: 'Coal' } }] });
  assert.match(await t.edit({ op: 'move', items: [one.n], to: { zone: 'Coal' } }), /24,/, 'it isn’t in its own way');
});

test('a place no page has is refused, and nothing hangs', async () => {
  const a = await t.text('here', { x: 0, y: 2000 }), refused = (about, op) => t.mcpRefused(about, 'edit_board', { ops: [op] });
  await refused(/`gap` is 0 or more/, { op: 'add_text', text: 'over it', to: { below: a.n, gap: -10 } });
  await t.refused(400, /`gap` is 0 or more/, 'POST', '/texts', { text: 'x', right_of: a.n, gap: -1 });
  for (const op of [
    { op: 'move', items: [a.n], by: [1.5e308, 0] }, { op: 'add_text', text: 'x', to: { x: 0, y: 1e18 } },
    { op: 'update', items: [a.n], width: 1e300 }, { op: 'add_zone', tag: 'Far', x: 1e12, y: 0, width: 100, height: 100 },
  ]) await refused(/px is too far/, op);
  await t.refused(400, /px is too far/, 'PATCH', '/items/' + a.n, { x: 1e300 });
  assert.equal((await t.item(a.n)).x, 0);
  assert.ok((await t.get('/items')).total > 0);
  await refused(/say one place/, { op: 'add_text', text: 'x', to: { zone: 'Coal', x: 5, y: 5 } });
});

test('shown by what they are: what’s there already isn’t shown again', async () => {
  const [a, b] = [await t.text('one'), await t.text('two')];
  await t.edit({ op: 'add_page', page: 'B' }, { op: 'add_page', page: 'C' }, { op: 'update', items: [a.n, b.n], add_tags: ['Zed'] },
    { op: 'show', items: [a.n], to: { page: 'B' } });
  assert.match(await t.edit({ op: 'show', items: { tag: 'Zed' }, to: { page: 'C' } }), /showed 2 on C too.*; 1 left out/);
  const c = await t.text('three'); await t.edit({ op: 'update', items: [c.n], add_tags: ['Zed'] });
  assert.match(await t.edit({ op: 'show', items: { tag: 'Zed' }, to: { page: 'C' } }), /showed 1 on C too/);
  await t.mcpRefused(/they're all already on the page "C"/, 'edit_board', { ops: [{ op: 'show', items: { tag: 'Zed' }, to: { page: 'C' } }] });
  assert.equal((await t.get('/items?page=C')).total, 3);
});

test('an upload goes beside an item too', async () => {
  const under = await t.text('a heading', { page: 'B', x: 700, y: 700 }), up = await t.upload(png(40, 30), `name=a.png&below=${under.n}&gap=5`);
  assert.ok(up.page === under.page && up.x === 700 && up.y > 700, JSON.stringify(up));
  await t.refused(400, /unknown field `belo`/, 'POST', '/images?belo=4', png(40, 30));
});

test('moving a zone takes along the items said by number', async () => {
  const a = await t.text('along', { x: 5000, y: 0 }), z = await t.post('/zones', { tag: 'Z', x: 6000, y: 0, w: 100, h: 100 });
  await t.patch('/zones/' + z.id, { x: 6100, items: [a.n] });
  assert.equal((await t.item(a.n)).x, 5100);
  await t.refused(404, /no item #99999/, 'PATCH', '/zones/' + z.id, { x: 0, items: [99999] });
});

test('a list says where the page’s zones are, once', async () => {
  const all = await t.mcp('get_items', { page: 'Default', from: 1 });
  assert.match(all, /^\d+ texts on Default.*\nZones: Coal 0,0 1000×300; Z 6100,0 100×100\n/);
  assert.match(await t.mcp('get_items', { tag: 'Coal' }), /^\d+ texts on Default.*\nZones: Coal on Default 0,0 1000×300\n/);
  assert.doesNotMatch(await t.mcp('get_items', { text: 'note', page: 'Default' }), /Zones:/);
});
