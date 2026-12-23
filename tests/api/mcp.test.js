// What an assistant sees and can do over MCP. Its edits of the board: edits.test.js.
const { test } = require('node:test'), { spawn } = require('child_process'), path = require('path'), readline = require('readline');
const { setup, file, png, mp4, wait, assert } = require('./helpers'), { BIN, envFor } = require('../lib/board');
const t = setup({ name: 'Board' });
const ask = (method, params, id = 1) => t.rpc({ jsonrpc: '2.0', id, method, params }).then((r) => r.body);
const kinds = (r) => r.content.map((c) => c.type).join();
let tools, text, pic, clip;

test('the protocol', async () => {
  const hello = await ask('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'test', version: '1' } });
  assert.deepEqual([hello.id, hello.result.protocolVersion, hello.result.serverInfo.name], [1, '2025-06-18', 'filmothy']);
  assert.match(hello.result.instructions, /mood board/);
  assert.match((await ask('initialize', { protocolVersion: '1999-01-01' })).result.protocolVersion, /^20\d\d-/);
  assert.deepEqual((await ask('ping')).result, {});
  assert.equal((await ask('resources/list')).error.code, -32601);
  const said = await t.rpc({ jsonrpc: '2.0', method: 'notifications/initialized' });
  assert.deepEqual([said.status, said.body.length], [202, 0]);
  const garbage = await t.rpc('{nope'); assert.deepEqual([garbage.status, garbage.body.error.code], [400, -32700]);
  const batch = (await t.rpc([{ jsonrpc: '2.0', id: 'a', method: 'ping' }, { jsonrpc: '2.0', method: 'x' }, { jsonrpc: '2.0', id: 2, method: 'ping' }])).body;
  assert.deepEqual(batch.map((r) => r.id), ['a', 2]);
  assert.equal((await t.call('GET', '/mcp')).status, 405);
});

test('tools say what they take, and refuse anything else', async () => {
  tools = (await ask('tools/list')).result.tools;
  assert.equal(new Set(tools.map((x) => x.name)).size, tools.length);
  for (const { name, description, inputSchema: s, annotations } of tools) {
    assert.ok(description.length > 10 && s.type === 'object' && annotations, name);
    for (const r of s.required || []) assert.ok(s.properties[r], `${name}: ${r} is required but not described`);
    await t.mcpRefused(/there's no `nope`/, name, { nope: 1 });
    const other = (s.required || []).filter((r) => r !== 'board');
    if (other.length) await t.mcpRefused(/missing/, name, {});
    if (!s.required?.includes('board')) continue;
    assert.equal(s.properties.board.type, 'string');
    for (const board of [undefined, '', null]) {
      await t.mcpRefused(new RegExp(`nothing was done: ${name} needs \`board\`, .* Boards:\n- \\w+ "Board": 0 items`), name, { board });
    }
  }
  await t.mcpRefused(/unknown tool `get_page` \(closest: .*get_board/, 'get_page');
  await t.mcpRefused(/`limit` is a whole number, not "many"/, 'search', { query: 'x', limit: 'many' });
  await t.mcpRefused(/`kind` is one of "image", .*not "photo"/, 'get_items', { kind: 'photo' });
  await t.mcpRefused(/`limit` is at least 1 and at most 48, not 900/, 'view_images', { limit: 900 });
  t.called.clear();
});

test('boards', async () => {
  assert.match(await t.mcp('create_board', { name: 'Other', pages: ['Script', 'Takes'] }),
    /^Board \w+ "Other": 0 items on 2 pages.*- Script: empty\n- Takes: empty/s);
  const board = await t.id('Other');
  assert.deepEqual((await t.mcp('list_boards')).split('\n').sort(), [`- ${board} "Other": 0 items`, `- ${t.board} "Board": 0 items`, 'Boards:'].sort());
  assert.equal(await t.mcp('rename_board', { board, new_name: 'Another' }), `The board ${board} is called "Another" now`);
  assert.equal(await t.mcp('delete_board', { board }), "Deleted: it's in the trash for 7 days");
  await t.mcpRefused(/"Another" was deleted/, 'get_board', { board });
  for (const pages of [['A', 'B', 'a'], ['A', ''], ['x'.repeat(61)]]) await t.mcpRefused(/page/, 'create_board', { name: 'Half', pages });
  assert.doesNotMatch(await t.mcp('list_boards'), /Half/);
  assert.match(await t.mcp('get_board'), /^Board \w+ "Board": 0 items on 1 page, revision \d+\. Its files are in .*Board\nPages:\n- Default: empty$/);
});

test('items by number: a line each, or all of one', async () => {
  const long = 'word '.repeat(100).trim();
  text = t.number(await t.edit({ op: 'add_text', text: long, to: { x: 0, y: 0 }, width: 300, font_size: 20 }));
  const src = 'data:image/png;base64,' + png(80, 40).toString('base64');
  const said = await t.mcp('add_media', { files: [{ src, caption: 'Sea' }], to: { x: 400, y: 0 } });
  pic = t.number(said); assert.match(said, new RegExp(`#${pic} image on Default 400,0 300×150 "Sea"`));
  // One the server can't read: its still comes from a browser.
  clip = (await t.upload(mp4(), 'name=clip.mp4&x=800&y=0')).n;
  const all = await t.mcp('get_items', { page: 'default' });
  assert.match(all, /^1 image, 1 video, 1 text on Default\. Texts are 20px/);
  assert.match(all, new RegExp(`\n#${text} text 0,0 300×~\\d+ "(word )+word?…" \\(\\+\\d+\\)\n`));
  assert.ok(!all.includes(long) && !/undefined|null|default/.test(all));
  for (const items of [[text], text, `#${text}`, [String(text)]]) assert.ok((await t.mcp('get_items', { items })).includes(long));
  assert.ok((await t.mcp('get_items', { full: true })).includes(long));
  assert.equal((await t.get('/items/' + text)).text, long);
  assert.match(await t.mcp('get_items', { kind: 'image' }), /^1 image on Default\n#\d+ image/);
  assert.match(await t.mcp('get_items', { text: 'nowhere' }), /^Nothing matches/);
  await t.mcpRefused(/no page called "x" on the board Board \(pages: Default\)/, 'get_items', { page: 'x' });
  await t.mcpRefused(/no item #999/, 'get_items', { items: [text, 999] });
  await t.mcpRefused(/not both/, 'get_items', { items: [text], page: 'Default' });
});

test('files from anywhere', async () => {
  await t.mcpRefused(/not a supported image/, 'add_media', { files: [{ src: 'data:image/png;base64,aGVsbG8=' }] });
  await t.mcpRefused(/nope/, 'add_media', { files: [{ src: 'nope' }] });
  const link = t.base + t.fileUrl((await t.item(pic)).file), local = path.join(__dirname, '../files/tall.png');
  const said = await t.mcp('add_media', { files: [{ src: link }, { src: local, caption: 'tall' }], to: { below: text }, columns: 2, width: 100 });
  assert.match(said, /"tall"/);
  const two = said.match(/#\d+/g).slice(0, 2).map((n) => +n.slice(1)), at = await Promise.all(two.map(t.item));
  assert.ok(at[0].y === at[1].y && at[1].x >= at[0].x + 100 && at[0].w === 100);
  await t.edit({ op: 'delete', items: two });
});

test('pictures: one, or many on a sheet; a page as it is laid out', async () => {
  await t.mcpRefused(/the server can't read: it has a still once .*is a text: get_items shows it/, 'view_images', { items: [clip, text] });
  await t.looked(clip);
  await t.post(`/items/${clip}/poster`, file('still.jpg'));
  const sheet = await t.tool('view_images', { page: 'Default' });
  assert.equal(kinds(sheet), 'text,image');
  assert.match(sheet.content[0].text, new RegExp(`^Left to right, then down: #${pic} "Sea", #${clip}`));
  assert.match((await t.tool('view_images', { limit: 1 })).content[0].text, /1 to 1 of 2: go on with from: 2/);
  assert.match((await t.tool('view_images', { limit: 1, from: 2 })).content[0].text, new RegExp(`#${clip} video`));
  const map = await t.tool('view_page', { page: 'Default' });
  assert.ok(kinds(map) === 'text,image' && /^Default: .* 3 items/.test(map.content[0].text));
  assert.equal((await t.call('GET', '/pages/Default/view?within=0,0,500,500')).headers.get('content-type'), 'image/jpeg');
  await t.mcpRefused(/above 0/, 'view_page', { within: [0, 0, 0, 5] });
});

test('a large page: its headings, then a part of it; lists go on where they stopped', async () => {
  await t.post('/pages', { name: 'Large' });
  await t.post('/edits', { ops: [1, 2, 3].flatMap((s) => [
    { op: 'add_text', text: `Scene ${s}`, font_size: 60, to: { page: 'Large', x: 0, y: s * 10000 } },
    { op: 'add_text', texts: Array.from({ length: 90 }, (_, n) => `S${s} shot ${n + 1}, ${'wide on the wet stones '.repeat(4)}`), to: { page: 'Large', x: 0,
      y: s * 10000 + 200 }, columns: 6 },
  ]) });
  const outline = await t.mcp('get_items', { page: 'Large' });
  assert.match(outline, /^Large: 273 texts \(273\), too many to list at once.*Headings \(3\).*"Scene 1".*: 90 items/s);
  assert.ok(outline.length < 1500);
  const part = await t.mcp('get_items', { page: 'Large', under: 'Scene 2' });
  assert.ok(part.length < 12_500 && /S2 shot 1,/.test(part) && !/S1 shot|S3 shot/.test(part));
  const seen = new Set();
  for (let from = 1; from;) {
    const said = await t.mcp('get_items', { page: 'Large', from });
    for (const n of said.match(/^#\d+/gm)) { assert.ok(!seen.has(n), n + ' twice'); seen.add(n); }
    from = +(/go on with from: (\d+)/.exec(said) || [])[1];
  }
  assert.equal(seen.size, 273);
  assert.match(await t.mcp('get_items', { text: 'S2 shot 7' }), /^1 text on Large\. .*\n.*"S2 shot 7, wide/);
  await t.mcpRefused(/only 273 items/, 'get_items', { page: 'Large', from: 900 });
});

test('a tag marked skip: left out, and said so', async () => {
  await t.post('/tags', { name: 'Old', color: 'red' });
  await t.edit({ op: 'update_tag', tag: 'old', skip: true }, { op: 'update', items: [pic], add_tags: ['Old'] });
  assert.match(await t.mcp('get_items', { kind: 'image' }), /^Nothing matches.*Left out, as their tag is marked skip: 1 tagged Old/s);
  for (const more of [{ all: true }, { tag: 'old' }]) assert.match(await t.mcp('get_items', { kind: 'image', ...more }), new RegExp(`#${pic} image`));
  assert.match(await t.mcp('get_board'), /Old \(1, skip: left out unless asked for\)/);
  await t.edit({ op: 'delete_tag', tag: 'Old' });
});

test('told what others changed, once, and not its own changes', async () => {
  const [me, other] = [await t.assistant(), await t.assistant()];
  assert.ok(me && other && me !== other);
  await t.mcp('get_board', {}, me); await t.mcp('get_board', {}, other);
  await t.patch('/items/' + pic, { caption: 'Harbour' });
  const mine = await t.mcp('edit_board', { ops: [{ op: 'add_text', text: 'by me', to: { page: 'Default' } }] }, me);
  assert.match(mine, /Since your last call:\n- the user .*Harbour/s); assert.ok(!/- .*by me/.test(mine));
  assert.ok(!/Since your last call/.test(await t.mcp('get_board', {}, me)));
  assert.match(await t.mcp('get_board', {}, other), /- the user .*Harbour.*- another assistant added .*by me/s);
  const { changes } = await t.get('/changes?limit=2');
  assert.deepEqual(changes.map((c) => c.by), ['the user', 'another assistant']);
});

test('generate', async () => {
  await t.mcp('get_board');   // told of what the others did above
  assert.equal(await t.mcp('list_models', { kind: 'image', references: true, find: 'NANO' }),
    'google/gemini-3.1-flash-image (Google: Nano); 1:1; up to 4 references');
  const r = await t.tool('generate_image', { images: [{ prompt: '@Image1 at night', caption: 'night' },
    { prompt: '@Image1 at dawn' }], references: [pic], to: { x: 0, y: 3000 }, columns: 2 });
  assert.equal(kinds(r), 'text,image');
  assert.match(r.content[0].text, /image done: #\d+ "night" on Default, -?\d+,-?\d+ \d+×\d+; google\/gemini-3.1-flash-image, \$0.04/);
  assert.ok(!r.content[0].text.includes('Since your last call'));
  const made = r.content[0].text.match(/done: #(\d+)/g).map((x) => +x.split('#')[1]), [a, b] = await Promise.all(made.map(t.item));
  assert.deepEqual([a.kind, a.x, a.y, b.y], ['image', 0, 3000, 3000]); assert.ok(b.x >= a.x + a.w);
  assert.match(t.openrouter.asked.at(-1).prompt, /^Image 1 at (night|dawn)$/);
  await t.mcpRefused(/no item "nope"/, 'generate_image', { images: [{ prompt: 'x' }], references: ['nope'] });
  await t.mcpRefused(/no image model google\/nope \(closest: /, 'generate_image', { images: [{ prompt: 'x' }], model: 'google/nope' });
  await t.mcpRefused(/one entry for each image/, 'generate_image', {});
});

test('generate a video, and how it went', async () => {
  const model = 'google/veo-3.1-fast';
  assert.match(await t.mcp('list_models', { kind: 'video' }), /google\/veo-3.1-fast .*4 6 8 s; 720p/);
  await t.mcpRefused(/it takes 4, 6, 8 seconds/, 'generate_video', { prompt: 'x', model, duration: 5 });
  const started = await t.mcp('generate_video', { prompt: 'waves', model, first_frame: pic, duration: 6 });
  assert.match(started, /^\w+ started with google\/veo-3.1-fast \(6 s/);
  assert.match(await t.mcp('check_generation', { ids: started.split(' ')[0] }), /video done: #\d+ .*\$0.5/);
  const bad = (await t.mcp('generate_video', { prompt: 'FAIL ' + 'long '.repeat(60), model })).split(' ')[0];
  const failed = await t.mcp('check_generation', { ids: [bad] });
  assert.match(failed, /failed: Generated video rejected by content moderation/);
  await t.edit(...JSON.parse(/To free it first: edit_board (.*)/.exec(failed)[1]));
  assert.ok(!(await t.get('')).jobs?.length);
  assert.ok(!/To free it/.test(await t.mcp('check_generation', { ids: [bad] })));
  const list = await t.mcp('list_generations', { limit: 1 });
  assert.match(list, /^4 generated on this board \(1 failed, 0 running\), \$0.58 in all\n/); assert.ok(list.length < 700 && list.includes(bad));
  await t.mcpRefused(/no generation nope/, 'check_generation', { ids: ['nope'] });
});

// Used in search.test.js, timelines.test.js, characters.test.js and screens.test.js.
const ELSEWHERE = [
  'search', 'create_timeline', 'get_timeline', 'edit_timeline', 'view_timeline', 'timeline_levels', 'render_timeline', 'check_render',
  'search_assets', 'create_character', 'update_character', 'get_character', 'save_style', 'get_user_screen',
];
test('every tool was used here', () => assert.deepEqual(tools.map((x) => x.name).filter((n) => !t.called.has(n) && !ELSEWHERE.includes(n)), []));

async function stdio(port, env, use) {
  const p = spawn(BIN, ['mcp', '--port', port], { env, stdio: ['pipe', 'pipe', 'ignore'] });
  const lines = readline.createInterface({ input: p.stdout })[Symbol.asyncIterator]();
  const say = (m) => p.stdin.write((typeof m === 'string' ? m : JSON.stringify(m)) + '\n');
  try { await use(say, async () => JSON.parse((await Promise.race([lines.next(), wait(8000).then(() => { throw Error('no answer'); })])).value)); }
  finally {
    p.stdin.end();
    const ended = await Promise.race([new Promise((r) => p.on('exit', () => r(true))), wait(3000)]);
    if (!ended) { p.kill('SIGKILL'); assert.fail('it doesn’t end with its input'); }
  }
}
const tool = (name, args = {}) => ({ jsonrpc: '2.0', id: 7, method: 'tools/call', params: { name, arguments: args } });

test('stdio: uses the app that’s running, in a session of its own', () => stdio(t.server.port, envFor({ config: t.config, openrouter: t.openrouter.base }),
  async (say, hear) => {
  say({ jsonrpc: '2.0', id: 1, method: 'initialize', params: {} }); assert.equal((await hear()).result.serverInfo.name, 'filmothy');
  say({ jsonrpc: '2.0', method: 'notifications/initialized' }); say(''); say(tool('get_board', { board: t.board }));
  const r = await hear(); assert.equal(r.id, 7); assert.match(r.result.content[0].text, /^Board \w+ "Board":/);
  await t.patch('/items/' + pic, { caption: 'Quay' });
  say(tool('list_generations', { board: t.board })); assert.match((await hear()).result.content.at(-1).text, /the user .*Quay/);
  say('{nope'); assert.equal((await hear()).error.code, -32700);
}));

test('stdio: starts by itself if it isn’t', async () => {
  const library = path.join(t.tmp, 'alone'), config = path.join(t.tmp, 'alone-config');
  const env = { ...envFor({ config, openrouter: t.openrouter.base }), FILMOTHY_LIBRARY: library };
  await stdio(0, env, async (say, hear) => {
    say(tool('create_board', { name: 'Alone' })); await hear();
    say(tool('list_boards')); assert.match((await hear()).result.content[0].text, /- \w+ "Alone": 0 items$/);
  });
});
