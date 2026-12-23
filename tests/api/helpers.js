// Each test file starts a board of its own: `const t = setup(...)`.
const { before, after } = require('node:test'), assert = require('node:assert/strict');
const fs = require('fs'), os = require('os'), path = require('path');
const board = require('../lib/board'), openrouter = require('../lib/openrouter'), { png } = require('../lib/pictures');

const FILES = path.join(__dirname, '../files/');
const file = (name) => fs.readFileSync(FILES + name);
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

/// `key: ''`: not connected to OpenRouter. `elsewhere`: an address, or a function that gives one.
function setup({ name, key = openrouter.KEY, models, elsewhere, patienceMs } = {}) {
  const t = {};
  const start = async () => {
    t.server = await board.serve({ library: t.library, config: t.config, openrouter: t.openrouter.base, key, pollMs: 60, patienceMs });
    t.base = t.server.base;
  };

  /// The board the test is on (`t.board`, its id): the one it made or opened last. `path`: '/items', or '' for the board itself.
  t.on = (path) => `/api/boards/${encodeURIComponent(t.board)}${path}`;
  t.fileUrl = (file) => `/files/${t.board}/${file}`;
  const OF_NO_BOARD = /^\/(api|files|trash\/|mcp|v\/|openapi|oauth|$)/;

  t.call = async (method, url, body, headers = {}) => {
    if (!OF_NO_BOARD.test(url)) url = t.on(url);
    const raw = body === undefined || typeof body === 'string' || Buffer.isBuffer(body);
    const type = raw ? {} : { 'content-type': 'application/json' };
    const r = await fetch(t.base + url, { method, headers: { ...type, ...headers }, body: raw ? body : JSON.stringify(body) });
    const bytes = Buffer.from(await r.arrayBuffer());
    let parsed = bytes;
    if (/json/.test(r.headers.get('content-type'))) parsed = JSON.parse(bytes.toString());
    if (r.ok && method === 'POST' && url === '/api/boards') t.board = parsed.id;
    return { status: r.status, body: parsed, headers: r.headers };
  };
  for (const m of ['GET', 'POST', 'PUT', 'PATCH', 'DELETE']) t[m.toLowerCase()] = async (url, body) => {
    const r = await t.call(m, url, body);
    assert.equal(r.status, 200, `${m} ${url}: ${r.status} ${JSON.stringify(r.body).slice(0, 300)}`);
    return r.body;
  };
  t.refused = async (status, about, method, url, body) => {
    const r = await t.call(method, url, body);
    assert.equal(r.status, status, `${method} ${url}: ${r.status} ${JSON.stringify(r.body).slice(0, 300)}`);
    assert.match(r.body.error, about);
  };

  t.id = async (name) => (await t.get('/api/boards')).find((b) => b.name === name)?.id ?? assert.fail(`no board ${name}`);
  t.open = async (name) => { t.board = await t.id(name); return t.get(''); };
  t.sync = (query = '', board = t.board) => t.post('/api/sync' + query, { board });

  let id = 0;
  t.called = new Set();
  t.rpc = async (message, headers = {}) => {
    const says = { 'content-type': 'application/json', accept: 'application/json, text/event-stream', ...headers };
    return t.call('POST', '/mcp', typeof message === 'string' ? message : JSON.stringify(message), says);
  };
  const NEEDS_NO_BOARD = ['list_boards', 'create_board', 'get_user_screen', 'list_models'];
  /// `as`: a session of its own, from `t.assistant()`.
  t.tool = async (name, args = {}, as) => {
    t.called.add(name);
    if (!NEEDS_NO_BOARD.includes(name)) args = { board: t.board, ...args };
    const mine = ++id, r = await t.rpc({ jsonrpc: '2.0', id: mine, method: 'tools/call', params: { name, arguments: args } }, as && { 'mcp-session-id': as });
    assert.equal(r.body.id, mine);
    return r.body.result;
  };
  t.assistant = async () => (await t.rpc({ jsonrpc: '2.0', id: 0, method: 'initialize', params: {} })).headers.get('mcp-session-id');
  /// All it says.
  t.mcp = async (name, args, as) => {
    const r = await t.tool(name, args, as), said = r.content.filter((c) => c.type === 'text').map((c) => c.text).join('\n');
    assert.ok(!r.isError, `${name}: ${said}`);
    return said;
  };
  t.edit = (...ops) => t.mcp('edit_board', { ops });
  /// The first number it says.
  t.number = (said) => +/#(\d+)/.exec(said)[1];
  t.mcpRefused = async (about, name, args) => {
    const r = await t.tool(name, args);
    assert.equal(r.isError, true, `${name} should be refused`);
    assert.match(r.content[0].text, about);
  };

  t.text = (text, place = {}) => t.post('/texts', { text, ...place });
  t.upload = (bytes, query = '') => t.post('/images?' + query, bytes);
  t.item = async (i) => (await t.get('/items/' + i));
  // `frames` is [] if the server can't read the video.
  t.looked = async (id) => {
    for (let i = 0; i < 200; i++) { const it = await t.item(id); if (it.frames) return it; await wait(50); }
    assert.fail(`no keyframes from ${id} after 10 s`);
  };
  t.ids = async (query = '') => (await t.get('/items?' + query)).items.map((i) => i.id);
  t.folder = (...p) => path.join(t.library, ...p);
  t.restart = async () => { await t.server.stop(); await start(); };
  t.stop = () => t.server.stop();
  t.start = start;

  before(async () => {
    board.build();
    t.tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'filmothy-api-'));
    t.library = path.join(t.tmp, 'library'); t.config = path.join(t.tmp, 'config');
    t.openrouter = await openrouter.start({ models, elsewhere: typeof elsewhere === 'function' ? await elsewhere() : elsewhere });
    await start();
    if (name) await t.post('/api/boards', { name });
  });
  after(async () => {
    await t.server?.stop(); t.openrouter?.close();
    if (t.tmp) fs.rmSync(t.tmp, { recursive: true, force: true });
  });
  return t;
}

const u32 = (n) => { const b = Buffer.alloc(4); b.writeUInt32BE(n >>> 0); return b; };

/// Only its headers: 1280 x 720, 5.5 s. `turned`: filmed upright on a phone.
function mp4({ turned = false, brand = 'isom' } = {}) {
  const box = (kind, ...body) => { const b = Buffer.concat(body); return Buffer.concat([u32(b.length + 8), Buffer.from(kind), b]); };
  const mvhd = Buffer.alloc(100); mvhd.writeUInt32BE(1000, 12); mvhd.writeUInt32BE(5500, 16);
  const tkhd = Buffer.alloc(84); tkhd.writeUInt32BE(0x10000, turned ? 44 : 40); tkhd.writeUInt32BE(1280 * 65536, 76); tkhd.writeUInt32BE(720 * 65536, 80);
  const hdlr = Buffer.alloc(24); hdlr.write('vide', 8);
  // The video data first, as many encoders write it.
  const track = box('trak', box('tkhd', tkhd), box('mdia', box('hdlr', hdlr)));
  return Buffer.concat([
    box('ftyp', Buffer.from(brand + '\0\0\0\0isom')), box('mdat', Buffer.alloc(50, 7)), box('moov', box('mvhd', mvhd), track),
  ]);
}

module.exports = { setup, file, wait, png, mp4, assert, KEY: openrouter.KEY, SIGNED_IN_KEY: openrouter.SIGNED_IN_KEY };
