// MCP: the protocol, and every tool. What tools do underneath is the same as in the API, so
// here it's about what an assistant sees: names instead of ids, short answers, clear refusals.
const { test } = require('node:test'), { spawn } = require('child_process'), path = require('path'), readline = require('readline');
const { setup, file, png, mp4, wait, assert } = require('./helpers'), { BIN, envFor, freePort } = require('../lib/board');
const t = setup({ name: 'Board' });
const ask = (method, params, id = 1) => t.rpc({ jsonrpc: '2.0', id, method, params }).then((r) => r.body);
let tools, text, pic, clip;

test('the protocol', async () => {
  const hello = await ask('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'test', version: '1' } });
  assert.deepEqual([hello.id, hello.result.protocolVersion, hello.result.serverInfo.name], [1, '2025-06-18', 'moodboard']);
  assert.match(hello.result.instructions, /mood board/);
  assert.match((await ask('initialize', { protocolVersion: '1999-01-01' })).result.protocolVersion, /^20\d\d-/);   // (the newest it knows)
  assert.deepEqual((await ask('ping')).result, {});
  assert.equal((await ask('resources/list')).error.code, -32601);
  const said = await t.rpc({ jsonrpc: '2.0', method: 'notifications/initialized' });
  assert.deepEqual([said.status, said.body.length], [202, 0]);
  const garbage = await t.rpc('{nope'); assert.deepEqual([garbage.status, garbage.body.error.code], [400, -32700]);
  const batch = (await t.rpc([{ jsonrpc: '2.0', id: 'a', method: 'ping' }, { jsonrpc: '2.0', method: 'x' }, { jsonrpc: '2.0', id: 2, method: 'ping' }])).body;
  assert.deepEqual(batch.map((r) => r.id), ['a', 2]);
  assert.equal((await t.call('GET', '/mcp')).status, 405);
});

test('tools say what they take', async () => {
  tools = (await ask('tools/list')).result.tools;
  assert.equal(new Set(tools.map((x) => x.name)).size, tools.length);
  for (const { name, description, inputSchema: s, annotations } of tools) {
    assert.ok(description.length > 10 && s.type === 'object' && annotations, name);
    for (const r of s.required || []) assert.ok(s.properties[r], `${name}: ${r} is required but not described`);
    // Each thing that's required is asked for, by name.
    if (s.required?.length && !name.startsWith('generate_')) { const r = await t.tool(name, {}); assert.ok(r.isError && /missing/.test(r.content[0].text), name + ': ' + r.content[0].text); }
  }
  t.called.clear();
  await t.mcpRefused(/unknown tool `nope`/, 'nope'); t.called.clear();
});

test('boards', async () => {
  assert.equal((await t.mcp('create_board', { name: 'Other' })).name, 'Other');
  assert.deepEqual((await t.mcp('list_boards')).map((b) => [b.name, b.items, !!b.open]).sort(), [['Board', 0, false], ['Other', 0, true]]);
  assert.deepEqual(await t.mcp('rename_board', { board: 'Other', name: 'Another' }), { board: 'Another' });
  assert.deepEqual(await t.mcp('delete_board', { board: 'Another' }), { deleted: 'Another' });
  await t.mcpRefused(/no board called/, 'open_board', { name: 'Another' });
  assert.equal((await t.mcp('open_board', { name: 'Board' })).name, 'Board');
});

test('add and look at items', async () => {
  const long = 'word '.repeat(100).trim();
  text = await t.mcp('add_text', { text: long, x: 0, y: 0, width: 300, font_size: 20 });
  pic = await t.mcp('add_image_from_base64', { data: 'data:image/png;base64,' + png(80, 40).toString('base64'), filename: 'sea.png', caption: 'Sea', x: 400, y: 0 });
  assert.deepEqual([pic.kind, pic.x, pic.width, pic.height, pic.caption], ['image', 400, 300, 150, 'Sea']);
  clip = (await t.upload(mp4(), 'name=clip.mp4&x=800&y=0')).id;   // (one the server can't read: its still comes from a browser)
  const page = await t.mcp('get_page');
  const brief = page.items.find((i) => i.id === text.id);
  assert.ok(page.page === 'Default' && page.items.length === 3 && brief.text.length <= 201 && brief.text_truncated);
  for (const left of ['priority', 'caption', 'tags', 'zone_tags']) assert.ok(!(left in brief), left);
  assert.equal((await t.mcp('get_page', { full_text: true })).items.find((i) => i.id === text.id).text, long);
  assert.equal((await t.mcp('get_item', { id: text.id })).text, long);
  await t.mcpRefused(/no page called "x" \(pages: Default\)/, 'get_page', { page: 'x' });
  await t.mcpRefused(/not valid base64/, 'add_image_from_base64', { data: '***' });
  await t.mcpRefused(/not a supported image/, 'add_image_from_base64', { data: 'aGVsbG8=' });
  await t.mcpRefused(/URL/, 'add_image_from_url', { url: 'nope' });
  const linked = await t.mcp('add_image_from_url', { url: `${t.base}/files/${(await t.item(pic.id)).file}`, x: 0, y: 900 });   // (its own picture, for a link)
  await t.mcp('delete_item', { id: linked.id });
});

test('view images', async () => {
  const kinds = (r) => r.content.map((c) => c.type);
  assert.deepEqual(kinds(await t.tool('view_images')), ['text', 'image']);   // (the video has no still yet)
  assert.match((await t.tool('view_images', { ids: [clip, text.id] })).content.map((c) => c.text).join(), /no still to show yet.*not an image/s);
  await t.looked(clip);
  await t.post(`/api/items/${clip}/poster`, file('still.jpg'));
  const r = await t.tool('view_images');
  assert.deepEqual(kinds(r), ['text', 'image', 'text', 'image']);
  assert.match(r.content[0].text, new RegExp(`Image ${pic.id} at \\(400, 0\\), 300px wide, caption: "Sea"`));
  assert.deepEqual([r.content[1].mimeType, r.content[3].mimeType], ['image/png', 'image/jpeg']);
  assert.ok(Buffer.from(r.content[1].data, 'base64').equals(png(80, 40)) && Buffer.from(r.content[3].data, 'base64').equals(file('still.jpg')));
  assert.match((await t.tool('view_images', { limit: 1 })).content.at(-1).text, /Showing 1 of 2/);
});

test('change items', async () => {
  const i = await t.mcp('update_item', { id: text.id, text: 'short', x: 12.4, width: 200, priority: 'disabled', tags: ['New tag', 'Second'], bring_to_front: true });
  assert.deepEqual([i.text, i.x, i.width, i.priority, i.tags], ['short', 12, 200, 'disabled', ['New tag', 'Second']]);   // (tags by name, made if needed)
  assert.ok(i.z > (await t.item(clip)).z);
  assert.equal((await t.mcp('update_item', { id: pic.id, caption: '' })).caption ?? '', '');
  await t.mcpRefused(/disabled or default/, 'update_item', { id: text.id, priority: 'urgent' });
  await t.mcpRefused(/no such item/, 'update_item', { id: 'nope', x: 1 });
});

test('pages, and one item on several', async () => {
  assert.deepEqual(await t.mcp('create_page', { name: 'Film' }), { page: 'Film' });
  const c = await t.mcp('show_on_page', { id: pic.id, page: 'film', width: 100 });
  assert.deepEqual([c.page, c.width, c.also_on.map((p) => p.page)], ['Film', 100, ['Default']]);
  assert.equal((await t.mcp('get_board')).pages.find((p) => (p.name ?? p.page) === 'Film').images, 1);
  assert.deepEqual(await t.mcp('delete_item', { id: c.id }), { deleted: c.id, still_on: ['Default'] });
  await t.mcp('add_text', { text: 'there', page: 'Film' });
  assert.deepEqual(await t.mcp('rename_page', { page: 'Film', name: 'Cinema' }), { page: 'Cinema' });
  assert.deepEqual(await t.mcp('delete_page', { page: 'Cinema' }), { deleted: true, removed_items: 1 });
  await t.mcpRefused(/at least one page/, 'delete_page', { page: 'Default' });
});

test('tags and zones', async () => {
  assert.deepEqual(await t.mcp('create_tag', { name: 'Old', color: 'red' }), { name: 'Old', color: 'red' });
  assert.deepEqual(await t.mcp('update_tag', { tag: 'old', name: 'Old takes', skip: true }), { name: 'Old takes', color: 'red', skip: true });
  await t.mcpRefused(/unknown colour/, 'create_tag', { name: 'x', color: 'mauve' });
  const z = await t.mcp('create_zone', { tag: 'Old takes', x: 380, y: -20, width: 350, height: 400 });
  assert.deepEqual([z.tag, z.page, z.items_with_tag, z.skip], ['Old takes', 'Default', 1, true]);
  const page = await t.mcp('get_page');
  assert.ok(!page.items.some((i) => i.id === pic.id)); assert.deepEqual(page.left_out, [{ tag: 'Old takes', items: 1 }]);
  assert.deepEqual((await t.mcp('get_page', { tag: 'Old takes' })).items.map((i) => i.id), [pic.id]);
  assert.equal((await t.mcp('get_page', { all: true })).items.length, 3);
  assert.ok((await t.mcp('get_page', { untagged: true })).items.every((i) => i.id === clip));
  await t.mcp('update_zone', { id: z.id, x: 1380, move_items: true });
  assert.equal((await t.mcp('get_item', { id: pic.id })).x, 1400);
  const put = await t.mcp('add_text', { text: 'in', width: 100, zone: 'Old takes' }); assert.deepEqual(put.zone_tags, ['Old takes']);
  await t.mcp('delete_item', { id: put.id });
  assert.deepEqual(await t.mcp('delete_zone', { id: z.id }), { deleted: z.id });
  await t.mcpRefused(/no such zone/, 'delete_zone', { id: z.id });
});

test('a large page with zones: an overview instead of its items', async () => {
  await t.mcp('create_page', { name: 'Large' });
  await Promise.all([...Array(101).keys()].map((n) => t.text('n' + n, { page: 'Large', x: (n % 10) * 200, y: Math.floor(n / 10) * 100, w: 100 })));
  assert.equal((await t.mcp('get_page', { page: 'Large' })).items.length, 101);
  await t.mcp('create_zone', { tag: 'Top', page: 'Large', x: -10, y: -10, width: 3000, height: 200 });
  const o = await t.mcp('get_page', { page: 'Large' });
  assert.ok(!o.items && /101 items/.test(o.overview));
  assert.deepEqual([o.tags.find((x) => x.tag === 'Top').items, o.untagged.items], [20, 81]);
  assert.equal((await t.mcp('get_page', { page: 'Large', tag: 'Top' })).items.length, 20);
});

test('generate', async () => {
  const models = await t.mcp('list_image_models', { references: true, search: 'NANO' });
  assert.deepEqual(models, [{ id: 'google/gemini-3.1-flash-image', name: 'Google: Nano', aspect_ratios: '1:1', max_references: 4 }]);
  const i = await t.mcp('generate_image', { prompt: '@Image1 at night', references: [pic.id], x: 0, y: 3000 });
  assert.deepEqual([i.kind, i.cost_usd, t.openrouter.asked.at(-1).prompt], ['image', .04, 'Image 1 at night']);
  assert.ok((await t.mcp('get_item', { id: i.id })).generation);
  await t.mcpRefused(/no item nope/, 'generate_image', { prompt: 'x', references: ['nope'] });
  const veo = (await t.mcp('list_video_models')).find((m) => m.id === 'google/veo-3.1-fast'); assert.ok(veo.durations.join() === '4,6,8' && !veo.description);
  await t.mcpRefused(/it takes 4, 6, 8 seconds/, 'generate_video', { prompt: 'x', model: veo.id, duration: 5 });
  const g = await t.mcp('generate_video', { prompt: 'waves', model: veo.id, first_frame: pic.id, duration: 6 });
  assert.deepEqual([g.status, g.video_seconds], ['running', 6]);
  const d = await t.mcp('check_generation', { id: g.id });   // (waits for it)
  assert.deepEqual([d.status, d.media, d.cost_usd], ['ok', 'video', .5]);
  const f = await t.mcp('check_generation', { id: (await t.mcp('generate_video', { prompt: 'FAIL ' + 'long '.repeat(60), model: veo.id })).id });
  assert.deepEqual([f.status, f.error], ['failed', 'Generated video rejected by content moderation.']);
  assert.deepEqual(await t.mcp('dismiss_generation', { id: f.id }), { dismissed: f.id });
  const list = await t.mcp('list_generations', { limit: 1 });
  assert.deepEqual([list.count, list.failed, list.total_cost_usd, list.generations.map((x) => x.id), list.generations[0].prompt.length <= 121], [3, 1, .54, [f.id], true]);
  assert.match(list.more, /newest 1 of 3/);
  await t.mcpRefused(/no generation nope/, 'check_generation', { id: 'nope' });
});

// (search has a file of its own: search.test.js)
// (the timeline tools are used in timelines.test.js)
const ELSEWHERE = ['search', 'create_timeline', 'get_timeline', 'edit_timeline', 'view_timeline', 'timeline_levels', 'render_timeline', 'check_render'];
test('every tool was used here', () => assert.deepEqual(tools.map((x) => x.name).filter((n) => !t.called.has(n) && !ELSEWHERE.includes(n)), []));

// ---------- over stdin and stdout ----------

async function stdio(port, env, use) {
  const p = spawn(BIN, ['mcp', '--port', port], { env, stdio: ['pipe', 'pipe', 'ignore'] }), lines = readline.createInterface({ input: p.stdout })[Symbol.asyncIterator]();
  const say = (m) => p.stdin.write((typeof m === 'string' ? m : JSON.stringify(m)) + '\n');
  try { await use(say, async () => JSON.parse((await Promise.race([lines.next(), wait(8000).then(() => { throw Error('no answer'); })])).value)); }
  finally { p.stdin.end(); if (!(await Promise.race([new Promise((r) => p.on('exit', () => r(true))), wait(3000)]))) { p.kill('SIGKILL'); assert.fail('it doesn’t end with its input'); } }
}
const listBoards = { jsonrpc: '2.0', id: 7, method: 'tools/call', params: { name: 'list_boards' } };

test('stdio: uses the app that’s running', () => stdio(t.server.port, envFor({ config: t.config, openrouter: t.openrouter.base }), async (say, hear) => {
  say({ jsonrpc: '2.0', method: 'notifications/initialized' }); say(''); say(listBoards);
  const r = await hear(); assert.equal(r.id, 7); assert.match(r.result.content[0].text, /"name":"Board"/);
  say('{nope'); assert.equal((await hear()).error.code, -32700);
}));

test('stdio: starts by itself if it isn’t', async () => {
  const library = path.join(t.tmp, 'alone'), env = { ...envFor({ config: path.join(t.tmp, 'alone-config'), openrouter: t.openrouter.base }), MOODBOARD_LIBRARY: library };
  await stdio(await freePort(), env, async (say, hear) => {
    say({ ...listBoards, params: { name: 'create_board', arguments: { name: 'Alone' } } }); await hear();
    say(listBoards); assert.deepEqual(JSON.parse((await hear()).result.content[0].text), [{ name: 'Alone', items: 0, open: true }]);
  });
});
